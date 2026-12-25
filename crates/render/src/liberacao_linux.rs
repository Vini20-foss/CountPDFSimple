//! `free` que zera antes de liberar, para as cópias da senha que as bibliotecas deixam no heap
//! (Linux): o poppler no renderizador; o GTK e o Wayland na janela, que inclui este arquivo por
//! `#[path]`.
//!
//! No Linux o carregador procura cada símbolo primeiro no executável. O `free` e o `realloc`
//! definidos aqui passam a valer para o processo inteiro, sem alterar nenhuma biblioteca: apagam o
//! bloco e chamam os verdadeiros. Fora de um [`Zerando`], custam a leitura de uma variável por
//! chamada. É o mesmo efeito de `liberacao.rs`, do Windows.
//!
//! O `build.rs` de cada executável exporta os símbolos; [`Zerando::novo`] confere se valeram. O
//! ASan define o próprio `free` e não pode ser compilado junto: `--cfg cps_asan` deixa estes de
//! fora.

use std::ffi::{CStr, c_void};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

type Free = unsafe extern "C" fn(*mut c_void);
type Realloc = unsafe extern "C" fn(*mut c_void, usize) -> *mut c_void;

/// Quantos [`Zerando`] existem.
static ZERANDO: AtomicUsize = AtomicUsize::new(0);

/// Um `dlsym` de [`verdadeiro`] está em andamento.
static PROCURANDO: AtomicBool = AtomicBool::new(false);

/// O próximo `nome` depois do executável: o da glibc, ou o de um alocador posto na frente dela por
/// `LD_PRELOAD` (hardened_malloc, jemalloc), de onde vêm então os blocos.
///
/// `None`: já há uma procura em andamento. O próprio `dlsym` chama `free`, para soltar a mensagem de
/// um erro anterior: sem esta saída, a primeira procura chamaria a si mesma até estourar a pilha
/// (no Arch, a `libsystemd` deixa um erro desses ao ser carregada).
fn verdadeiro(guardado: &AtomicUsize, nome: &CStr) -> Option<usize> {
    let mut f = guardado.load(Ordering::Relaxed);
    if f == 0 {
        if PROCURANDO.swap(true, Ordering::Relaxed) {
            return None;
        }
        // SAFETY: nome terminado em zero; só consulta as bibliotecas já carregadas.
        f = unsafe { libc::dlsym(libc::RTLD_NEXT, nome.as_ptr()) } as usize;
        if f == 0 {
            // Impossível com uma libc carregada; seguir seria saltar para o endereço zero.
            std::process::abort();
        }
        guardado.store(f, Ordering::Relaxed);
        PROCURANDO.store(false, Ordering::Relaxed);
    }
    Some(f)
}

fn free_verdadeiro() -> Option<Free> {
    static F: AtomicUsize = AtomicUsize::new(0);
    // SAFETY: endereço de `free`, com a assinatura do C.
    verdadeiro(&F, c"free").map(|f| unsafe { std::mem::transmute::<usize, Free>(f) })
}

fn realloc_verdadeiro() -> Option<Realloc> {
    static F: AtomicUsize = AtomicUsize::new(0);
    // SAFETY: endereço de `realloc`, com a assinatura do C.
    verdadeiro(&F, c"realloc").map(|f| unsafe { std::mem::transmute::<usize, Realloc>(f) })
}

fn zerando() -> bool {
    ZERANDO.load(Ordering::Relaxed) != 0
}

#[cfg_attr(not(cps_asan), unsafe(export_name = "free"))]
unsafe extern "C" fn liberar(bloco: *mut c_void) {
    if !bloco.is_null() && zerando() {
        // SAFETY: bloco vivo do alocador, entregue para ser liberado; `malloc_usable_size` é o
        // tamanho útil dele.
        unsafe {
            bloco
                .cast::<u8>()
                .write_bytes(0, libc::malloc_usable_size(bloco))
        };
        // Sem isto o compilador poderia descartar a escrita num bloco que vai ser liberado.
        std::hint::black_box(bloco);
    }
    // Durante a procura (ver [`verdadeiro`]) o bloco fica sem liberar: poucos bytes, uma vez.
    if let Some(livre) = free_verdadeiro() {
        // SAFETY: repassa ao `free` verdadeiro o que quem chamou lhe entregaria.
        unsafe { livre(bloco) }
    }
}

/// O `realloc` pode mudar o bloco de lugar, ou cortar a sobra dele, sem passar por [`liberar`]:
/// enquanto se zera, ele é feito em passos.
#[cfg_attr(not(cps_asan), unsafe(export_name = "realloc"))]
unsafe extern "C" fn realocar(bloco: *mut c_void, tamanho: usize) -> *mut c_void {
    // Durante a procura (ver [`verdadeiro`]) também segue em passos.
    if (bloco.is_null() || !zerando())
        && let Some(muda) = realloc_verdadeiro()
    {
        // SAFETY: repassa os argumentos de quem chamou.
        return unsafe { muda(bloco, tamanho) };
    }
    if bloco.is_null() {
        // SAFETY: `realloc` de nulo é `malloc`.
        return unsafe { libc::malloc(tamanho) };
    }
    // SAFETY: `bloco` é vivo e tem `malloc_usable_size` bytes; `novo` tem `tamanho`; não se
    // sobrepõem.
    unsafe {
        if tamanho == 0 {
            liberar(bloco);
            return std::ptr::null_mut();
        }
        let novo = libc::malloc(tamanho);
        if !novo.is_null() {
            let copiar = libc::malloc_usable_size(bloco).min(tamanho);
            std::ptr::copy_nonoverlapping(bloco.cast::<u8>(), novo.cast::<u8>(), copiar);
            liberar(bloco);
        }
        novo
    }
}

/// `free_sized` e `free_aligned_sized` (C23): a GLib os usa quando a libc tem, e o da libc não
/// passaria por [`liberar`]. O tamanho informado é dispensável: o alocador sabe o do bloco.
#[cfg_attr(not(cps_asan), unsafe(export_name = "free_sized"))]
unsafe extern "C" fn liberar_com_tamanho(bloco: *mut c_void, _tamanho: usize) {
    // SAFETY: mesmo contrato de `free`.
    unsafe { liberar(bloco) }
}

#[cfg_attr(not(cps_asan), unsafe(export_name = "free_aligned_sized"))]
unsafe extern "C" fn liberar_alinhado(bloco: *mut c_void, _alinhamento: usize, _tamanho: usize) {
    // SAFETY: mesmo contrato de `free`.
    unsafe { liberar(bloco) }
}

/// As bibliotecas chegam às nossas funções? `dlsym(RTLD_DEFAULT)` procura na mesma ordem que o
/// carregador usou para ligá-las. Sem a exportação, elas continuariam na glibc.
fn valendo() -> bool {
    let acha = |nome: &CStr| {
        // SAFETY: nome terminado em zero; só consulta a tabela de símbolos já carregada.
        unsafe { libc::dlsym(libc::RTLD_DEFAULT, nome.as_ptr()) as usize }
    };
    let com_tamanho: unsafe extern "C" fn(*mut c_void, usize) = liberar_com_tamanho;
    let alinhado: unsafe extern "C" fn(*mut c_void, usize, usize) = liberar_alinhado;
    acha(c"free") == liberar as Free as usize
        && acha(c"realloc") == realocar as Realloc as usize
        && acha(c"free_sized") == com_tamanho as usize
        && acha(c"free_aligned_sized") == alinhado as usize
}

/// Enquanto existe, todo bloco que o processo libera é zerado antes.
pub struct Zerando(());

impl Zerando {
    /// `None` = as funções não valeram; quem chama usa o plano B.
    pub fn novo() -> Option<Zerando> {
        if !valendo() {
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

/// `ZERANDO` vale para o processo inteiro: os testes que o usam se revezam.
#[cfg(all(test, not(cps_asan)))]
pub static REVEZAMENTO: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(all(test, not(cps_asan)))]
mod tests {
    use super::*;

    unsafe extern "C" {
        // Pelo nome, como as bibliotecas chamam.
        fn g_free(bloco: *mut c_void);
        fn g_realloc(bloco: *mut c_void, tamanho: usize) -> *mut c_void;
        fn free_sized(bloco: *mut c_void, tamanho: usize);
        fn free_aligned_sized(bloco: *mut c_void, alinhamento: usize, tamanho: usize);
    }

    /// O que passa do múltiplo de 1024 nos blocos medidos. Ao juntar um bloco livre com o vizinho, a
    /// glibc grava o tamanho nos últimos 8 bytes utilizáveis, e um tamanho com `0x41` pareceria resto
    /// do conteúdo. Com 16, a glibc reserva 8 bytes além do pedido, e o tamanho fica fora da leitura.
    const SOBRA: usize = 16;

    /// Quantos bytes de [`cheio`] sobraram num bloco já liberado. Lê a própria memória pelo kernel
    /// (`process_vm_readv`): ler por ponteiro um bloco liberado seria comportamento indefinido.
    /// Os 16 primeiros bytes ficam de fora: a glibc põe ali, sozinha, os ponteiros da lista de livres.
    fn restos(endereco: usize, tamanho: usize) -> usize {
        // Na pilha: um `Vec` deste tamanho reocuparia justamente o bloco liberado.
        let mut lido = [0xffu8; 8 * 1024];
        let lido = &mut lido[..tamanho - 16];
        let local = libc::iovec {
            iov_base: lido.as_mut_ptr().cast(),
            iov_len: lido.len(),
        };
        let remoto = libc::iovec {
            iov_base: (endereco + 16) as *mut c_void,
            iov_len: lido.len(),
        };
        // SAFETY: `local` é um vetor nosso com o tamanho informado; endereço remoto inválido só
        // devolve erro.
        let n = unsafe { libc::process_vm_readv(libc::getpid(), &local, 1, &remoto, 1, 0) };
        assert_eq!(
            n,
            lido.len() as isize,
            "{}",
            std::io::Error::last_os_error()
        );
        lido.iter().filter(|b| **b == 0x41).count()
    }

    /// Bloco cheio de `0x41`. O tamanho não é usado por mais ninguém no teste, para o heap não
    /// entregá-lo a outro no meio.
    fn cheio(tamanho: usize) -> *mut c_void {
        // SAFETY: bloco novo do tamanho pedido.
        unsafe {
            let p = libc::malloc(tamanho);
            assert!(!p.is_null());
            p.cast::<u8>().write_bytes(0x41, tamanho);
            // O compilador descartaria a escrita num bloco que só vai ser liberado.
            std::hint::black_box(p)
        }
    }

    #[test]
    fn zera_ao_liberar_e_a_alocacao_continua_certa() {
        const N: usize = 7 * 1024 + SOBRA;
        let _vez = REVEZAMENTO.lock().unwrap_or_else(|e| e.into_inner());
        // Sem zerar, o conteúdo fica no bloco livre: prova que `restos` enxerga.
        let p = cheio(N);
        // SAFETY: bloco vivo, liberado uma vez.
        unsafe { libc::free(p) };
        assert!(restos(p as usize, N) > N / 2, "o heap deveria guardar");

        let externo = Zerando::novo().expect("símbolos exportados pelo executável");
        // Um segundo que acaba antes não desliga o primeiro.
        drop(Zerando::novo().expect("segundo"));
        assert!(zerando());
        type Solta = unsafe fn(*mut c_void);
        let formas: [(&str, Solta); 5] = [
            // SAFETY (todas): bloco vivo de N bytes, liberado uma vez.
            ("free", |p| unsafe { libc::free(p) }),
            ("free_sized", |p| unsafe { free_sized(p, N) }),
            ("free_aligned_sized", |p| unsafe {
                free_aligned_sized(p, 16, N)
            }),
            ("g_free", |p| unsafe { g_free(p) }),
            ("realloc(p, 0)", |p| unsafe {
                assert!(libc::realloc(p, 0).is_null());
            }),
        ];
        for (nome, solta) in formas {
            let p = cheio(N);
            // SAFETY: ver `formas`.
            unsafe { solta(p) };
            assert_eq!(restos(p as usize, N), 0, "{nome}");
        }
        // SAFETY: memória usada dentro do tamanho pedido e liberada uma vez.
        unsafe {
            let velho = cheio(N);
            let mut p = libc::realloc(velho, 100_000).cast::<u8>();
            assert_ne!(p.cast(), velho);
            assert!((0..N).all(|i| *p.add(i) == 0x41), "ao crescer");
            assert_eq!(restos(velho as usize, N), 0, "bloco antigo do realloc");
            p = g_realloc(p.cast(), 24).cast();
            assert!((0..24).all(|i| *p.add(i) == 0x41), "ao encolher");
            g_free(p.cast());
            let novo = libc::realloc(std::ptr::null_mut(), 32);
            assert!(!novo.is_null(), "realloc de nulo aloca");
            libc::free(novo);
            libc::free(std::ptr::null_mut());
            let velho = cheio(64);
            let demais = libc::realloc(velho, std::hint::black_box(usize::MAX / 2));
            assert!(std::hint::black_box(demais).is_null(), "sem memória");
            let intacto = (0..64).all(|i| *velho.cast::<u8>().add(i) == 0x41);
            assert!(
                intacto,
                "sem memória, o bloco antigo continua de quem o pediu"
            );
            libc::free(velho);
        }
        drop(externo);
        assert!(!zerando());
        let p = cheio(N);
        // SAFETY: bloco vivo, liberado uma vez.
        unsafe { libc::free(p) };
        assert!(restos(p as usize, N) > N / 2, "desligado, não gasta tempo");
    }

    /// A `Senha` se apaga sozinha, sem depender do nosso `free`. Fica aqui porque o crate
    /// `protocolo` não tem `unsafe`, e só por ele se vê um bloco já liberado.
    #[test]
    fn a_senha_se_apaga_ao_sair_de_escopo() {
        const N: usize = 5 * 1024 + SOBRA;
        let _vez = REVEZAMENTO.lock().unwrap_or_else(|e| e.into_inner());
        assert!(!zerando());
        let texto = "A".repeat(N);
        let controle = texto.as_ptr() as usize;
        drop(std::hint::black_box(texto));
        assert!(restos(controle, N) > N / 2, "o heap deveria guardar");
        let senha = std::hint::black_box(protocolo::Senha::nova("A".repeat(N)));
        let onde = senha.como_str().as_ptr() as usize;
        drop(senha);
        assert_eq!(restos(onde, N), 0);
    }

    /// Um `free` chamado pelo `dlsym` que procura o `free` não pode procurar de novo.
    #[test]
    fn a_procura_nao_chama_a_si_mesma() {
        let _vez = REVEZAMENTO.lock().unwrap_or_else(|e| e.into_inner());
        assert!(free_verdadeiro().is_some() && realloc_verdadeiro().is_some());
        let vazio = AtomicUsize::new(0);
        PROCURANDO.store(true, Ordering::Relaxed);
        let durante = verdadeiro(&vazio, c"free");
        PROCURANDO.store(false, Ordering::Relaxed);
        assert_eq!(durante, None);
        assert_eq!(
            verdadeiro(&vazio, c"free"),
            free_verdadeiro().map(|f| f as usize)
        );
        assert!(!PROCURANDO.load(Ordering::Relaxed));
    }
}
