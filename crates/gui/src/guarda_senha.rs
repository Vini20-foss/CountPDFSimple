//! Proteções da senha enquanto o diálogo está aberto, contra outros programas da mesma conta
//! (Windows, R-70). O olho do campo continua funcionando.
//!
//! - **Memória:** o que o GTK libera é zerado até o diálogo sumir ([`Zerando`]). Com o olho ligado,
//!   a senha ficava inteira para trás como a sequência dos desenhos das letras (R-67).
//! - **Tela:** com o olho ligado, a janela sai das capturas ([`Cobertura`]).
//! - **Teclado:** um gancho nosso recebe a tecla antes dos ganchos instalados antes dele, da entrada
//!   bruta e do estado das teclas, não a repassa e entrega o caractere direto ao campo
//!   ([`Teclado`]).
//!
//! Limites: não segura administrador nem driver. Um espião que instale o gancho dele **depois** do
//! nosso vem antes na fila; por isso o nosso é reinstalado depois de cada tecla, o que encurta a
//! vantagem dele e não a elimina. A cobertura da tela é um pedido ao Windows, que a Microsoft não
//! apresenta como garantia.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use adw::prelude::*;
use gtk::glib;
use gtk4 as gtk;
use libadwaita as adw;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Accessibility::{FILTERKEYS, SKF_STICKYKEYSON, STICKYKEYS};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, GetKeyboardLayout, ToUnicodeEx,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, FKF_FILTERKEYSON, GetForegroundWindow, HC_ACTION, HHOOK,
    KBDLLHOOKSTRUCT, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE,
    PeekMessageW, QS_ALLINPUT, SPI_GETFILTERKEYS, SPI_GETSTICKYKEYS, SetWindowDisplayAffinity,
    SetWindowsHookExW, SystemParametersInfoW, UnhookWindowsHookEx, WDA_EXCLUDEFROMCAPTURE,
    WDA_NONE, WH_KEYBOARD_LL, WM_KEYDOWN, WM_SYSKEYDOWN,
};

use crate::liberacao::Zerando;

const VK_BACK: u32 = 0x08;
const VK_SHIFT: i32 = 0x10;
const VK_CONTROL: i32 = 0x11;
const VK_ALT: i32 = 0x12;
const VK_CAPITAL: i32 = 0x14;
const VK_LWIN: i32 = 0x5B;
const VK_RWIN: i32 = 0x5C;
const VK_ALT_DIREITO: i32 = 0xA5;

unsafe extern "C" {
    /// Da `libgtk-4`, já ligada ao programa; o `gtk4-rs` não a expõe.
    fn gdk_win32_surface_get_handle(superficie: *mut c_void) -> HWND;
}

fn janela_de(widget: &impl IsA<gtk::Widget>) -> Option<HWND> {
    use gtk::glib::translate::ToGlibPtr;
    let superficie = widget.native()?.surface()?;
    let ptr: *mut gtk::gdk::ffi::GdkSurface = superficie.to_glib_none().0;
    // SAFETY: superfície viva do backend do Windows, o único que o GTK tem aqui.
    let h = unsafe { gdk_win32_surface_get_handle(ptr.cast()) };
    (!h.is_null()).then_some(h)
}

// ---------------------------------------------------------------------------------------------
// Tela

thread_local! {
    /// Quantas [`Cobertura`] existem: um diálogo novo pode abrir antes de a do anterior sair.
    static COBERTAS: Cell<usize> = const { Cell::new(0) };
}

/// Enquanto existe, a janela não sai em captura de tela, gravação nem compartilhamento.
struct Cobertura(HWND);

impl Cobertura {
    fn nova(janela: HWND) -> Option<Cobertura> {
        // SAFETY: janela de nível superior deste processo.
        if unsafe { SetWindowDisplayAffinity(janela, WDA_EXCLUDEFROMCAPTURE) } == 0 {
            return None;
        }
        COBERTAS.set(COBERTAS.get() + 1);
        Some(Cobertura(janela))
    }
}

impl Drop for Cobertura {
    fn drop(&mut self) {
        COBERTAS.set(COBERTAS.get() - 1);
        if COBERTAS.get() == 0 {
            // SAFETY: se a janela já fechou, a chamada só falha.
            unsafe { SetWindowDisplayAffinity(self.0, WDA_NONE) };
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Teclado

/// Letras a caminho do campo. Tamanho fixo: um `Vec` deixaria cópias ao crescer.
struct Fila {
    letras: [char; 256],
    n: usize,
}

impl Fila {
    const fn nova() -> Fila {
        Fila {
            letras: ['\0'; 256],
            n: 0,
        }
    }

    fn por(&mut self, letra: char) {
        if let Some(vaga) = self.letras.get_mut(self.n) {
            *vaga = letra;
            self.n += 1;
        }
    }

    fn tirar(&mut self, mut f: impl FnMut(char)) {
        for letra in &mut self.letras[..self.n] {
            f(*letra);
            zeroize::Zeroize::zeroize(letra);
        }
        self.n = 0;
    }
}

struct Comum {
    janela: usize,
    /// Thread da interface, de onde vem o idioma do teclado em uso.
    thread: u32,
    /// O campo da senha está com o foco.
    ativo: AtomicBool,
    parar: AtomicBool,
    maiusculas: AtomicBool,
    fila: Mutex<Fila>,
}

/// O que fazer com uma tecla apertada no campo.
#[derive(Debug, PartialEq, Eq)]
enum Destino {
    /// Escreve: fica com o leitor e vira caractere.
    Campo,
    /// Atalho, navegação, Enter, Backspace...: segue o caminho normal.
    Sistema,
}

#[derive(Default, Clone, Copy)]
struct Modificadores {
    ctrl: bool,
    alt: bool,
    alt_direito: bool,
    win: bool,
}

fn destino(vk: u32, m: Modificadores) -> Destino {
    // Espaço, dígitos, letras, teclado numérico e as teclas de sinais e acentos de cada idioma.
    let escreve = matches!(
        vk,
        0x20 | 0x30..=0x39 | 0x41..=0x5A | 0x60..=0x6F | 0xBA..=0xC2 | 0xDB..=0xDF | 0xE2
    );
    // O Windows manda AltGr como Ctrl + Alt direito.
    let altgr = m.ctrl && m.alt_direito;
    if escreve && !m.win && (altgr || !(m.ctrl || m.alt)) {
        Destino::Campo
    } else {
        Destino::Sistema
    }
}

/// Estado do gancho, só na thread dele (o Windows chama a função na thread que a instalou).
struct Gancho {
    comum: Arc<Comum>,
    /// Teclas cujo aperto ficou aqui: o soltar delas também fica.
    engolidas: [bool; 256],
    /// Um acento espera a próxima letra.
    acento: bool,
    maiuscula_apertada: bool,
    /// Passou tecla desde a última reinstalação.
    usado: bool,
}

thread_local! {
    static GANCHO: RefCell<Option<Gancho>> = const { RefCell::new(None) };
}

fn apertada(vk: i32) -> bool {
    // SAFETY: consulta sem argumentos de memória.
    unsafe { GetAsyncKeyState(vk) < 0 }
}

impl Gancho {
    /// `true` = a tecla fica aqui.
    fn tecla(&mut self, t: &KBDLLHOOKSTRUCT, desce: bool) -> bool {
        let Some(i) = usize::try_from(t.vkCode).ok().filter(|i| *i < 256) else {
            return false;
        };
        if !desce {
            if t.vkCode == VK_CAPITAL as u32 {
                self.maiuscula_apertada = false;
            }
            return std::mem::take(&mut self.engolidas[i]);
        }
        if t.vkCode == VK_CAPITAL as u32 && !self.maiuscula_apertada {
            self.maiuscula_apertada = true;
            self.comum.maiusculas.fetch_xor(true, Ordering::Relaxed);
        }
        // SAFETY: consulta sem argumentos.
        let na_frente = unsafe { GetForegroundWindow() } as usize == self.comum.janela;
        if !na_frente || !self.comum.ativo.load(Ordering::Relaxed) {
            return false;
        }
        self.usado = true;
        let m = Modificadores {
            ctrl: apertada(VK_CONTROL),
            alt: apertada(VK_ALT),
            alt_direito: apertada(VK_ALT_DIREITO),
            win: apertada(VK_LWIN) || apertada(VK_RWIN),
        };
        match destino(t.vkCode, m) {
            Destino::Campo => self.escrever(t, m),
            // Backspace depois de um acento solto apaga só o acento, que o campo ainda não viu.
            Destino::Sistema if t.vkCode == VK_BACK && self.acento => self.soltar_acento(),
            Destino::Sistema => return false,
        }
        self.engolidas[i] = true;
        true
    }

    fn escrever(&mut self, t: &KBDLLHOOKSTRUCT, m: Modificadores) {
        let mut teclas = [0u8; 256];
        for (vk, sim) in [
            (VK_SHIFT, apertada(VK_SHIFT)),
            (VK_CONTROL, m.ctrl),
            (VK_ALT, m.alt),
        ] {
            teclas[vk as usize] = if sim { 0x80 } else { 0 };
        }
        teclas[VK_CAPITAL as usize] = self.comum.maiusculas.load(Ordering::Relaxed).into();
        let mut saida = [0u16; 8];
        // SAFETY: 256 estados de tecla e saída com o tamanho informado; o idioma é o da interface.
        // O acento pendente fica guardado pelo Windows nesta thread.
        let n = unsafe {
            ToUnicodeEx(
                t.vkCode,
                t.scanCode,
                teclas.as_ptr(),
                saida.as_mut_ptr(),
                saida.len() as i32,
                0,
                GetKeyboardLayout(self.comum.thread),
            )
        };
        self.acento = n < 0;
        if n > 0 {
            if let Ok(mut fila) = self.comum.fila.lock() {
                char::decode_utf16(saida[..n as usize].iter().copied())
                    .flatten()
                    .filter(|c| !c.is_control())
                    .for_each(|c| fila.por(c));
            }
            glib::MainContext::default().invoke(despejar);
        }
        zeroize::Zeroize::zeroize(&mut saida);
    }

    fn soltar_acento(&mut self) {
        const VK_SPACE: u32 = 0x20;
        let teclas = [0u8; 256];
        let mut saida = [0u16; 8];
        // SAFETY: como em `escrever`; o espaço completa o acento pendente, e o resultado sobra.
        unsafe {
            ToUnicodeEx(
                VK_SPACE,
                0x39,
                teclas.as_ptr(),
                saida.as_mut_ptr(),
                saida.len() as i32,
                0,
                GetKeyboardLayout(self.comum.thread),
            )
        };
        self.acento = false;
    }
}

unsafe extern "system" fn ao_teclar(codigo: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if codigo == HC_ACTION as i32 {
        // SAFETY: com HC_ACTION, `l` aponta para a estrutura da tecla durante esta chamada.
        let t = unsafe { &*(l as *const KBDLLHOOKSTRUCT) };
        let desce = matches!(w as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        let fica = GANCHO.with(|g| {
            g.try_borrow_mut()
                .is_ok_and(|mut g| g.as_mut().is_some_and(|g| g.tecla(t, desce)))
        });
        if fica {
            return 1;
        }
    }
    // SAFETY: repassa ao próximo gancho o que o Windows entregou.
    unsafe { CallNextHookEx(std::ptr::null_mut(), codigo, w, l) }
}

fn instalar_gancho() -> HHOOK {
    // SAFETY: gancho de baixo nível: roda nesta thread, sem DLL.
    unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(ao_teclar), std::ptr::null_mut(), 0) }
}

/// Sem tecla nenhuma, o gancho é reinstalado neste intervalo.
const RENOVAR: Duration = Duration::from_millis(50);

/// Corpo da thread do gancho. Reinstala o nosso logo depois de cada tecla: um gancho de espião
/// posto no meio da digitação volta para trás na fila, e o intervalo entre duas teclas é o momento
/// em que a troca não atropela nenhuma.
fn cuidar_do_teclado(comum: Arc<Comum>, pronto: &mpsc::Sender<bool>) {
    GANCHO.set(Some(Gancho {
        comum: comum.clone(),
        engolidas: [false; 256],
        acento: false,
        maiuscula_apertada: false,
        usado: false,
    }));
    let mut atual = instalar_gancho();
    let _ = pronto.send(!atual.is_null());
    if atual.is_null() {
        return;
    }
    let mut ultima = Instant::now();
    while !comum.parar.load(Ordering::Relaxed) {
        // SAFETY: laço de mensagens comum; é durante a espera que o Windows chama `ao_teclar`.
        unsafe {
            MsgWaitForMultipleObjectsEx(
                0,
                std::ptr::null(),
                RENOVAR.as_millis() as u32,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            );
            let mut m: MSG = std::mem::zeroed();
            while PeekMessageW(&mut m, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&m);
            }
        }
        let usado = GANCHO.with(|g| {
            g.borrow_mut()
                .as_mut()
                .is_some_and(|g| std::mem::take(&mut g.usado))
        });
        if usado || ultima.elapsed() >= RENOVAR {
            let novo = instalar_gancho();
            if !novo.is_null() {
                // SAFETY: gancho nosso, retirado uma vez.
                unsafe { UnhookWindowsHookEx(atual) };
                atual = novo;
            }
            ultima = Instant::now();
        }
    }
    // SAFETY: gancho nosso, retirado uma vez.
    unsafe { UnhookWindowsHookEx(atual) };
}

/// Teclas de Aderência ou de Filtro ligadas: elas dependem de ver cada tecla passar.
fn acessibilidade_do_teclado() -> bool {
    // SAFETY: estruturas do tamanho informado no primeiro campo, só de saída.
    unsafe {
        let mut aderencia: STICKYKEYS = std::mem::zeroed();
        aderencia.cbSize = size_of::<STICKYKEYS>() as u32;
        let a = SystemParametersInfoW(
            SPI_GETSTICKYKEYS,
            aderencia.cbSize,
            (&raw mut aderencia).cast(),
            0,
        ) != 0
            && aderencia.dwFlags & SKF_STICKYKEYSON != 0;
        let mut filtro: FILTERKEYS = std::mem::zeroed();
        filtro.cbSize = size_of::<FILTERKEYS>() as u32;
        let f = SystemParametersInfoW(
            SPI_GETFILTERKEYS,
            filtro.cbSize,
            (&raw mut filtro).cast(),
            0,
        ) != 0
            && filtro.dwFlags & FKF_FILTERKEYSON != 0;
        a || f
    }
}

struct Teclado(Arc<Comum>);

impl Teclado {
    fn novo(janela: HWND) -> Option<Teclado> {
        let comum = Arc::new(Comum {
            janela: janela as usize,
            // SAFETY: sem argumentos.
            thread: unsafe { GetCurrentThreadId() },
            ativo: AtomicBool::new(false),
            parar: AtomicBool::new(false),
            maiusculas: AtomicBool::new(maiusculas_ligadas()),
            fila: Mutex::new(Fila::nova()),
        });
        let teclado = Teclado(comum.clone());
        let (pronto, resposta) = mpsc::channel();
        std::thread::Builder::new()
            .name("teclado".into())
            .spawn(move || cuidar_do_teclado(comum, &pronto))
            .ok()?;
        // Sem resposta, `teclado` cai aqui e manda a thread parar: a digitação segue normal.
        resposta
            .recv_timeout(Duration::from_secs(1))
            .is_ok_and(|ok| ok)
            .then_some(teclado)
    }
}

impl Drop for Teclado {
    fn drop(&mut self) {
        self.0.ativo.store(false, Ordering::Relaxed);
        self.0.parar.store(true, Ordering::Relaxed);
        if let Ok(mut fila) = self.0.fila.lock() {
            fila.tirar(|_| ());
        }
    }
}

/// Caps Lock, pelo estado de teclas da thread da interface.
fn maiusculas_ligadas() -> bool {
    // SAFETY: consulta sem argumentos de memória.
    unsafe { GetKeyState(VK_CAPITAL) & 1 != 0 }
}

thread_local! {
    /// O campo que recebe as letras do gancho.
    static CAMPO: RefCell<Option<(glib::WeakRef<gtk::Text>, Arc<Comum>)>> =
        const { RefCell::new(None) };
}

/// Põe no campo o que já foi teclado, como se digitado: no cursor, no lugar da seleção.
fn despejar() {
    let Some((texto, comum)) = CAMPO.with_borrow(|c| {
        c.as_ref()
            .and_then(|(t, c)| Some((t.upgrade()?, c.clone())))
    }) else {
        return;
    };
    let mut letras = Fila::nova();
    if let Ok(mut fila) = comum.fila.lock() {
        fila.tirar(|l| letras.por(l));
    }
    letras.tirar(|l| {
        texto.emit_by_name::<()>("insert-at-cursor", &[&l.to_string()]);
    });
}

// ---------------------------------------------------------------------------------------------
// O conjunto, para um diálogo

/// Criar **antes** do campo; [`Guarda::ligar`] devolve o conteúdo do diálogo, e
/// [`Guarda::encerrar`] é chamado depois de ler e apagar o campo.
pub struct Guarda {
    zerando: RefCell<Option<Zerando>>,
    teclado: Rc<RefCell<Option<Teclado>>>,
    cobertura: Rc<RefCell<Option<Cobertura>>>,
    aviso: gtk::Label,
}

/// Depois de o olho fechar, o último quadro com a senha ainda está na tela por um instante.
const QUADRO_SEM_SENHA: Duration = Duration::from_millis(250);

fn descobrir_depois(cobertura: Option<Cobertura>) {
    if cobertura.is_some() {
        glib::timeout_add_local_once(QUADRO_SEM_SENHA, move || drop(cobertura));
    }
}

fn falhou(aviso: &gtk::Label, qual: &'static str) {
    crate::instalacao::anotar_falha(qual);
    aviso.set_visible(true);
}

impl Guarda {
    pub fn nova() -> Guarda {
        let aviso = gtk::Label::new(Some(crate::idioma::t(
            "Uma das proteções da senha não pôde ser ligada neste Windows.",
        )));
        aviso.set_wrap(true);
        aviso.add_css_class("caption");
        aviso.add_css_class("warning");
        aviso.set_visible(false);
        let zerando = Zerando::novo();
        if zerando.is_none() {
            falhou(&aviso, "limpeza da memória da janela");
        }
        Guarda {
            zerando: RefCell::new(zerando),
            teclado: Rc::default(),
            cobertura: Rc::default(),
            aviso,
        }
    }

    pub fn ligar(&self, campo: &gtk::PasswordEntry) -> gtk::Widget {
        let conteudo = gtk::Box::new(gtk::Orientation::Vertical, 6);
        conteudo.append(campo);
        conteudo.append(&self.aviso);
        let Some(texto) = campo.delegate().and_downcast::<gtk::Text>() else {
            falhou(&self.aviso, "campo da senha");
            return conteudo.upcast();
        };

        // O aviso do olho chega antes de o texto ser redesenhado: nenhum quadro sai descoberto.
        let (cobertura, aviso) = (self.cobertura.clone(), self.aviso.clone());
        texto.connect_visibility_notify(move |t| {
            if !t.property::<bool>("visibility") {
                descobrir_depois(cobertura.take());
            } else if cobertura.borrow().is_none() {
                match janela_de(t).and_then(Cobertura::nova) {
                    Some(c) => {
                        cobertura.replace(Some(c));
                    }
                    None => falhou(&aviso, "cobertura da tela"),
                }
            }
        });

        let (teclado, aviso, t) = (self.teclado.clone(), self.aviso.clone(), texto.clone());
        campo.connect_map(move |campo| {
            if acessibilidade_do_teclado() || teclado.borrow().is_some() {
                return;
            }
            let Some(novo) = janela_de(campo).and_then(Teclado::novo) else {
                falhou(&aviso, "teclado da senha");
                return;
            };
            CAMPO.set(Some((t.downgrade(), novo.0.clone())));
            novo.0.ativo.store(t.has_focus(), Ordering::Relaxed);
            teclado.replace(Some(novo));
        });
        let teclado = self.teclado.clone();
        texto.connect_has_focus_notify(move |t| {
            if let Some(teclado) = teclado.borrow().as_ref() {
                teclado
                    .0
                    .maiusculas
                    .store(maiusculas_ligadas(), Ordering::Relaxed);
                teclado.0.ativo.store(t.has_focus(), Ordering::Relaxed);
            }
        });
        // Enter, Backspace e setas chegam pelo GTK: antes deles entram as letras já tecladas.
        let antes = gtk::EventControllerKey::new();
        antes.set_propagation_phase(gtk::PropagationPhase::Capture);
        antes.connect_key_pressed(|_, _, _, _| {
            despejar();
            glib::Propagation::Proceed
        });
        campo.add_controller(antes);
        conteudo.upcast()
    }

    /// Antes de ler o campo: o que foi teclado e ainda não chegou a ele.
    pub fn completar(&self) {
        despejar();
    }

    /// O campo já foi lido e apagado. Solta o teclado agora; a tela e a memória, quando o diálogo
    /// tiver sumido.
    pub fn encerrar(&self) {
        if let Some(teclado) = self.teclado.take() {
            CAMPO.with_borrow_mut(|c| {
                if c.as_ref().is_some_and(|(_, d)| Arc::ptr_eq(d, &teclado.0)) {
                    *c = None;
                }
            });
        }
        descobrir_depois(self.cobertura.take());
        let zerando = self.zerando.take();
        glib::timeout_add_local_once(Duration::from_secs(1), move || drop(zerando));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NADA: Modificadores = Modificadores {
        ctrl: false,
        alt: false,
        alt_direito: false,
        win: false,
    };

    #[test]
    fn so_o_que_escreve_fica_com_o_leitor() {
        // Espaço, 0, A, numérico, Ç/acentos e a tecla extra dos teclados ABNT2 e europeus.
        for vk in [0x20, 0x30, 0x41, 0x5A, 0x60, 0xBA, 0xC1, 0xDE, 0xE2] {
            assert_eq!(destino(vk, NADA), Destino::Campo, "{vk:#x}");
        }
        // Backspace, Tab, Enter, Shift, Esc, seta, Delete, F1 e texto pronto (VK_PACKET).
        for vk in [0x08, 0x09, 0x0D, 0x10, 0x1B, 0x25, 0x2E, 0x70, 0xE7] {
            assert_eq!(destino(vk, NADA), Destino::Sistema, "{vk:#x}");
        }
    }

    #[test]
    fn atalhos_passam_e_altgr_escreve() {
        let ctrl = Modificadores { ctrl: true, ..NADA };
        let alt = Modificadores { alt: true, ..NADA };
        let win = Modificadores { win: true, ..NADA };
        for m in [ctrl, alt, win] {
            assert_eq!(destino(0x56, m), Destino::Sistema);
        }
        let altgr = Modificadores {
            ctrl: true,
            alt: true,
            alt_direito: true,
            ..NADA
        };
        assert_eq!(destino(0x51, altgr), Destino::Campo);
    }

    #[test]
    fn fila_entrega_em_ordem_e_se_apaga() {
        let mut f = Fila::nova();
        "ação!".chars().for_each(|c| f.por(c));
        let mut s = String::new();
        f.tirar(|c| s.push(c));
        assert_eq!(s, "ação!");
        assert_eq!(f.n, 0);
        assert!(f.letras.iter().all(|c| *c == '\0'));
        (0..300).for_each(|_| f.por('x'));
        assert_eq!(f.n, 256, "cheia, não estoura");
    }
}
