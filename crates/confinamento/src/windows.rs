//! Confinamento Windows: o processo do renderizador já nasce preso.
//!
//! No Linux o renderizador se confina sozinho; no Windows as barreiras fortes só existem se
//! quem cria o processo as pedir. `iniciar` cria o renderizador **suspenso** com:
//!
//! - **AppContainer** sem nenhuma capacidade: integridade baixa, sem rede, sem acesso aos
//!   arquivos do usuário (só ao que concede leitura a "ALL APPLICATION PACKAGES", como Program
//!   Files e as fontes do sistema), sem abrir processos de integridade maior (a GUI);
//! - **lista de handles herdáveis** (`PROC_THREAD_ATTRIBUTE_HANDLE_LIST`): só os pipes de stdio,
//!   mesmo que algum outro handle da GUI esteja marcado herdável;
//! - **proibição de processos filhos** (`PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY`);
//! - **mitigações** (ASLR forçado, término em corrupção de heap, checagem estrita de handles,
//!   sem pontos de extensão, sem código dinâmico, sem DLL remota ou de integridade baixa,
//!   System32 primeiro, sem fontes fora do sistema via GDI);
//! - **job object**: um processo só, 2 GiB de memória, 300 s de CPU (os mesmos limites do
//!   Linux), restrições de interface (área de transferência, desktop, átomos globais...) e morte
//!   do renderizador quando a GUI fecha o job.
//!
//! Só depois de tudo isso a thread é retomada. O renderizador confere com `verificar` (token de
//! AppContainer e política de processos filhos) e recusa servir sem eles.

use std::ffi::{OsStr, OsString, c_void};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{
    AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle, RawHandle,
};
use std::path::{Path, PathBuf};
use std::ptr;

use windows_sys::Win32::Foundation::{
    CloseHandle, HANDLE, HANDLE_FLAG_INHERIT, LocalFree, SetHandleInformation, WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows_sys::Win32::Security::Isolation::{
    CreateAppContainerProfile, DeriveAppContainerSidFromAppContainerName, GetAppContainerFolderPath,
};
use windows_sys::Win32::Security::{
    FreeSid, GetTokenInformation, PSID, SECURITY_CAPABILITIES, TOKEN_QUERY, TokenIsAppContainer,
};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
    JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOB_OBJECT_LIMIT_PROCESS_TIME,
    JOBOBJECT_BASIC_UI_RESTRICTIONS, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectBasicUIRestrictions, JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessW,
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
const MITIGACAO_SEM_PONTOS_DE_EXTENSAO: u64 = 1 << 32;
const MITIGACAO_SEM_CODIGO_DINAMICO: u64 = 1 << 36;
const MITIGACAO_SEM_FONTES_DE_FORA: u64 = 1 << 48;
const MITIGACAO_SEM_IMAGEM_REMOTA: u64 = 1 << 52;
const MITIGACAO_SEM_IMAGEM_BAIXA: u64 = 1 << 56;
const MITIGACAO_SYSTEM32_PRIMEIRO: u64 = 1 << 60;

/// Mitigações pedidas na criação. Ficam de fora, de propósito: CFG (os binários do MinGW não
/// são compilados com ele), só binários da Microsoft (as DLLs do GTK/poppler não são) e o
/// bloqueio de chamadas win32k (a GLib carrega user32; avaliar depois, com teste).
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
    let sid = sid_do_conteiner()?;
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

    let mut atributos = Atributos::novos(4)?;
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
    inicio.lpAttributeList = atributos.ptr();

    let programa = amplo(pedido.programa.as_os_str());
    let mut linha = linha_de_comando(pedido.programa, pedido.argumentos)?;
    let ambiente = bloco_de_ambiente(&pedido.ambiente)?;
    let diretorio = amplo(pedido.diretorio.as_os_str());
    // SAFETY: estrutura de saída, preenchida pelo CreateProcessW.
    let mut info: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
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
                | CREATE_NO_WINDOW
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

    // Ainda suspenso: entra no job antes da primeira instrução.
    // SAFETY: handles válidos.
    if unsafe { AssignProcessToJobObject(job.as_raw_handle() as HANDLE, info.hProcess) } == 0 {
        let erro = io::Error::last_os_error();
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
