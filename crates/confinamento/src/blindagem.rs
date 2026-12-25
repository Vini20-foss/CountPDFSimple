//! Barreiras contra outros programas da **mesma conta** do usuário, sem privilégio de
//! administrador: ler a memória do leitor, injetar DLL nele ou achar a senha num relatório de erro.
//!
//! Por padrão o Windows deixa qualquer processo do usuário abrir outro dele com acesso total. Aqui
//! a permissão do processo é trocada: a conta do usuário só consulta o básico, espera e encerra.
//!
//! O que isto **não** impede, e nenhum programa comum impede: administrador (é dono da máquina),
//! quem já tinha um handle aberto antes da troca, e captura global de teclado (`WH_KEYBOARD_LL`,
//! `GetAsyncKeyState`, entrada bruta), que não passa por este processo.

use std::ffi::c_void;
use std::io;
use std::os::windows::io::{AsRawHandle, BorrowedHandle};
use std::ptr;
use std::sync::atomic::{AtomicPtr, Ordering};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    DACL_SECURITY_INFORMATION, GetTokenInformation, PROTECTED_DACL_SECURITY_INFORMATION,
    PSECURITY_DESCRIPTOR, SetKernelObjectSecurity, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::System::ErrorReporting::{WER_FAULT_REPORTING_FLAG_NOHEAP, WerSetFlags};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentThread, OpenProcessToken, PROCESS_MITIGATION_POLICY,
    ProcessExtensionPointDisablePolicy, ProcessImageLoadPolicy, SetProcessMitigationPolicy,
};

/// Permissões do processo:
/// - SYSTEM e administradores: tudo (um token comum tem o grupo Administradores só para negar);
/// - a conta do usuário (e nenhuma outra logada no computador, R-66): `SYNCHRONIZE |
///   PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE`. O Explorer e o Gerenciador de Tarefas
///   continuam funcionando;
/// - dono (`OW`): só `READ_CONTROL`. Sem esta entrada, o dono do objeto (todo programa da conta)
///   poderia reescrever a lista e devolver a si o acesso.
fn permissoes() -> io::Result<String> {
    Ok(lista_de_acesso(0x0010_1001, &conta_atual()?))
}

/// O mesmo para cada thread: a conta do usuário só tem `SYNCHRONIZE |
/// THREAD_QUERY_LIMITED_INFORMATION`. A permissão do processo não vale para as threads: sem isto,
/// outro programa da conta mudaria os registradores de uma delas (`SetThreadContext`) e rodaria
/// código aqui dentro.
fn permissoes_thread() -> io::Result<String> {
    Ok(lista_de_acesso(0x0010_0800, &conta_atual()?))
}

fn lista_de_acesso(acesso: u32, conta: &str) -> String {
    format!("D:P(A;;0x1FFFFF;;;SY)(A;;0x1FFFFF;;;BA)(A;;{acesso:#x};;;{conta})(A;;0x20000;;;OW)")
}

/// SID da conta que roda este processo, como texto. O AppContainer do renderizador não a muda.
fn conta_atual() -> io::Result<String> {
    // `TOKEN_USER` seguido do SID, que tem no máximo 68 bytes; `u64` alinha a estrutura.
    let mut dados = [0u64; 16];
    let mut texto: *mut u16 = ptr::null_mut();
    // SAFETY: token do próprio processo, fechado uma vez; saída com o tamanho informado; o SID
    // aponta para dentro de `dados`, vivo até o fim; `texto` recebe memória do LocalAlloc.
    unsafe {
        let mut token: HANDLE = ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut usados = 0u32;
        let leu = GetTokenInformation(
            token,
            TokenUser,
            dados.as_mut_ptr().cast(),
            size_of_val(&dados) as u32,
            &mut usados,
        ) != 0;
        let erro = io::Error::last_os_error();
        CloseHandle(token);
        if !leu {
            return Err(erro);
        }
        let usuario = &*dados.as_ptr().cast::<TOKEN_USER>();
        if ConvertSidToStringSidW(usuario.User.Sid, &mut texto) == 0 {
            return Err(io::Error::last_os_error());
        }
        let n = (0..).take_while(|i| *texto.add(*i) != 0).count();
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(texto, n));
        LocalFree(texto.cast());
        Ok(sid)
    }
}

/// Descritor de segurança a partir do SDDL; quem chama libera com `LocalFree`.
fn descritor_de(sddl: &str) -> io::Result<PSECURITY_DESCRIPTOR> {
    let sddl: Vec<u16> = sddl.encode_utf16().chain(std::iter::once(0)).collect();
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
    Ok(descritor)
}

/// Aplica `descritor` a um processo ou thread.
///
/// # Safety
/// `objeto` tem de ser um handle válido (ou pseudo-handle) com `WRITE_DAC`, e `descritor`, válido.
unsafe fn aplicar(objeto: HANDLE, descritor: PSECURITY_DESCRIPTOR) -> bool {
    // SAFETY: garantido por quem chama.
    unsafe {
        SetKernelObjectSecurity(
            objeto,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            descritor,
        ) != 0
    }
}

fn trocar_permissoes(objeto: HANDLE, sddl: &str) -> io::Result<()> {
    let descritor = descritor_de(sddl)?;
    // SAFETY: handle válido de quem chama; descritor recém-criado.
    let ok = unsafe { aplicar(objeto, descritor) };
    let erro = io::Error::last_os_error();
    // SAFETY: memória do ConvertString…, liberada como a documentação pede.
    unsafe { LocalFree(descritor) };
    if ok { Ok(()) } else { Err(erro) }
}

/// Fecha a thread principal de um processo recém-criado, ainda suspenso.
///
/// # Safety
/// `thread` tem de ser um handle de thread válido com acesso total.
pub(crate) unsafe fn fechar_thread(thread: HANDLE) -> io::Result<()> {
    trocar_permissoes(thread, &permissoes_thread()?)
}

/// Descritor usado por [`ao_criar_thread`]; nulo até [`fechar_threads`]. Vive até o fim do processo.
static DESCRITOR_THREAD: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());

/// O carregador do Windows chama isto **dentro de cada thread nova**, antes do código dela,
/// inclusive as que o GTK, a GLib e o próprio Windows criam. Roda com a trava do carregador: só uma
/// chamada direta ao kernel, sem alocar.
unsafe extern "system" fn ao_criar_thread(_: *mut c_void, motivo: u32, _: *mut c_void) {
    const DLL_THREAD_ATTACH: u32 = 2;
    let descritor = DESCRITOR_THREAD.load(Ordering::Acquire);
    if motivo == DLL_THREAD_ATTACH && !descritor.is_null() {
        // SAFETY: pseudo-handle da thread atual; o descritor nunca é liberado.
        unsafe { aplicar(GetCurrentThread(), descritor) };
    }
}

#[link(name = "ntdll")]
unsafe extern "system" {
    /// Próxima thread do processo que aceita o acesso pedido (existe desde o Windows Vista).
    fn NtGetNextThread(
        processo: HANDLE,
        anterior: HANDLE,
        acesso: u32,
        atributos: u32,
        opcoes: u32,
        proxima: *mut HANDLE,
    ) -> i32;
}

const STATUS_NO_MORE_ENTRIES: i32 = 0x8000_001A_u32 as i32;

type RetornoTls = unsafe extern "system" fn(*mut c_void, u32, *mut c_void);

/// Entrada na tabela de retornos TLS do executável (`.CRT$XL?`), a mesma que o std do Rust usa.
#[used]
#[unsafe(link_section = ".CRT$XLC")]
static RETORNO_TLS: RetornoTls = ao_criar_thread;

/// Fecha as threads deste processo aos outros programas da conta: as que já existem e as futuras.
/// A permissão padrão do token faria o mesmo, mas passaria aos processos filhos (o navegador aberto
/// por um link). Devolve se todas as atuais foram fechadas.
#[must_use]
pub fn fechar_threads() -> bool {
    // SAFETY: leitura de um estático nosso; volátil para o ligador não descartar a entrada TLS.
    unsafe { ptr::read_volatile(&raw const RETORNO_TLS) };
    if DESCRITOR_THREAD.load(Ordering::Acquire).is_null() {
        let Ok(novo) = permissoes_thread().and_then(|p| descritor_de(&p)) else {
            return false;
        };
        DESCRITOR_THREAD.store(novo, Ordering::Release);
    }
    let descritor = DESCRITOR_THREAD.load(Ordering::Acquire);
    const WRITE_DAC: u32 = 0x0004_0000;
    // SAFETY: percorre só as threads deste processo; cada handle recebido é fechado uma vez, depois
    // de servir de ponto de partida para o próximo.
    unsafe {
        // Dentro do AppContainer a fotografia do Toolhelp vem vazia; esta chamada não depende dela.
        let mut todas = aplicar(GetCurrentThread(), descritor);
        let mut anterior: HANDLE = ptr::null_mut();
        loop {
            let mut proxima: HANDLE = ptr::null_mut();
            let estado =
                NtGetNextThread(GetCurrentProcess(), anterior, WRITE_DAC, 0, 0, &mut proxima);
            if !anterior.is_null() {
                CloseHandle(anterior);
            }
            // Fim da lista. As que já estão fechadas são puladas pelo próprio kernel.
            if estado < 0 {
                return todas && estado == STATUS_NO_MORE_ENTRIES;
            }
            todas &= aplicar(proxima, descritor);
            anterior = proxima;
        }
    }
}

/// Fecha `processo` aos outros programas da conta. Handles já abertos (o de quem o criou)
/// continuam valendo.
pub fn fechar_a_outros(processo: BorrowedHandle<'_>) -> io::Result<()> {
    trocar_permissoes(processo.as_raw_handle() as HANDLE, &permissoes()?)
}

fn politica(qual: PROCESS_MITIGATION_POLICY, bits: u32) -> bool {
    // SAFETY: as duas políticas usadas são um DWORD de bits; vale para o processo atual.
    unsafe { SetProcessMitigationPolicy(qual, (&raw const bits).cast(), size_of::<u32>()) != 0 }
}

/// Blinda o processo atual. Chamar no começo do `main`. Cada barreira é independente; a que falhar
/// vem no resultado, e o leitor segue funcionando sem ela, com aviso na janela (R-68).
#[must_use]
pub fn blindar_processo_atual() -> Vec<&'static str> {
    let mut falhas = Vec::new();
    // SAFETY: pseudo-handle do processo atual, sempre válido.
    let trocou = permissoes().and_then(|p| trocar_permissoes(unsafe { GetCurrentProcess() }, &p));
    if trocou.is_err() {
        falhas.push("permissões do processo");
    }
    if !fechar_threads() {
        falhas.push("permissões das threads");
    }
    // `DisableExtensionPoints`: nenhuma DLL entra aqui por AppInit_DLLs nem por gancho global de
    // janela ou teclado (`SetWindowsHookEx` com DLL).
    if !politica(ProcessExtensionPointDisablePolicy, 1) {
        falhas.push("pontos de extensão");
    }
    // `NoLowMandatoryLabelImages`: DLL gravada por processo de integridade baixa não carrega.
    if !politica(ProcessImageLoadPolicy, 1 << 1) {
        falhas.push("carga de DLL");
    }
    // SAFETY: só muda a configuração do relatório de erros deste processo: sem o heap.
    if unsafe { WerSetFlags(WER_FAULT_REPORTING_FLAG_NOHEAP) } < 0 {
        falhas.push("relatório de erros");
    }
    falhas
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::io::AsHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, OpenThread, PROCESS_CREATE_THREAD, PROCESS_DUP_HANDLE,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, PROCESS_VM_OPERATION,
        PROCESS_VM_READ, PROCESS_VM_WRITE,
    };

    const WRITE_DAC: u32 = 0x0004_0000;
    const WRITE_OWNER: u32 = 0x0008_0000;

    fn abre(pid: u32, acesso: u32) -> bool {
        // SAFETY: consulta por PID; o handle, se vier, é fechado logo.
        let h = unsafe { OpenProcess(acesso, 0, pid) };
        if h.is_null() {
            return false;
        }
        // SAFETY: handle novo, nosso.
        unsafe { CloseHandle(h) };
        true
    }

    #[test]
    fn outro_programa_da_conta_nao_abre_a_memoria() {
        if crate::instalacao::processo_elevado() {
            eprintln!("rodando elevado: administrador abre tudo, teste sem sentido aqui");
            return;
        }
        let mut filho = std::process::Command::new("ping")
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .expect("processo de teste");
        let pid = filho.id();
        let antes = abre(pid, PROCESS_VM_READ);
        let trocou = fechar_a_outros(filho.as_handle());
        let abertos: Vec<u32> = [
            PROCESS_VM_READ,
            PROCESS_VM_WRITE,
            PROCESS_VM_OPERATION,
            PROCESS_CREATE_THREAD,
            PROCESS_DUP_HANDLE,
            WRITE_DAC,
            WRITE_OWNER,
        ]
        .into_iter()
        .filter(|a| abre(pid, *a))
        .collect();
        let basico = abre(pid, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE);
        let _ = filho.kill();
        let _ = filho.wait();
        assert!(
            antes,
            "sem a troca, qualquer programa da conta lê a memória"
        );
        trocou.expect("trocar permissões");
        assert!(abertos.is_empty(), "acessos ainda permitidos: {abertos:x?}");
        assert!(basico, "consultar e encerrar têm de continuar valendo");
    }

    /// Outra conta logada no mesmo computador não encerra nem consulta o leitor (R-66).
    #[test]
    fn so_a_conta_do_usuario_recebe_acesso() {
        let conta = conta_atual().expect("SID da conta");
        assert!(conta.starts_with("S-1-"), "{conta}");
        for lista in [permissoes().unwrap(), permissoes_thread().unwrap()] {
            assert!(lista.contains(&format!(";;;{conta})")), "{lista}");
            // Interativos, Todos, Autenticados e Usuários.
            for grupo in ["IU", "WD", "AU", "BU"] {
                assert!(!lista.contains(&format!(";;;{grupo})")), "{lista}");
            }
            // SAFETY: descritor recém-criado, liberado uma vez.
            unsafe { LocalFree(descritor_de(&lista).expect("SDDL aceito")) };
        }
    }

    #[test]
    fn threads_atuais_e_novas_ficam_fechadas() {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThreadId, THREAD_GET_CONTEXT, THREAD_SET_CONTEXT, THREAD_SUSPEND_RESUME,
        };
        if crate::instalacao::processo_elevado() {
            eprintln!("rodando elevado: administrador abre tudo, teste sem sentido aqui");
            return;
        }
        let abertos = |tid: u32| -> Vec<u32> {
            [
                THREAD_SET_CONTEXT,
                THREAD_GET_CONTEXT,
                THREAD_SUSPEND_RESUME,
                WRITE_DAC,
            ]
            .into_iter()
            .filter(|a| {
                // SAFETY: consulta por TID; o handle, se vier, é fechado logo.
                let h = unsafe { OpenThread(*a, 0, tid) };
                if !h.is_null() {
                    // SAFETY: handle novo, nosso.
                    unsafe { CloseHandle(h) };
                }
                !h.is_null()
            })
            .collect()
        };
        // SAFETY: sem argumentos.
        let atual = unsafe { GetCurrentThreadId() };
        assert!(fechar_threads());
        assert!(abertos(atual).is_empty(), "thread que já existia");
        std::thread::scope(|e| {
            e.spawn(|| {
                // SAFETY: sem argumentos.
                let nova = unsafe { GetCurrentThreadId() };
                assert!(abertos(nova).is_empty(), "thread criada depois");
            });
        });
    }
}
