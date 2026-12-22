//! Confinamento Windows: o processo do renderizador já nasce preso.
//!
//! No Linux o renderizador se confina sozinho; no Windows as barreiras fortes só existem se
//! quem cria o processo as pedir. `iniciar` cria o renderizador **suspenso** com:
//!
//! - **AppContainer menos privilegiado** (LPAC) sem nenhuma capacidade: integridade baixa, sem
//!   rede, sem acesso aos arquivos do usuário (só ao que concede leitura a "ALL RESTRICTED
//!   APPLICATION PACKAGES", como Program Files, System32 e as fontes do sistema), sem abrir
//!   processos de integridade maior (a GUI). Um AppContainer comum também herdaria o que o
//!   Windows dá a "ALL APPLICATION PACKAGES", e as sondas mostraram que isso inclui ler partes do
//!   registro do usuário (`HKCU\…\RecentDocs`);
//! - **estação de janelas e desktop próprios**, criados para cada renderizador, com acesso só
//!   para o sistema, o usuário e o SID do contêiner. Na `WinSta0`, mesmo em LPAC, o processo
//!   abria o desktop `Default` e conseguia copiar a tela e instalar gancho de teclado global;
//!   numa estação própria não há `Default` para abrir, e a `WinSta0` é negada;
//! - **lista de handles herdáveis** (`PROC_THREAD_ATTRIBUTE_HANDLE_LIST`): só os pipes de stdio,
//!   mesmo que algum outro handle da GUI esteja marcado herdável;
//! - **proibição de processos filhos** (`PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY`), e por
//!   isso **sem console** (`DETACHED_PROCESS`): o conhost seria um filho;
//! - **mitigações** (ASLR forçado, término em corrupção de heap, checagem estrita de handles,
//!   sem pontos de extensão, sem código dinâmico, sem DLL remota ou de integridade baixa,
//!   System32 primeiro, sem fontes fora do sistema via GDI);
//! - **job object**: um processo só, 2 GiB de memória, 300 s de CPU (os mesmos limites do
//!   Linux), restrições de interface (área de transferência, desktop, átomos globais...) e morte
//!   do renderizador quando a GUI fecha o job.
//!
//! Só depois de tudo isso a thread é retomada. O renderizador confere com `verificar` (token de
//! AppContainer e política de processos filhos) e recusa servir sem eles.
//!
//! Fica de fora o bloqueio de chamadas ao win32k (`MITIGACAO_SEM_WIN32K`): GLib e cairo importam
//! `user32`, e o processo morre ao carregar (0xC0000142). A estação e o desktop próprios cobrem o
//! que esse bloqueio evitaria de mais grave (tela, teclado, janelas do usuário).

use std::ffi::{OsStr, OsString, c_void};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{
    AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle, RawHandle,
};
use std::path::{Path, PathBuf};
use std::ptr;

use windows_sys::Win32::Foundation::GENERIC_ALL;
use windows_sys::Win32::Foundation::{
    CloseHandle, HANDLE, HANDLE_FLAG_INHERIT, LocalFree, SetHandleInformation, WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::Isolation::{
    CreateAppContainerProfile, DeriveAppContainerSidFromAppContainerName, GetAppContainerFolderPath,
};
use windows_sys::Win32::Security::{
    FreeSid, GetTokenInformation, PSID, SECURITY_CAPABILITIES, TOKEN_QUERY, TokenIsAppContainer,
};
use windows_sys::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
    JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOB_OBJECT_LIMIT_PROCESS_TIME,
    JOBOBJECT_BASIC_UI_RESTRICTIONS, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectBasicUIRestrictions, JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows_sys::Win32::System::StationsAndDesktops::{
    CloseDesktop, CloseWindowStation, CreateDesktopW, CreateWindowStationW,
    GetProcessWindowStation, GetUserObjectInformationW, HDESK, HWINSTA, SetProcessWindowStation,
    UOI_NAME,
};
use windows_sys::Win32::System::Threading::{
    CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DETACHED_PROCESS,
    DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess,
    GetExitCodeProcess, GetProcessMitigationPolicy, INFINITE, InitializeProcThreadAttributeList,
    OpenProcessToken, PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY,
    PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY,
    PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, PROCESS_INFORMATION, ProcessChildProcessPolicy,
    ResumeThread, STARTF_USESTDHANDLES, STARTUPINFOEXW, TerminateProcess,
    UpdateProcThreadAttribute, WaitForSingleObject,
};

/// Nome do perfil de AppContainer do renderizador (o Windows cria a pasta dele em
/// `%LOCALAPPDATA%\Packages\<nome>`).
pub const NOME_CONTEINER: &str = "CountPDFSimple.Renderizador";

/// Memória por processo (mesmo valor do `RLIMIT_AS` no Linux).
pub const MEMORIA_MAX: usize = 2 * 1024 * 1024 * 1024;
/// CPU em modo usuário, em segundos (mesmo valor do `RLIMIT_CPU` no Linux).
pub const CPU_MAX_S: i64 = 300;

// Bits de PROCESS_CREATION_MITIGATION_POLICY_* (winbase.h); o windows-sys não os expõe.
const MITIGACAO_FORCAR_RELOCACAO: u64 = 1 << 8;
const MITIGACAO_HEAP_TERMINA: u64 = 1 << 12;
const MITIGACAO_ASLR_DE_BAIXO: u64 = 1 << 16;
const MITIGACAO_ASLR_ALTA_ENTROPIA: u64 = 1 << 20;
const MITIGACAO_HANDLES_ESTRITOS: u64 = 1 << 24;
/// Bloqueio de chamadas win32k. Testado e **fora** de `MITIGACOES`: a libglib e a libcairo do
/// MSYS2 importam a user32, cuja inicialização falha sob o bloqueio (0xC0000142 em todo
/// processo). O que ele cobriria (ver a tela, ganchos de teclado, janelas alheias) é coberto pelo
/// desktop isolado.
#[allow(dead_code)]
const MITIGACAO_SEM_WIN32K: u64 = 1 << 28;
const MITIGACAO_SEM_PONTOS_DE_EXTENSAO: u64 = 1 << 32;
const MITIGACAO_SEM_CODIGO_DINAMICO: u64 = 1 << 36;
const MITIGACAO_SEM_FONTES_DE_FORA: u64 = 1 << 48;
const MITIGACAO_SEM_IMAGEM_REMOTA: u64 = 1 << 52;
const MITIGACAO_SEM_IMAGEM_BAIXA: u64 = 1 << 56;
const MITIGACAO_SYSTEM32_PRIMEIRO: u64 = 1 << 60;

/// Mitigações pedidas na criação. Ficam de fora, de propósito: CFG (os binários do MinGW não
/// são compilados com ele), só binários da Microsoft (as DLLs do GTK/poppler não são) e o
/// bloqueio de chamadas win32k (ver `MITIGACAO_SEM_WIN32K`).
pub const MITIGACOES: u64 = MITIGACAO_FORCAR_RELOCACAO
    | MITIGACAO_HEAP_TERMINA
    | MITIGACAO_ASLR_DE_BAIXO
    | MITIGACAO_ASLR_ALTA_ENTROPIA
    | MITIGACAO_HANDLES_ESTRITOS
    | MITIGACAO_SEM_PONTOS_DE_EXTENSAO
    | MITIGACAO_SEM_CODIGO_DINAMICO
    | MITIGACAO_SEM_FONTES_DE_FORA
    | MITIGACAO_SEM_IMAGEM_REMOTA
    | MITIGACAO_SEM_IMAGEM_BAIXA
    | MITIGACAO_SYSTEM32_PRIMEIRO;

/// `PROCESS_CREATION_CHILD_PROCESS_RESTRICTED`.
const SEM_PROCESSOS_FILHOS: u32 = 1;

/// `PROC_THREAD_ATTRIBUTE_ALL_APPLICATION_PACKAGES_POLICY` (`ProcThreadAttributeValue(15, …)`);
/// o windows-sys não o expõe.
const ATRIBUTO_TODOS_OS_PACOTES: usize = 0x0002_000F;
/// `PROCESS_CREATION_ALL_APPLICATION_PACKAGES_OPT_OUT`: AppContainer **menos privilegiado**
/// (LPAC). Sem isso, o processo herda tudo que o Windows concede a "ALL APPLICATION PACKAGES"
/// (S-1-15-2-1) para os apps da Loja; as sondas mostraram que isso inclui o desktop do usuário
/// (`OpenDesktop("Default")`: ver a tela e pôr gancho de teclado) e partes do `HKCU` (documentos
/// recentes). No LPAC só vale o que for dado ao SID do contêiner ou a "ALL RESTRICTED
/// APPLICATION PACKAGES" (S-1-15-2-2): System32, Fonts e Program Files já dão leitura.
const SAIR_DE_TODOS_OS_PACOTES: u32 = 1;

/// Todas as restrições de interface do job (`JOB_OBJECT_UILIMIT_*`, 0x1 a 0x80): handles de
/// janela de outros processos, ler e escrever a área de transferência, parâmetros do sistema,
/// configurações de vídeo, átomos globais, desktops e encerrar o Windows.
const RESTRICOES_DE_INTERFACE: u32 = 0xFF;

/// Erro `ERROR_ALREADY_EXISTS` como HRESULT.
const HRESULT_JA_EXISTE: i32 = 0x8007_00B7_u32 as i32;

/// O que `iniciar` precisa. As pontas de stdio passam a ser do processo novo.
pub struct Pedido<'a> {
    pub programa: &'a Path,
    pub argumentos: &'a [&'a str],
    /// Ambiente completo do processo novo (nada é herdado da GUI).
    pub ambiente: Vec<(OsString, OsString)>,
    pub diretorio: &'a Path,
    pub entrada: OwnedHandle,
    pub saida: OwnedHandle,
    /// Sem stderr (`None`) o renderizador escreve no vazio.
    pub erro: Option<OwnedHandle>,
}

/// Processo confinado. Soltar o valor fecha o job e encerra o renderizador.
#[derive(Debug)]
pub struct Processo {
    processo: OwnedHandle,
    _job: OwnedHandle,
    /// Depois do job: ao cair, o job mata o processo e só então o desktop é fechado.
    _desktop: Desktop,
    id: u32,
}

impl Processo {
    pub fn id(&self) -> u32 {
        self.id
    }

    pub fn kill(&mut self) -> io::Result<()> {
        // SAFETY: handle de processo válido, nosso, com PROCESS_TERMINATE (vem do CreateProcess).
        if unsafe { TerminateProcess(self.processo.as_raw_handle() as HANDLE, 1) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Espera o processo terminar e devolve o código de saída.
    pub fn wait(&mut self) -> io::Result<u32> {
        let h = self.processo.as_raw_handle() as HANDLE;
        // SAFETY: handle de processo válido.
        if unsafe { WaitForSingleObject(h, INFINITE) } != WAIT_OBJECT_0 {
            return Err(io::Error::last_os_error());
        }
        let mut codigo = 0u32;
        // SAFETY: handle válido; `codigo` recebe o valor.
        if unsafe { GetExitCodeProcess(h, &mut codigo) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(codigo)
    }
}

impl AsHandle for Processo {
    fn as_handle(&self) -> BorrowedHandle<'_> {
        self.processo.as_handle()
    }
}

/// SID do AppContainer, liberado no `Drop`.
struct Sid(PSID);

impl Drop for Sid {
    fn drop(&mut self) {
        // SAFETY: SID alocado por CreateAppContainerProfile/Derive..., liberado com FreeSid.
        unsafe { FreeSid(self.0) };
    }
}

fn amplo(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

fn hresult(hr: i32, oque: &str) -> io::Result<()> {
    if hr < 0 {
        return Err(io::Error::other(format!("{oque}: HRESULT {hr:#010x}")));
    }
    Ok(())
}

/// Novas tentativas de criar o perfil, com espera crescente (pouco mais de 1 s no total).
const TENTATIVAS_PERFIL: u64 = 10;

/// Cria o perfil do AppContainer na primeira vez; depois só deriva o SID. Serializado: duas
/// criações simultâneas do mesmo perfil devolvem `E_UNEXPECTED` (visto no CI com testes em
/// paralelo).
fn sid_do_conteiner() -> io::Result<Sid> {
    static PERFIL: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _vez = PERFIL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let nome = amplo(OsStr::new(NOME_CONTEINER));
    let exibicao = amplo(OsStr::new("CountPDFSimple (renderizador isolado)"));
    let mut sid: PSID = ptr::null_mut();
    // O trinco acima só vale neste processo, e cada PDF aberto pelo Explorer é um processo. Pedir a
    // criação de um perfil que já existe mexe no registro dele e atrapalha quem está iniciando um
    // renderizador (EP-CPS-65): se já existe, só deriva o SID.
    // SAFETY: nome terminado em zero; `sid` recebe um SID novo.
    let hr = unsafe { DeriveAppContainerSidFromAppContainerName(nome.as_ptr(), &mut sid) };
    if hr >= 0 {
        let derivado = Sid(sid);
        if pasta_de(&derivado).is_ok_and(|p| p.is_dir()) {
            return Ok(derivado);
        }
    }
    sid = ptr::null_mut();
    // Primeira vez: vários ao mesmo tempo disputam a criação e recebem um erro passageiro.
    let mut tentativas = 0;
    let hr = loop {
        // SAFETY: strings terminadas em zero; sem capacidades (ponteiro nulo, contagem 0).
        let hr = unsafe {
            CreateAppContainerProfile(
                nome.as_ptr(),
                exibicao.as_ptr(),
                exibicao.as_ptr(),
                ptr::null(),
                0,
                &mut sid,
            )
        };
        if hr >= 0 || hr == HRESULT_JA_EXISTE || tentativas == TENTATIVAS_PERFIL {
            break hr;
        }
        tentativas += 1;
        std::thread::sleep(std::time::Duration::from_millis(20 * tentativas));
    };
    if hr == HRESULT_JA_EXISTE {
        // SAFETY: nome terminado em zero; `sid` recebe um SID novo.
        let hr = unsafe { DeriveAppContainerSidFromAppContainerName(nome.as_ptr(), &mut sid) };
        hresult(hr, "derivar SID do AppContainer")?;
    } else {
        hresult(hr, "criar perfil do AppContainer")?;
    }
    Ok(Sid(sid))
}

/// Pasta própria do AppContainer (gravável por ele), para `TEMP` e cache de fontes.
pub fn pasta_do_conteiner() -> io::Result<PathBuf> {
    pasta_de(&sid_do_conteiner()?)
}

fn pasta_de(sid: &Sid) -> io::Result<PathBuf> {
    let mut texto: *mut u16 = ptr::null_mut();
    // SAFETY: SID válido; `texto` recebe uma string alocada com LocalAlloc.
    if unsafe { ConvertSidToStringSidW(sid.0, &mut texto) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut caminho: *mut u16 = ptr::null_mut();
    // SAFETY: `texto` é uma string terminada em zero; `caminho` recebe memória do COM.
    let hr = unsafe { GetAppContainerFolderPath(texto, &mut caminho) };
    // SAFETY: liberando a string de ConvertSidToStringSidW como a documentação pede.
    unsafe { LocalFree(texto.cast()) };
    hresult(hr, "pasta do AppContainer")?;
    // SAFETY: `caminho` é uma string terminada em zero válida até o CoTaskMemFree.
    let resultado = unsafe {
        let mut n = 0;
        while *caminho.add(n) != 0 {
            n += 1;
        }
        OsString::from_wide(std::slice::from_raw_parts(caminho, n))
    };
    // SAFETY: memória alocada pelo COM para nós.
    unsafe { CoTaskMemFree(caminho.cast()) };
    Ok(PathBuf::from(resultado))
}

/// SID em texto (`S-1-15-2-…`).
fn sid_em_texto(sid: &Sid) -> io::Result<String> {
    let mut texto: *mut u16 = ptr::null_mut();
    // SAFETY: SID válido; `texto` recebe uma string alocada com LocalAlloc.
    if unsafe { ConvertSidToStringSidW(sid.0, &mut texto) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: string terminada em zero, válida até o LocalFree logo abaixo.
    let resultado = unsafe {
        let mut n = 0;
        while *texto.add(n) != 0 {
            n += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(texto, n))
    };
    // SAFETY: liberando como a documentação de ConvertSidToStringSidW pede.
    unsafe { LocalFree(texto.cast()) };
    Ok(resultado)
}

/// Estação de janelas e desktop vazios e exclusivos de um renderizador
/// (`<estação sem nome>\CountPDFSimple-…`), como o sandbox do Chromium faz. Tela, ganchos de
/// teclado, área de transferência e janelas que o processo enxerga são os desta estação, não os do
/// usuário. Fechados quando o `Processo` cai.
///
/// Por que uma estação própria, e não só um desktop novo na `WinSta0`: as sondas mostraram que,
/// na `WinSta0`, o processo confinado (mesmo LPAC) abre o desktop `Default` e volta para ele. Numa
/// estação própria não existe `Default`, e voltar exigiria abrir a `WinSta0`, o que é negado (as
/// sondas `tela`, `gancho` e `janelas` tentam).
#[derive(Debug)]
struct Desktop {
    handle: HDESK,
    estacao: HWINSTA,
    /// `<estação>\<desktop>`, terminado em zero, para o `lpDesktop` do `STARTUPINFO`.
    caminho: Vec<u16>,
}

// SAFETY: os handles de estação e desktop são objetos do kernel sem afinidade de thread para
// fechar.
unsafe impl Send for Desktop {}
// SAFETY: só leitura do nome; o handle só é usado no Drop.
unsafe impl Sync for Desktop {}

impl Desktop {
    fn criar(sid: &Sid) -> io::Result<Desktop> {
        static SEQUENCIA: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = SEQUENCIA.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let nome = format!("CountPDFSimple-{}-{n}", std::process::id());
        // Só o SYSTEM, o dono (o usuário) e este AppContainer; rótulo de integridade baixa para
        // o processo (integridade baixa) conseguir se ligar a ele.
        let sddl = format!(
            "D:P(A;;GA;;;SY)(A;;GA;;;OW)(A;;GA;;;{})S:(ML;;NW;;;LW)",
            sid_em_texto(sid)?
        );
        let sddl = amplo(OsStr::new(&sddl));
        let mut descritor: PSECURITY_DESCRIPTOR = ptr::null_mut();
        // SAFETY: SDDL terminado em zero; `descritor` recebe memória do LocalAlloc.
        if unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut descritor,
                ptr::null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        let atributos = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descritor,
            bInheritHandle: 0,
        };
        let nome_amplo = amplo(OsStr::new(&nome));
        let resultado = criar_estacao_e_desktop(&nome_amplo, &atributos);
        // SAFETY: descritor do ConvertString…, liberado com LocalFree como a documentação pede.
        unsafe { LocalFree(descritor) };
        let (estacao, handle) = resultado?;
        let mut desktop = Desktop {
            handle,
            estacao,
            caminho: Vec::new(),
        };
        // Em erro, `desktop` cai e fecha os dois handles.
        let nome_estacao = nome_de_objeto(estacao)?;
        desktop.caminho = amplo(OsStr::new(&format!("{nome_estacao}\\{nome}")));
        Ok(desktop)
    }
}

/// Cria a estação de janelas e, dentro dela, o desktop. `CreateDesktopW` cria na estação **do
/// processo atual**, então a GUI entra na estação nova só durante a chamada e volta à sua. Um
/// trinco serializa isso entre renderizadores iniciados ao mesmo tempo.
fn criar_estacao_e_desktop(
    nome: &[u16],
    atributos: &SECURITY_ATTRIBUTES,
) -> io::Result<(HWINSTA, HDESK)> {
    static TROCA: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _vez = TROCA.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: nome terminado em zero; atributos válidos durante as chamadas. A estação original
    // é restaurada em todos os caminhos antes de retornar.
    unsafe {
        // Sem nome: o Windows dá um nome à estação (criar com nome escolhido é negado a um
        // usuário comum). O nome é lido de volta para o `lpDesktop`.
        let estacao = CreateWindowStationW(ptr::null(), 0, WINSTA_TODO_ACESSO, atributos);
        if estacao.is_null() {
            return Err(contexto("criar estação de janelas"));
        }
        let original = GetProcessWindowStation();
        if SetProcessWindowStation(estacao) == 0 {
            let erro = contexto("entrar na estação de janelas");
            CloseWindowStation(estacao);
            return Err(erro);
        }
        let desktop = CreateDesktopW(
            nome.as_ptr(),
            ptr::null(),
            ptr::null(),
            0,
            GENERIC_ALL,
            atributos,
        );
        let erro = contexto("criar desktop");
        SetProcessWindowStation(original);
        if desktop.is_null() {
            CloseWindowStation(estacao);
            return Err(erro);
        }
        Ok((estacao, desktop))
    }
}

/// `WINSTA_ALL_ACCESS` (winuser.h); o windows-sys não o expõe.
const WINSTA_TODO_ACESSO: u32 = 0x37F;

/// Nome de uma estação de janelas ou desktop (`GetUserObjectInformationW(UOI_NAME)`).
fn nome_de_objeto(objeto: HWINSTA) -> io::Result<String> {
    let mut nome = [0u16; 256];
    let mut usado = 0u32;
    // SAFETY: handle válido; buffer de `size_of_val(&nome)` bytes.
    let ok = unsafe {
        GetUserObjectInformationW(
            objeto,
            UOI_NAME,
            nome.as_mut_ptr().cast(),
            size_of_val(&nome) as u32,
            &mut usado,
        )
    };
    if ok == 0 {
        return Err(contexto("nome da estação de janelas"));
    }
    let fim = nome.iter().position(|&c| c == 0).unwrap_or(nome.len());
    Ok(String::from_utf16_lossy(&nome[..fim]))
}

/// Último erro do sistema com o nome da etapa (o tipo continua o do sistema).
fn contexto(etapa: &str) -> io::Error {
    let e = io::Error::last_os_error();
    io::Error::new(e.kind(), format!("{etapa}: {e}"))
}

impl Drop for Desktop {
    fn drop(&mut self) {
        // SAFETY: handles criados em `criar`, nossos. Somem quando o último processo ligado a
        // eles sai.
        unsafe {
            CloseDesktop(self.handle);
            CloseWindowStation(self.estacao);
        }
    }
}

/// Bloco de ambiente Unicode: `NOME=valor\0...\0\0`, ordenado sem distinção de maiúsculas.
fn bloco_de_ambiente(ambiente: &[(OsString, OsString)]) -> io::Result<Vec<u16>> {
    let mut itens: Vec<&(OsString, OsString)> = ambiente.iter().collect();
    itens.sort_by_key(|(k, _)| k.to_string_lossy().to_uppercase());
    let mut bloco = Vec::new();
    for (k, v) in itens {
        if k.is_empty() || k.encode_wide().any(|c| c == u16::from(b'=') || c == 0) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "nome de variável inválido",
            ));
        }
        if v.encode_wide().any(|c| c == 0) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "valor com NUL"));
        }
        bloco.extend(k.encode_wide());
        bloco.push(u16::from(b'='));
        bloco.extend(v.encode_wide());
        bloco.push(0);
    }
    if bloco.is_empty() {
        bloco.push(0);
    }
    bloco.push(0);
    Ok(bloco)
}

/// Linha de comando: programa entre aspas e argumentos simples (sem aspas, espaços ou
/// controles; os do renderizador são constantes).
fn linha_de_comando(programa: &Path, argumentos: &[&str]) -> io::Result<Vec<u16>> {
    let invalido = |s: &str| {
        s.is_empty()
            || s.chars()
                .any(|c| c == '"' || c.is_whitespace() || c.is_control())
    };
    let caminho = programa.as_os_str().to_string_lossy();
    if caminho.contains('"') || argumentos.iter().any(|a| invalido(a)) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "argumento inválido",
        ));
    }
    let mut linha = OsString::from("\"");
    linha.push(programa.as_os_str());
    linha.push("\"");
    for a in argumentos {
        linha.push(" ");
        linha.push(a);
    }
    Ok(amplo(&linha))
}

/// Lista de atributos de criação, liberada no `Drop`.
struct Atributos {
    memoria: Vec<usize>,
}

impl Atributos {
    fn novos(quantos: u32) -> io::Result<Self> {
        let mut tamanho = 0usize;
        // SAFETY: consulta de tamanho com lista nula; falha com ERROR_INSUFFICIENT_BUFFER, o
        // esperado.
        unsafe { InitializeProcThreadAttributeList(ptr::null_mut(), quantos, 0, &mut tamanho) };
        if tamanho == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut memoria = vec![0usize; tamanho.div_ceil(size_of::<usize>())];
        // SAFETY: buffer com ao menos `tamanho` bytes, alinhado a usize.
        if unsafe {
            InitializeProcThreadAttributeList(memoria.as_mut_ptr().cast(), quantos, 0, &mut tamanho)
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(Atributos { memoria })
    }

    fn ptr(&mut self) -> *mut c_void {
        self.memoria.as_mut_ptr().cast()
    }

    /// # Safety
    /// `valor` precisa continuar válido até o `CreateProcessW` que usa esta lista.
    unsafe fn definir(
        &mut self,
        atributo: usize,
        valor: *const c_void,
        tamanho: usize,
    ) -> io::Result<()> {
        // SAFETY: lista inicializada; validade de `valor` garantida por quem chama.
        if unsafe {
            UpdateProcThreadAttribute(
                self.ptr(),
                0,
                atributo,
                valor,
                tamanho,
                ptr::null_mut(),
                ptr::null(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

impl Drop for Atributos {
    fn drop(&mut self) {
        // SAFETY: lista inicializada em `novos`.
        unsafe { DeleteProcThreadAttributeList(self.ptr()) };
    }
}

fn criar_job(restricoes_interface: u32) -> io::Result<OwnedHandle> {
    // SAFETY: job sem nome, atributos de segurança padrão.
    let h = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
    if h.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: handle novo, nosso.
    let job = unsafe { OwnedHandle::from_raw_handle(h as RawHandle) };

    // SAFETY: estrutura só de inteiros; zero é um valor válido para todos os campos.
    let mut limites: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    let basico = &mut limites.BasicLimitInformation;
    basico.LimitFlags = JOB_OBJECT_LIMIT_ACTIVE_PROCESS
        | JOB_OBJECT_LIMIT_PROCESS_MEMORY
        | JOB_OBJECT_LIMIT_PROCESS_TIME
        | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
    basico.ActiveProcessLimit = 1;
    basico.PerProcessUserTimeLimit = CPU_MAX_S * 10_000_000; // unidades de 100 ns
    limites.ProcessMemoryLimit = MEMORIA_MAX;
    // SAFETY: job válido; estrutura do tipo e tamanho que a classe pede.
    if unsafe {
        SetInformationJobObject(
            h,
            JobObjectExtendedLimitInformation,
            (&raw const limites).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }

    let interface = JOBOBJECT_BASIC_UI_RESTRICTIONS {
        UIRestrictionsClass: restricoes_interface,
    };
    // SAFETY: idem.
    if unsafe {
        SetInformationJobObject(
            h,
            JobObjectBasicUIRestrictions,
            (&raw const interface).cast(),
            size_of::<JOBOBJECT_BASIC_UI_RESTRICTIONS>() as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(job)
}

fn tornar_herdavel(h: &OwnedHandle) -> io::Result<()> {
    // SAFETY: handle válido, nosso; só muda a marca de herança.
    if unsafe {
        SetHandleInformation(
            h.as_raw_handle() as HANDLE,
            HANDLE_FLAG_INHERIT,
            HANDLE_FLAG_INHERIT,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// O que o diagnóstico pode variar. A GUI usa sempre `Ajustes::PADRAO` (via `iniciar`).
#[derive(Clone, Copy, Debug)]
pub struct Ajustes {
    pub mitigacoes: u64,
    pub restricoes_interface: u32,
}

impl Ajustes {
    pub const PADRAO: Ajustes = Ajustes {
        mitigacoes: MITIGACOES,
        restricoes_interface: RESTRICOES_DE_INTERFACE,
    };
}

/// Cria o processo confinado (ver o topo do módulo) e só então o deixa rodar.
pub fn iniciar(pedido: Pedido<'_>) -> io::Result<Processo> {
    iniciar_com(pedido, Ajustes::PADRAO)
}

/// Como `iniciar`, com mitigações e restrições de interface escolhidas. Só para diagnóstico
/// (descobrir qual barreira impede o processo de subir numa versão do Windows); AppContainer,
/// lista de handles, proibição de filhos e limites do job não são ajustáveis.
pub fn iniciar_com(mut pedido: Pedido<'_>, ajustes: Ajustes) -> io::Result<Processo> {
    let sid = sid_do_conteiner()?;
    let job = criar_job(ajustes.restricoes_interface)?;
    let mut desktop = Desktop::criar(&sid)?;
    // Sem stderr, o NUL: um handle padrão nulo vira exceção na inicialização do runtime C com
    // a mitigação de handles estritos.
    if pedido.erro.is_none() {
        let nulo = std::fs::OpenOptions::new().write(true).open("NUL")?;
        pedido.erro = Some(OwnedHandle::from(nulo));
    }

    // Herdáveis só pelo tempo da criação, e só estes entram na lista.
    let mut herdados: Vec<HANDLE> = Vec::new();
    for h in [
        Some(&pedido.entrada),
        Some(&pedido.saida),
        pedido.erro.as_ref(),
    ]
    .into_iter()
    .flatten()
    {
        tornar_herdavel(h)?;
        herdados.push(h.as_raw_handle() as HANDLE);
    }

    let capacidades = SECURITY_CAPABILITIES {
        AppContainerSid: sid.0,
        Capabilities: ptr::null_mut(),
        CapabilityCount: 0,
        Reserved: 0,
    };
    let mitigacoes: u64 = ajustes.mitigacoes;
    let filhos: u32 = SEM_PROCESSOS_FILHOS;
    let lpac: u32 = SAIR_DE_TODOS_OS_PACOTES;

    let mut atributos = Atributos::novos(5)?;
    // SAFETY: todos os valores abaixo vivem até o fim desta função, depois do CreateProcessW.
    unsafe {
        atributos.definir(
            PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES as usize,
            (&raw const capacidades).cast(),
            size_of::<SECURITY_CAPABILITIES>(),
        )?;
        atributos.definir(
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
            herdados.as_ptr().cast(),
            herdados.len() * size_of::<HANDLE>(),
        )?;
        atributos.definir(
            PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY as usize,
            (&raw const mitigacoes).cast(),
            size_of::<u64>(),
        )?;
        atributos.definir(
            PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY as usize,
            (&raw const filhos).cast(),
            size_of::<u32>(),
        )?;
        atributos.definir(
            ATRIBUTO_TODOS_OS_PACOTES,
            (&raw const lpac).cast(),
            size_of::<u32>(),
        )?;
    }

    // SAFETY: estrutura só de inteiros e ponteiros; zero é válido (preenchida abaixo).
    let mut inicio: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
    inicio.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    inicio.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    inicio.StartupInfo.hStdInput = pedido.entrada.as_raw_handle() as HANDLE;
    inicio.StartupInfo.hStdOutput = pedido.saida.as_raw_handle() as HANDLE;
    inicio.StartupInfo.hStdError = pedido
        .erro
        .as_ref()
        .map_or(ptr::null_mut(), |h| h.as_raw_handle() as HANDLE);
    debug_assert!(!inicio.StartupInfo.hStdError.is_null());
    inicio.StartupInfo.lpDesktop = desktop.caminho.as_mut_ptr();
    inicio.lpAttributeList = atributos.ptr();

    let programa = amplo(pedido.programa.as_os_str());
    let mut linha = linha_de_comando(pedido.programa, pedido.argumentos)?;
    let ambiente = bloco_de_ambiente(&pedido.ambiente)?;
    let diretorio = amplo(pedido.diretorio.as_os_str());
    // SAFETY: estrutura de saída, preenchida pelo CreateProcessW.
    let mut info: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    // Sem console nenhum (DETACHED_PROCESS), não um console oculto (CREATE_NO_WINDOW): em builds
    // recentes do Windows 11 (visto na 26300) o conhost.exe de um console nasce como filho do
    // próprio processo, a proibição de filhos o barra e o processo morre com 0xC0000142 antes da
    // primeira instrução. O stdio vem dos pipes (STARTF_USESTDHANDLES), não do console.
    // SAFETY: todas as strings terminam em zero e vivem até o retorno; a linha de comando é
    // mutável como a API exige; a lista de atributos foi inicializada acima.
    let ok = unsafe {
        CreateProcessW(
            programa.as_ptr(),
            linha.as_mut_ptr(),
            ptr::null(),
            ptr::null(),
            1,
            EXTENDED_STARTUPINFO_PRESENT
                | CREATE_SUSPENDED
                | DETACHED_PROCESS
                | CREATE_UNICODE_ENVIRONMENT,
            ambiente.as_ptr().cast(),
            diretorio.as_ptr(),
            (&raw const inicio).cast(),
            &mut info,
        )
    };
    // As pontas do filho fecham aqui do nosso lado em qualquer caso (Drop do pedido).
    drop(pedido);
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: handles novos devolvidos pelo CreateProcessW, nossos.
    let processo = unsafe { OwnedHandle::from_raw_handle(info.hProcess as RawHandle) };
    let thread = info.hThread;

    // Ainda suspenso: entra no job e fica fechado aos outros programas da conta antes da primeira
    // instrução (ele vai ter o documento decifrado na memória).
    // SAFETY: handles válidos.
    let no_job =
        unsafe { AssignProcessToJobObject(job.as_raw_handle() as HANDLE, info.hProcess) } != 0;
    let preparado = if no_job {
        crate::blindagem::fechar_a_outros(processo.as_handle())
            // SAFETY: thread principal do processo recém-criado, com acesso total.
            .and_then(|()| unsafe { crate::blindagem::fechar_thread(thread) })
    } else {
        Err(io::Error::last_os_error())
    };
    if let Err(erro) = preparado {
        // SAFETY: processo suspenso, nosso; encerrado sem nunca ter rodado.
        unsafe {
            TerminateProcess(info.hProcess, 1);
            CloseHandle(thread);
        }
        return Err(erro);
    }
    // SAFETY: thread principal suspensa, nossa.
    let retomou = unsafe { ResumeThread(thread) };
    // SAFETY: não usamos mais a thread.
    unsafe { CloseHandle(thread) };
    if retomou == u32::MAX {
        return Err(io::Error::last_os_error());
    }
    Ok(Processo {
        processo,
        _job: job,
        _desktop: desktop,
        id: info.dwProcessId,
    })
}

/// Lado do renderizador: confere que o processo atual está mesmo confinado. Falha = não servir.
///
/// Prova o AppContainer (token) e a política de processos filhos (só existe se pedida na
/// criação). Estar num job não prova nada: os runners de CI já rodam dentro de um.
pub fn verificar() -> Result<(), String> {
    let mut token: HANDLE = ptr::null_mut();
    // SAFETY: pseudo-handle do processo atual; `token` recebe um handle novo.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(format!("abrir token: {}", io::Error::last_os_error()));
    }
    // SAFETY: handle novo, nosso; fecha no Drop.
    let token = unsafe { OwnedHandle::from_raw_handle(token as RawHandle) };
    let mut conteiner = 0u32;
    let mut tamanho = 0u32;
    // SAFETY: token válido; buffer de 4 bytes para TokenIsAppContainer (DWORD).
    if unsafe {
        GetTokenInformation(
            token.as_raw_handle() as HANDLE,
            TokenIsAppContainer,
            (&raw mut conteiner).cast(),
            4,
            &mut tamanho,
        )
    } == 0
    {
        return Err(format!("consultar token: {}", io::Error::last_os_error()));
    }
    if conteiner == 0 {
        return Err("fora do AppContainer".into());
    }
    let mut politica = 0u32;
    // SAFETY: processo atual; a política de filhos é um DWORD de flags.
    if unsafe {
        GetProcessMitigationPolicy(
            GetCurrentProcess(),
            ProcessChildProcessPolicy,
            (&raw mut politica).cast(),
            4,
        )
    } == 0
    {
        return Err(format!(
            "consultar política de filhos: {}",
            io::Error::last_os_error()
        ));
    }
    if politica & 1 == 0 {
        return Err("processos filhos não estão proibidos".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ambiente_vira_bloco_ordenado_e_terminado() {
        let ambiente = vec![
            (OsString::from("b"), OsString::from("2")),
            (OsString::from("A"), OsString::from("1")),
        ];
        let bloco = bloco_de_ambiente(&ambiente).unwrap();
        let texto = String::from_utf16(&bloco).unwrap();
        assert_eq!(texto, "A=1\0b=2\0\0");
        assert!(bloco_de_ambiente(&[(OsString::from("A=B"), OsString::new())]).is_err());
        assert_eq!(bloco_de_ambiente(&[]).unwrap(), vec![0, 0]);
    }

    #[test]
    fn linha_de_comando_recusa_argumento_com_aspas_ou_espaco() {
        let p = Path::new(r"C:\Program Files\CPS\cps-render.exe");
        let linha = linha_de_comando(p, &["--stdio"]).unwrap();
        assert_eq!(
            String::from_utf16(&linha).unwrap(),
            "\"C:\\Program Files\\CPS\\cps-render.exe\" --stdio\0"
        );
        assert!(linha_de_comando(p, &["a b"]).is_err());
        assert!(linha_de_comando(p, &["\"x"]).is_err());
        assert!(linha_de_comando(p, &[""]).is_err());
    }

    #[test]
    fn processo_de_teste_nao_esta_confinado() {
        // O executor de testes roda fora do AppContainer: verificar tem de recusar.
        assert!(verificar().is_err());
    }

    #[test]
    fn processo_confinado_nasce_suspenso_entra_no_job_e_roda() {
        // `findstr` com um texto que nunca aparece: lê o stdin até o fim e sai com 1.
        let raiz = std::env::var_os("SystemRoot").expect("SystemRoot");
        let sistema = PathBuf::from(&raiz).join("System32");
        let (leitura, escrita) = pipe();
        let (saida_l, saida_e) = pipe();
        let mut p = iniciar(Pedido {
            programa: &sistema.join("findstr.exe"),
            argumentos: &["texto-que-nunca-aparece"],
            ambiente: ambiente_de_teste(&raiz),
            diretorio: &sistema,
            entrada: leitura,
            saida: saida_e,
            erro: None,
        })
        .expect("iniciar confinado");
        drop(escrita); // EOF no stdin do filho
        assert_eq!(p.wait().expect("esperar"), 1);
        drop(saida_l);
    }

    /// Como a GUI monta: o CreateProcess em AppContainer recusa (erro 203) um ambiente sem as
    /// pastas do usuário que ele espera, então TEMP/TMP/LOCALAPPDATA vão para a pasta do contêiner.
    fn ambiente_de_teste(raiz: &OsStr) -> Vec<(OsString, OsString)> {
        let pasta = pasta_do_conteiner()
            .expect("pasta do AppContainer")
            .into_os_string();
        vec![
            (OsString::from("SystemRoot"), raiz.to_os_string()),
            (OsString::from("TEMP"), pasta.clone()),
            (OsString::from("TMP"), pasta.clone()),
            (OsString::from("LOCALAPPDATA"), pasta),
        ]
    }

    fn pipe() -> (OwnedHandle, OwnedHandle) {
        use windows_sys::Win32::System::Pipes::CreatePipe;
        let mut l: HANDLE = ptr::null_mut();
        let mut e: HANDLE = ptr::null_mut();
        // SAFETY: ponteiros válidos; atributos nulos = não herdáveis.
        assert_ne!(unsafe { CreatePipe(&mut l, &mut e, ptr::null(), 0) }, 0);
        // SAFETY: handles novos, nossos.
        unsafe {
            (
                OwnedHandle::from_raw_handle(l as RawHandle),
                OwnedHandle::from_raw_handle(e as RawHandle),
            )
        }
    }
}
