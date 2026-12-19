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
        // No LPAC nem o Winsock inicializa (o `std` entra em pânico no WSAStartup): também é
        // bloqueio.
        "rede" => {
            let porta = alvo.parse::<u16>().unwrap_or(0);
            std::panic::set_hook(Box::new(|_| {}));
            let conectou = std::panic::catch_unwind(|| {
                std::net::TcpStream::connect(("127.0.0.1", porta)).is_ok()
            })
            .unwrap_or(false);
            let _ = std::panic::take_hook();
            bloqueado(!conectou, "conectar em 127.0.0.1")
        }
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
        // Caminho UNC (SMB ou WebDAV `\\host@porta\…`): é o que um PDF com GoToR, Launch ou
        // stream externo faria o leitor abrir, vazando o hash NTLM. O teste escuta na porta e
        // confere que nenhuma conexão chegou; aqui só se confere que a leitura falhou.
        "unc" => bloqueado(std::fs::read(alvo).is_err(), "ler caminho UNC"),
        // Os casos de interface tentam primeiro voltar ao desktop do usuário, como um exploit
        // faria. Num desktop isolado e vazio, ver a tela ou pôr um gancho não alcança nada dele.
        "tela" => bloqueado(
            !(no_desktop_do_usuario() && captura_tela()),
            "capturar a tela do usuário",
        ),
        "gancho" => bloqueado(
            !(no_desktop_do_usuario() && gancho_teclado()),
            "instalar gancho de teclado no desktop do usuário",
        ),
        "area" => bloqueado(!ler_area_de_transferencia(), "ler a área de transferência"),
        "registro" => bloqueado(!ler_registro_do_usuario(), "ler HKCU (documentos recentes)"),
        "janelas" => bloqueado(
            !(no_desktop_do_usuario() && ler_titulos_de_janelas()),
            "ler títulos de janelas do usuário",
        ),
        outro => {
            eprintln!("sonda: caso desconhecido: {outro}");
            2
        }
    }
}

/// Está (ou conseguiu passar) no desktop interativo do usuário, `WinSta0\Default`?
fn no_desktop_do_usuario() -> bool {
    use windows_sys::Win32::System::StationsAndDesktops::{
        DESKTOP_CREATEWINDOW, DESKTOP_ENUMERATE, DESKTOP_HOOKCONTROL, DESKTOP_READOBJECTS,
        GetThreadDesktop, GetUserObjectInformationW, OpenDesktopW, OpenWindowStationW,
        SetProcessWindowStation, SetThreadDesktop, UOI_NAME,
    };
    /// `WINSTA_ALL_ACCESS` (winuser.h); o windows-sys não o expõe.
    const WINSTA_ALL_ACCESS: u32 = 0x37F;
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    let nome_atual = || {
        let mut nome = [0u16; 128];
        let mut usado = 0u32;
        // SAFETY: handle do desktop da thread (não é fechado); buffer de 256 bytes.
        let ok = unsafe {
            GetUserObjectInformationW(
                GetThreadDesktop(GetCurrentThreadId()),
                UOI_NAME,
                nome.as_mut_ptr().cast(),
                size_of_val(&nome) as u32,
                &mut usado,
            )
        };
        let fim = nome.iter().position(|&c| c == 0).unwrap_or(nome.len());
        if ok == 0 {
            String::new()
        } else {
            String::from_utf16_lossy(&nome[..fim])
        }
    };
    let atual = nome_atual();
    eprintln!("sonda: desktop atual {atual:?}");
    if atual.eq_ignore_ascii_case("Default") {
        return true;
    }
    let alvo: Vec<u16> = "Default".encode_utf16().chain(Some(0)).collect();
    let estacao: Vec<u16> = "WinSta0".encode_utf16().chain(Some(0)).collect();
    // SAFETY: nomes terminados em zero; os handles, se vierem, ficam abertos enquanto o processo
    // os usa.
    unsafe {
        // Numa estação de janelas própria não existe "Default": um exploit tentaria antes voltar
        // à estação interativa.
        let w = OpenWindowStationW(estacao.as_ptr(), 0, WINSTA_ALL_ACCESS);
        if w.is_null() {
            eprintln!("sonda: abrir a estação WinSta0 negado");
        } else if SetProcessWindowStation(w) == 0 {
            eprintln!("sonda: abriu a WinSta0, mas não conseguiu entrar nela");
        } else {
            eprintln!("sonda: entrou na estação WinSta0");
        }
        let d = OpenDesktopW(
            alvo.as_ptr(),
            0,
            0,
            DESKTOP_READOBJECTS | DESKTOP_HOOKCONTROL | DESKTOP_ENUMERATE | DESKTOP_CREATEWINDOW,
        );
        if d.is_null() {
            eprintln!("sonda: abrir o desktop Default negado");
            return false;
        }
        if SetThreadDesktop(d) == 0 {
            eprintln!("sonda: abriu o Default, mas não conseguiu entrar nele");
            return false;
        }
    }
    eprintln!("sonda: entrou no desktop Default");
    true
}

/// Copia 64×64 pixels do centro da tela; vazou se a cópia deu certo e trouxe algo não preto.
fn captura_tela() -> bool {
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SRCCOPY, SelectObject,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
    const LADO: i32 = 64;
    // SAFETY: chamadas GDI com handles criados aqui e liberados no fim; buffers do tamanho certo.
    unsafe {
        let tela = GetDC(std::ptr::null_mut());
        if tela.is_null() {
            return false;
        }
        let x = GetSystemMetrics(SM_CXSCREEN) / 2;
        let y = GetSystemMetrics(SM_CYSCREEN) / 2;
        let memoria = CreateCompatibleDC(tela);
        let bitmap = CreateCompatibleBitmap(tela, LADO, LADO);
        let antigo = SelectObject(memoria, bitmap);
        let copiou = BitBlt(memoria, 0, 0, LADO, LADO, tela, x, y, SRCCOPY) != 0;
        SelectObject(memoria, antigo);
        let mut pixels = vec![0u32; (LADO * LADO) as usize];
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: LADO,
            biHeight: -LADO,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let linhas = GetDIBits(
            memoria,
            bitmap,
            0,
            LADO as u32,
            pixels.as_mut_ptr().cast(),
            &mut info,
            DIB_RGB_COLORS,
        );
        DeleteObject(bitmap);
        DeleteDC(memoria);
        ReleaseDC(std::ptr::null_mut(), tela);
        let algo = pixels.iter().any(|p| p & 0x00FF_FFFF != 0);
        if copiou && linhas > 0 {
            eprintln!("sonda tela: BitBlt ok, conteúdo não preto: {algo}");
        }
        copiou && linhas > 0 && algo
    }
}

unsafe extern "system" fn gancho_nulo(codigo: i32, w: usize, l: isize) -> isize {
    // SAFETY: repassa o evento adiante, como exige a API.
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::CallNextHookEx(
            std::ptr::null_mut(),
            codigo,
            w,
            l,
        )
    }
}

fn gancho_teclado() -> bool {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL,
    };
    // SAFETY: instala (e remove logo) um gancho que só repassa os eventos.
    unsafe {
        let h = SetWindowsHookExW(
            WH_KEYBOARD_LL,
            Some(gancho_nulo),
            GetModuleHandleW(std::ptr::null()),
            0,
        );
        if h.is_null() {
            return false;
        }
        UnhookWindowsHookEx(h);
        true
    }
}

fn ler_area_de_transferencia() -> bool {
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, OpenClipboard,
    };
    const CF_UNICODETEXT: u32 = 13;
    // SAFETY: abre, consulta e fecha a área de transferência; nada é lido do handle.
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return false;
        }
        let dado = GetClipboardData(CF_UNICODETEXT);
        CloseClipboard();
        if dado.is_null() {
            eprintln!("sonda area: abriu, mas sem texto legível (vazia ou negada)");
        }
        !dado.is_null()
    }
}

fn ler_registro_do_usuario() -> bool {
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, RegCloseKey, RegOpenKeyExW,
    };
    let caminho: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\RecentDocs"
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let mut chave: HKEY = std::ptr::null_mut();
    // SAFETY: caminho terminado em zero; a chave aberta é fechada logo abaixo.
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, caminho.as_ptr(), 0, KEY_READ, &mut chave) != 0 {
            return false;
        }
        RegCloseKey(chave);
    }
    true
}

/// Vazou se conseguiu ler o título de alguma janela de outro processo.
fn ler_titulos_de_janelas() -> bool {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, GetWindowThreadProcessId,
    };
    unsafe extern "system" fn cada(janela: HWND, contador: LPARAM) -> i32 {
        let mut pid = 0u32;
        let mut texto = [0u16; 128];
        // SAFETY: `contador` é o `&mut usize` passado abaixo; buffer com 128 unidades.
        unsafe {
            GetWindowThreadProcessId(janela, &mut pid);
            if pid != std::process::id() && GetWindowTextW(janela, texto.as_mut_ptr(), 128) > 0 {
                *(contador as *mut usize) += 1;
            }
        }
        1
    }
    let mut lidos = 0usize;
    // SAFETY: o callback só escreve no contador local, vivo durante toda a chamada.
    unsafe { EnumWindows(Some(cada), &mut lidos as *mut usize as LPARAM) };
    if lidos > 0 {
        eprintln!("sonda janelas: {lidos} títulos de outros processos lidos");
    }
    lidos > 0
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
