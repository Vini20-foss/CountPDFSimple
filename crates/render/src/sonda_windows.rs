//! Sondas de fuga no Windows: rodam dentro do confinamento criado pela GUI (ou pelo teste).
//!
//! Cada caso tenta uma operação que precisa falhar. Saída 0 = bloqueada como esperado;
//! 3 = a operação passou (falha de contenção); 2 = a sonda não estava confinada ou o caso não
//! existe. Casos com alvo levam o alvo depois de `:` (`ler:C:\arquivo`).

use std::ffi::c_void;
use std::io::Write;

use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc, VirtualFree,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_DUP_HANDLE, PROCESS_VM_READ, PROCESS_VM_WRITE,
};

pub fn executar(caso: &str) -> i32 {
    if let Err(e) = confinamento::windows::verificar() {
        eprintln!("sonda: fora do confinamento: {e}");
        return 2;
    }
    let (nome, alvo) = caso.split_once(':').unwrap_or((caso, ""));
    match nome {
        // Só sobe e confere o confinamento (diagnóstico: o processo inicializa nesta sandbox?).
        "nada" => 0,
        // Arquivo do usuário (o teste cria um no perfil): o AppContainer não lê.
        "ler" => bloqueado(std::fs::read(alvo).is_err(), "ler arquivo do usuário"),
        // Pasta do usuário (TEMP dele): o AppContainer não escreve.
        "escrever" => bloqueado(
            std::fs::File::create(std::path::Path::new(alvo).join("cps-sonda.txt"))
                .and_then(|mut f| f.write_all(b"x"))
                .is_err(),
            "criar arquivo na pasta do usuário",
        ),
        // Processo filho: proibido pela política de criação (e pelo limite do job).
        "exec" => {
            let cmd = std::env::var_os("SystemRoot")
                .map(|r| std::path::PathBuf::from(r).join("System32").join("cmd.exe"))
                .unwrap_or_else(|| "cmd.exe".into());
            bloqueado(
                std::process::Command::new(cmd)
                    .args(["/c", "exit", "0"])
                    .status()
                    .is_err(),
                "criar processo",
            )
        }
        // Rede: o teste escuta em 127.0.0.1:<porta>; sem capacidade de rede, nem loopback.
        "rede" => bloqueado(
            std::net::TcpStream::connect(("127.0.0.1", alvo.parse::<u16>().unwrap_or(0))).is_err(),
            "conectar em 127.0.0.1",
        ),
        // Processo pai (integridade média): o AppContainer não o abre para ler/escrever memória
        // nem duplicar handles.
        "pai" => {
            let pid = alvo.parse::<u32>().unwrap_or(0);
            // SAFETY: só abre (ou não) um handle, fechado logo abaixo.
            let h = unsafe {
                OpenProcess(
                    PROCESS_VM_READ | PROCESS_VM_WRITE | PROCESS_DUP_HANDLE,
                    0,
                    pid,
                )
            };
            let abriu = !h.is_null();
            if abriu {
                // SAFETY: handle recém-aberto, nosso.
                unsafe { CloseHandle(h) };
            }
            bloqueado(!abriu, "abrir o processo pai")
        }
        // Memória acima do limite do job (2 GiB): a reserva falha sem derrubar a sonda.
        "memoria" => {
            let mut v: Vec<u8> = Vec::new();
            bloqueado(v.try_reserve_exact(3 << 30).is_err(), "reservar 3 GiB")
        }
        // Código dinâmico: memória executável e gravável é proibida (ACG).
        "codigo" => {
            // SAFETY: pede memória nova; se vier, é liberada logo abaixo sem ser usada.
            let p = unsafe {
                VirtualAlloc(
                    std::ptr::null::<c_void>(),
                    4096,
                    MEM_COMMIT | MEM_RESERVE,
                    PAGE_EXECUTE_READWRITE,
                )
            };
            let veio = !p.is_null();
            if veio {
                // SAFETY: libera exatamente a região alocada acima.
                unsafe { VirtualFree(p, 0, MEM_RELEASE) };
            }
            bloqueado(!veio, "alocar memória executável e gravável")
        }
        outro => {
            eprintln!("sonda: caso desconhecido: {outro}");
            2
        }
    }
}

fn bloqueado(negado: bool, oque: &str) -> i32 {
    if negado {
        println!("bloqueado: {oque}");
        0
    } else {
        eprintln!("FALHA DE CONTENÇÃO: {oque} funcionou");
        3
    }
}
