//! Defesas contra malware **sem** privilégio de administrador na máquina do usuário
//! (`docs/opencode/windows-plano.md`, modelo de ameaça, medidas 2 e 3).
//!
//! - [`restringir_busca_de_dll`]: a primeira coisa dos dois executáveis. Depois dela, toda DLL
//!   carregada em tempo de execução (módulos do GdkPixbuf, do GIO, DLLs que o próprio Windows
//!   carrega sob demanda) vem só da pasta do programa ou do System32, nunca do diretório atual
//!   nem do `PATH`, onde qualquer processo do usuário pode plantar uma DLL. As DLLs importadas
//!   direto pelo `.exe` já são procuradas primeiro na pasta dele.
//! - [`locais_graveis`]: a autoverificação. Instalado em `Program Files`, só administradores e o
//!   TrustedInstaller escrevem na pasta do programa. Se o usuário comum consegue escrever lá
//!   (cópia para uma pasta qualquer, ACL adulterada), um malware sem privilégio também consegue
//!   trocar o `cps.exe`, o renderizador ou uma DLL, e o leitor avisa.
//!
//! Nada aqui protege de administrador: ele é dono da máquina.

use std::fs::OpenOptions;
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION, HANDLE,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_TEMPORARY, FILE_FLAG_DELETE_ON_CLOSE,
};
use windows_sys::Win32::System::LibraryLoader::{
    LOAD_LIBRARY_SEARCH_APPLICATION_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories,
    SetDllDirectoryW,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// Só a pasta do programa e o System32 para DLLs carregadas em tempo de execução, e o diretório
/// atual fora da busca. Chamar antes de qualquer outra coisa no `main`.
pub fn restringir_busca_de_dll() -> io::Result<()> {
    // SAFETY: as duas funções só mudam a configuração de busca de DLL do próprio processo;
    // `SetDllDirectoryW` recebe uma string vazia terminada em zero, válida durante a chamada.
    unsafe {
        if SetDefaultDllDirectories(
            LOAD_LIBRARY_SEARCH_APPLICATION_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let vazio = [0u16];
        if SetDllDirectoryW(vazio.as_ptr()) == 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

/// O processo roda elevado (administrador com UAC aceito)? Elevado, tudo em `Program Files` é
/// gravável e a autoverificação não diz nada.
pub fn processo_elevado() -> bool {
    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: pseudo-handle do próprio processo; `token` recebe um handle fechado logo abaixo.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return false;
    }
    let mut elevacao = TOKEN_ELEVATION { TokenIsElevated: 0 };
    let mut tamanho = 0u32;
    // SAFETY: `elevacao` tem o tamanho informado; `token` é válido até o CloseHandle.
    let ok = unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            (&mut elevacao as *mut TOKEN_ELEVATION).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut tamanho,
        )
    };
    // SAFETY: handle aberto acima, fechado uma vez.
    unsafe { CloseHandle(token) };
    ok != 0 && elevacao.TokenIsElevated != 0
}

/// O processo atual consegue criar arquivos nesta pasta? Testa de verdade: cria um arquivo
/// oculto que o próprio Windows apaga ao fechar. Pasta inexistente conta como não gravável.
pub fn pasta_gravavel(pasta: &Path) -> bool {
    let agora = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let teste = pasta.join(format!(
        ".cps-teste-de-escrita-{}-{agora}",
        std::process::id()
    ));
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .attributes(FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_TEMPORARY)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
        .open(&teste)
        .is_ok()
}

/// O processo atual consegue abrir este arquivo para escrita (sem alterar nada)? Um arquivo em
/// uso pode recusar por compartilhamento, mas o Windows só checa o compartilhamento depois de
/// conceder o acesso: recusa por compartilhamento também quer dizer gravável.
pub fn arquivo_gravavel(arquivo: &Path) -> bool {
    match OpenOptions::new().write(true).open(arquivo) {
        Ok(_) => true,
        Err(e) => match e.raw_os_error().map(|c| c as u32) {
            Some(ERROR_SHARING_VIOLATION) => true,
            Some(ERROR_ACCESS_DENIED) | None => false,
            Some(_) => false,
        },
    }
}

/// Pastas e arquivos da instalação que o processo atual consegue alterar. Vazio = instalação
/// protegida. `pastas`/`arquivos` são relativos a `raiz` (a pasta do programa); os que não
/// existem são ignorados.
pub fn locais_graveis(raiz: &Path, pastas: &[&str], arquivos: &[&str]) -> Vec<PathBuf> {
    let mut achados = Vec::new();
    for p in pastas {
        let caminho = if p.is_empty() {
            raiz.to_path_buf()
        } else {
            raiz.join(p)
        };
        if caminho.is_dir() && pasta_gravavel(&caminho) {
            achados.push(caminho);
        }
    }
    for a in arquivos {
        let caminho = raiz.join(a);
        if caminho.is_file() && arquivo_gravavel(&caminho) {
            achados.push(caminho);
        }
    }
    achados
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pasta_temporaria(nome: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("cps-instalacao-{nome}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("criar pasta");
        p
    }

    #[test]
    fn pasta_do_usuario_e_gravavel_e_o_teste_nao_deixa_rastro() {
        let p = pasta_temporaria("gravavel");
        assert!(pasta_gravavel(&p));
        assert_eq!(
            std::fs::read_dir(&p).unwrap().count(),
            0,
            "o arquivo de teste ficou"
        );
        std::fs::write(p.join("cps.exe"), b"x").unwrap();
        assert!(arquivo_gravavel(&p.join("cps.exe")));
        let achados = locais_graveis(&p, &["", "nao-existe"], &["cps.exe", "nao-existe.dll"]);
        assert_eq!(achados, vec![p.clone(), p.join("cps.exe")]);
        std::fs::remove_dir_all(&p).unwrap();
    }

    #[test]
    fn system32_nao_e_gravavel_sem_elevacao() {
        if processo_elevado() {
            eprintln!("rodando elevado: teste sem sentido aqui");
            return;
        }
        let raiz = PathBuf::from(std::env::var_os("SystemRoot").expect("SystemRoot"));
        let sys = raiz.join("System32");
        assert!(!pasta_gravavel(&sys));
        assert!(!arquivo_gravavel(&sys.join("kernel32.dll")));
        assert!(locais_graveis(&sys, &[""], &["kernel32.dll", "ntdll.dll"]).is_empty());
    }

    #[test]
    fn busca_de_dll_restrita_nao_carrega_dll_do_diretorio_atual() {
        use windows_sys::Win32::Foundation::FreeLibrary;
        use windows_sys::Win32::System::LibraryLoader::LoadLibraryW;
        // Uma "DLL" plantada no diretório atual: com a busca restrita, o nome curto não a acha.
        let p = pasta_temporaria("dll");
        std::fs::copy(
            PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32\\version.dll"),
            p.join("cps-plantada.dll"),
        )
        .unwrap();
        let anterior = std::env::current_dir().unwrap();
        std::env::set_current_dir(&p).unwrap();
        restringir_busca_de_dll().expect("restringir");
        let nome: Vec<u16> = "cps-plantada.dll\0".encode_utf16().collect();
        // SAFETY: nome terminado em zero; o módulo, se carregado, é liberado logo.
        let h = unsafe { LoadLibraryW(nome.as_ptr()) };
        if !h.is_null() {
            // SAFETY: handle devolvido pelo LoadLibraryW acima.
            unsafe { FreeLibrary(h) };
        }
        std::env::set_current_dir(anterior).unwrap();
        let _ = std::fs::remove_dir_all(&p);
        assert!(h.is_null(), "DLL do diretório atual foi carregada");
    }
}
