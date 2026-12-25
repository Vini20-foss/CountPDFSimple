//! `free` que zera antes de liberar, para as cópias da senha que o poppler deixa no heap (Windows).
//!
//! O poppler, a libstdc++ e a GLib liberam memória pelo `free` da UCRT, que cada DLL chama por um
//! ponteiro na própria tabela de importação. Aqui esse ponteiro é trocado pelo nosso, que apaga o
//! bloco e chama o verdadeiro. Não altera o poppler nem código executável (que a mitigação ACG
//! proíbe): só ponteiros de dados. Fora de um [`Zerando`], custa a leitura de uma variável por
//! chamada. A janela inclui este arquivo por `#[path]`, para o que o GTK libera durante o diálogo da
//! senha (R-67).

use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
use windows_sys::Win32::System::Diagnostics::Debug::{
    IMAGE_DIRECTORY_ENTRY_IMPORT, IMAGE_NT_HEADERS64,
};
use windows_sys::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GetModuleFileNameW, GetModuleHandleExW,
    GetModuleHandleW, GetProcAddress,
};
use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect};
use windows_sys::Win32::System::ProcessStatus::K32EnumProcessModules;
use windows_sys::Win32::System::SystemServices::{IMAGE_DOS_HEADER, IMAGE_IMPORT_DESCRIPTOR};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

type Free = unsafe extern "C" fn(*mut c_void);
type Realloc = unsafe extern "C" fn(*mut c_void, usize) -> *mut c_void;

unsafe extern "C" {
    fn malloc(tamanho: usize) -> *mut c_void;
    fn _msize(bloco: *mut c_void) -> usize;
}

/// Os verdadeiros, da UCRT. Preenchidos antes de qualquer tabela ser trocada.
static REAIS: OnceLock<(Free, Realloc)> = OnceLock::new();
/// Quantos [`Zerando`] existem.
static ZERANDO: AtomicUsize = AtomicUsize::new(0);

fn zerando() -> bool {
    ZERANDO.load(Ordering::Relaxed) != 0
}

unsafe extern "C" fn liberar(bloco: *mut c_void) {
    let Some((free, _)) = REAIS.get() else {
        return;
    };
    if !bloco.is_null() && zerando() {
        // SAFETY: bloco vivo da UCRT, entregue para ser liberado; `_msize` é o tamanho útil dele.
        unsafe { bloco.cast::<u8>().write_bytes(0, _msize(bloco)) };
        // Sem isto o compilador poderia descartar a escrita num bloco que vai ser liberado.
        std::hint::black_box(bloco);
    }
    // SAFETY: repassa ao `free` verdadeiro o que quem chamou lhe entregaria.
    unsafe { free(bloco) }
}

/// O `realloc` pode mudar o bloco de lugar e liberar o antigo por dentro da UCRT, sem passar por
/// [`liberar`]: enquanto se zera, ele é feito em passos.
unsafe extern "C" fn realocar(bloco: *mut c_void, tamanho: usize) -> *mut c_void {
    let Some((_, realloc)) = REAIS.get() else {
        return std::ptr::null_mut();
    };
    if bloco.is_null() || !zerando() {
        // SAFETY: repassa os argumentos de quem chamou.
        return unsafe { realloc(bloco, tamanho) };
    }
    // SAFETY: `bloco` é vivo e tem `_msize` bytes; `novo` tem `tamanho`; não se sobrepõem.
    unsafe {
        if tamanho == 0 {
            liberar(bloco);
            return std::ptr::null_mut();
        }
        let novo = malloc(tamanho);
        if !novo.is_null() {
            let copiar = _msize(bloco).min(tamanho);
            std::ptr::copy_nonoverlapping(bloco.cast::<u8>(), novo.cast::<u8>(), copiar);
            liberar(bloco);
        }
        novo
    }
}

/// Uma referência ao módulo, que o impede de ser descarregado enquanto existe. O Windows carrega e
/// descarrega DLLs por conta própria em outras threads: uma da lista pode sumir antes de ser lida
/// (visto em cerca de 3% dos inícios com a máquina ocupada, EP-CPS-66).
struct Preso(HMODULE);

impl Preso {
    fn novo(modulo: HMODULE) -> Option<Preso> {
        let mut h: HMODULE = std::ptr::null_mut();
        // SAFETY: com FROM_ADDRESS o ponteiro é só um endereço procurado na lista do carregador,
        // nunca lido; falha se nada estiver carregado ali.
        let ok = unsafe {
            GetModuleHandleExW(
                GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
                modulo.cast_const().cast(),
                &mut h,
            )
        };
        (ok != 0).then_some(Preso(h))
    }
}

impl Drop for Preso {
    fn drop(&mut self) {
        // SAFETY: devolve a referência obtida em `novo`.
        unsafe { FreeLibrary(self.0) };
    }
}

/// DLL do Windows (na pasta do sistema): não recebe a senha e não é mexida.
fn do_sistema(modulo: HMODULE) -> bool {
    let mut nome = [0u16; 1024];
    // SAFETY: buffer do tamanho informado; módulo carregado neste processo.
    let n = unsafe { GetModuleFileNameW(modulo, nome.as_mut_ptr(), nome.len() as u32) };
    let nome = String::from_utf16_lossy(&nome[..n as usize]).to_lowercase();
    let raiz = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    nome.starts_with(&raiz.to_lowercase())
}

/// Troca cada `de` por `para` na tabela de importação do módulo; devolve quantas entradas trocou.
///
/// # Safety
/// `modulo` tem de ser um módulo carregado e continuar assim durante a chamada (ver [`Preso`]).
unsafe fn trocar(modulo: HMODULE, trocas: &[(usize, usize)]) -> usize {
    let base = modulo.cast::<u8>().cast_const();
    let mut n = 0;
    // SAFETY: cabeçalhos e tabela de importação de uma imagem que o carregador já validou e
    // resolveu; as listas terminam em zero. A troca do ponteiro é atômica e a página volta à
    // proteção que tinha.
    unsafe {
        let dos = &*base.cast::<IMAGE_DOS_HEADER>();
        let nt = &*base.add(dos.e_lfanew as usize).cast::<IMAGE_NT_HEADERS64>();
        let dir = nt.OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_IMPORT as usize];
        if dir.VirtualAddress == 0 {
            return 0;
        }
        let mut d = base
            .add(dir.VirtualAddress as usize)
            .cast::<IMAGE_IMPORT_DESCRIPTOR>();
        while (*d).Name != 0 {
            let mut entrada = base.add((*d).FirstThunk as usize).cast::<usize>();
            while *entrada != 0 {
                if let Some((_, para)) = trocas.iter().find(|(de, _)| *de == *entrada) {
                    let tamanho = size_of::<usize>();
                    let mut antes = 0;
                    if VirtualProtect(entrada.cast(), tamanho, PAGE_READWRITE, &mut antes) != 0 {
                        AtomicUsize::from_ptr(entrada.cast_mut()).store(*para, Ordering::Release);
                        VirtualProtect(entrada.cast(), tamanho, antes, &mut antes);
                        n += 1;
                    }
                }
                entrada = entrada.add(1);
            }
            d = d.add(1);
        }
    }
    n
}

/// Instala nas DLLs já carregadas (o poppler é ligado ao executável, então está sempre lá). Só
/// trabalha na primeira vez. `false` = não deu; quem chama usa o plano B.
fn instalar() -> bool {
    static FEITO: OnceLock<bool> = OnceLock::new();
    *FEITO.get_or_init(|| {
        let ucrt: Vec<u16> = "ucrtbase.dll\0".encode_utf16().collect();
        // SAFETY: nomes terminados em zero; as assinaturas são as documentadas da UCRT.
        let (free, realloc) = unsafe {
            let m = GetModuleHandleW(ucrt.as_ptr());
            if m.is_null() {
                return false;
            }
            let (Some(f), Some(r)) = (
                GetProcAddress(m, c"free".as_ptr().cast()),
                GetProcAddress(m, c"realloc".as_ptr().cast()),
            ) else {
                return false;
            };
            (
                std::mem::transmute::<unsafe extern "system" fn() -> isize, Free>(f),
                std::mem::transmute::<unsafe extern "system" fn() -> isize, Realloc>(r),
            )
        };
        let (free, realloc) = *REAIS.get_or_init(|| (free, realloc));
        let trocas = [
            (free as usize, liberar as Free as usize),
            (realloc as usize, realocar as Realloc as usize),
        ];
        let mut modulos: Vec<HMODULE> = vec![std::ptr::null_mut(); 1024];
        let capacidade = size_of_val(modulos.as_slice());
        let mut bytes = 0u32;
        // SAFETY: vetor com o tamanho informado; só o próprio processo.
        let ok = unsafe {
            K32EnumProcessModules(
                GetCurrentProcess(),
                modulos.as_mut_ptr(),
                capacidade as u32,
                &mut bytes,
            )
        };
        if ok == 0 || bytes as usize > capacidade {
            return false;
        }
        modulos.truncate(bytes as usize / size_of::<HMODULE>());
        let mut n = 0;
        for m in modulos.into_iter().filter_map(Preso::novo) {
            if !do_sistema(m.0) {
                // SAFETY: `m` segura o módulo na memória até o fim da volta.
                n += unsafe { trocar(m.0, &trocas) };
            }
        }
        n > 0
    })
}

/// Enquanto existe, todo bloco que as DLLs liberam é zerado antes.
pub struct Zerando(());

impl Zerando {
    pub fn novo() -> Option<Zerando> {
        if !instalar() {
            return None;
        }
        ZERANDO.fetch_add(1, Ordering::Relaxed);
        Some(Zerando(()))
    }
}

impl Drop for Zerando {
    fn drop(&mut self) {
        ZERANDO.fetch_sub(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "C" {
        fn g_malloc(tamanho: usize) -> *mut c_void;
        fn g_realloc(bloco: *mut c_void, tamanho: usize) -> *mut c_void;
        fn g_free(bloco: *mut c_void);
    }

    /// O efeito (nenhuma cópia da senha) é medido de fora, em `tests/protocolo_windows.rs`. Aqui,
    /// que a troca pega as DLLs e que alocar, crescer, encolher e liberar continua certo.
    #[test]
    fn alocacao_da_glib_continua_certa_enquanto_zera() {
        let zerando = Zerando::novo().expect("instalar nas DLLs");
        // SAFETY: memória da GLib usada dentro do tamanho pedido e liberada uma vez.
        unsafe {
            let mut p = g_malloc(32).cast::<u8>();
            for i in 0..32 {
                *p.add(i) = i as u8;
            }
            p = g_realloc(p.cast(), 100_000).cast();
            assert!((0..32).all(|i| *p.add(i) == i as u8), "ao crescer");
            p = g_realloc(p.cast(), 8).cast();
            assert!((0..8).all(|i| *p.add(i) == i as u8), "ao encolher");
            g_free(p.cast());
            g_free(std::ptr::null_mut());
        }
        drop(zerando);
        assert!(!super::zerando());
        assert!(Zerando::novo().is_some(), "a segunda vez reaproveita");
    }
}
