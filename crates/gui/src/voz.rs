//! Leitura em voz alta do texto selecionado, com as vozes do próprio Windows (SAPI 5).
//!
//! O texto vem do renderizador confinado, já conferido pela janela (UTF-8 válido, limite de
//! tamanho), e passa por [`texto_para_voz`] antes de ir para a voz: sem caracteres de controle
//! nem de formatação, acentos combinantes limitados e tamanho limitado. A voz recebe o texto
//! sempre com `SPF_IS_NOT_XML`: marcações SAPI/SSML (como `<audio src=…>`, que lê arquivo ou
//! endereço) não são interpretadas, e o texto é lido como está escrito. As vozes são locais:
//! nada vai para a rede (R-56).
//!
//! A voz fica numa thread própria, com COM inicializado nela; a interface só envia pedidos
//! (falar, parar) e recebe o aviso de que a leitura terminou.

/// Caracteres lidos de uma vez: o bastante para várias páginas.
pub const MAX_CARACTERES_VOZ: usize = 20_000;
/// Acentos combinantes seguidos aceitos sobre uma mesma letra.
const MAX_COMBINANTES: usize = 3;

/// Prepara o texto do documento para a voz. Devolve o texto e se ele foi cortado.
pub fn texto_para_voz(texto: &str) -> (String, bool) {
    let combinante = |c: char| matches!(c as u32, 0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F);
    // Marcas de direção (bidi), largura zero (menos ZWNJ/ZWJ, que o hindi usa), BOM,
    // âncoras de anotação e área de uso privado: nada disso se lê.
    let descartar = |c: char| matches!(c as u32, 0x200B | 0x200E..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0xFEFF | 0xFFF9..=0xFFFB | 0xE000..=0xF8FF);
    let mut saida = String::new();
    let (mut n, mut seguidos, mut espaco) = (0usize, 0usize, true);
    let mut cortado = false;
    for c in texto.chars() {
        if n >= MAX_CARACTERES_VOZ {
            cortado = true;
            break;
        }
        // Quebras de linha e tabulações viram um espaço só; outros controles saem.
        if c.is_whitespace() {
            if !espaco {
                saida.push(' ');
                n += 1;
                espaco = true;
            }
            seguidos = 0;
            continue;
        }
        if c.is_control() || descartar(c) {
            continue;
        }
        if combinante(c) {
            seguidos += 1;
            if seguidos > MAX_COMBINANTES {
                continue;
            }
        } else {
            seguidos = 0;
        }
        saida.push(c);
        n += 1;
        espaco = false;
    }
    (saida.trim_end().to_string(), cortado)
}

/// Pedido para a thread da voz.
// Fora do Windows o texto não é lido: a thread só responde que não há voz.
#[cfg_attr(not(windows), allow(dead_code))]
enum Pedido {
    Falar(Vec<u16>),
    Parar,
}

/// Leitor em voz alta: a voz é criada na primeira leitura.
pub struct Voz {
    pedidos: std::sync::mpsc::Sender<Pedido>,
    /// Recebe `true` quando a leitura termina sozinha e `false` se a voz não pôde ser criada.
    pub terminou: async_channel::Receiver<bool>,
}

impl Voz {
    pub fn nova() -> Self {
        let (pedidos, fila) = std::sync::mpsc::channel();
        let (avisar, terminou) = async_channel::unbounded();
        std::thread::Builder::new()
            .name("voz".into())
            .spawn(move || sapi::servir(fila, avisar))
            .expect("thread da voz");
        Voz { pedidos, terminou }
    }

    /// Lê o texto (já passado por [`texto_para_voz`]), interrompendo a leitura anterior.
    pub fn falar(&self, texto: &str) {
        let largo: Vec<u16> = texto.encode_utf16().chain(std::iter::once(0)).collect();
        let _ = self.pedidos.send(Pedido::Falar(largo));
    }

    pub fn parar(&self) {
        let _ = self.pedidos.send(Pedido::Parar);
    }
}

#[cfg(windows)]
mod sapi {
    use super::Pedido;
    use std::ffi::c_void;
    use std::sync::mpsc::{Receiver, RecvTimeoutError};
    use std::time::Duration;
    use windows_sys::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    };
    use windows_sys::core::{GUID, HRESULT};

    /// CLSID_SpVoice (`SAPI.SpVoice`).
    const CLSID_SPVOICE: GUID = GUID::from_u128(0x96749377_3391_11d2_9ee3_00c04f797396);
    /// IID_ISpVoice.
    const IID_ISPVOICE: GUID = GUID::from_u128(0x6c44df74_72b9_4992_a1ec_ef996e0422d4);

    const SPF_ASYNC: u32 = 1;
    const SPF_PURGEBEFORESPEAK: u32 = 2;
    /// Texto puro: nenhuma marcação é interpretada.
    const SPF_IS_NOT_XML: u32 = 0x10;
    const S_OK: HRESULT = 0;

    /// Tabela de métodos do ISpVoice (sapi.h), na ordem: IUnknown (0–2), ISpNotifySource
    /// (3–9), ISpEventSource (10–12), ISpVoice (13…). Só os usados têm tipo.
    #[repr(C)]
    struct TabelaVoz {
        _query_interface: usize,
        _add_ref: usize,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        _antes_de_speak: [usize; 17],
        speak: unsafe extern "system" fn(*mut c_void, *const u16, u32, *mut u32) -> HRESULT,
        _speak_stream: usize,
        _get_status: usize,
        _skip: usize,
        _set_priority: usize,
        _get_priority: usize,
        _set_alert_boundary: usize,
        _get_alert_boundary: usize,
        _set_rate: usize,
        get_rate: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
        _set_volume: usize,
        get_volume: unsafe extern "system" fn(*mut c_void, *mut u16) -> HRESULT,
        wait_until_done: unsafe extern "system" fn(*mut c_void, u32) -> HRESULT,
    }

    /// Um ISpVoice criado nesta thread (COM multithread). Solto no Drop.
    pub(super) struct Sapi {
        objeto: *mut c_void,
    }

    impl Sapi {
        /// Exige COM já inicializado na thread.
        pub(super) fn criar() -> Option<Self> {
            let mut objeto: *mut c_void = std::ptr::null_mut();
            // SAFETY: GUIDs válidos e ponteiro de saída válido; o objeto só é usado se S_OK.
            let r = unsafe {
                CoCreateInstance(
                    &CLSID_SPVOICE,
                    std::ptr::null_mut(),
                    CLSCTX_INPROC_SERVER,
                    &IID_ISPVOICE,
                    &mut objeto,
                )
            };
            (r == S_OK && !objeto.is_null()).then_some(Sapi { objeto })
        }

        fn tabela(&self) -> &TabelaVoz {
            // SAFETY: um objeto COM começa pelo ponteiro para a sua tabela de métodos.
            unsafe { &**(self.objeto as *const *const TabelaVoz) }
        }

        /// `texto` termina em 0. Sempre texto puro e assíncrono, interrompendo o anterior.
        pub(super) fn falar(&self, texto: &[u16]) -> bool {
            if texto.last() != Some(&0) {
                return false;
            }
            let opcoes = SPF_ASYNC | SPF_PURGEBEFORESPEAK | SPF_IS_NOT_XML;
            // SAFETY: objeto vivo, texto terminado em 0 que vive até a chamada voltar (com
            // SPF_ASYNC o SAPI copia o texto antes de voltar).
            let r = unsafe {
                (self.tabela().speak)(self.objeto, texto.as_ptr(), opcoes, std::ptr::null_mut())
            };
            r >= 0
        }

        pub(super) fn parar(&self) {
            // SAFETY: texto nulo com PURGEBEFORESPEAK = descartar o que está na fila.
            unsafe {
                (self.tabela().speak)(
                    self.objeto,
                    std::ptr::null(),
                    SPF_ASYNC | SPF_PURGEBEFORESPEAK,
                    std::ptr::null_mut(),
                );
            }
        }

        /// A leitura acabou (sem esperar).
        pub(super) fn acabou(&self) -> bool {
            // SAFETY: objeto vivo.
            unsafe { (self.tabela().wait_until_done)(self.objeto, 0) == S_OK }
        }

        #[cfg(test)]
        pub(super) fn volume_e_velocidade(&self) -> Option<(u16, i32)> {
            let (mut volume, mut velocidade) = (0u16, 0i32);
            // SAFETY: objeto vivo e ponteiros de saída válidos.
            let ok = unsafe {
                (self.tabela().get_volume)(self.objeto, &mut volume) == S_OK
                    && (self.tabela().get_rate)(self.objeto, &mut velocidade) == S_OK
            };
            ok.then_some((volume, velocidade))
        }
    }

    impl Drop for Sapi {
        fn drop(&mut self) {
            // SAFETY: referência obtida em CoCreateInstance, solta uma vez.
            unsafe {
                (self.tabela().release)(self.objeto);
            }
        }
    }

    /// COM inicializado na thread enquanto o valor vive.
    pub(super) struct Com;

    impl Com {
        pub(super) fn iniciar() -> Option<Self> {
            // SAFETY: chamada de inicialização da thread atual; desfeita no Drop.
            let r = unsafe { CoInitializeEx(std::ptr::null(), COINIT_MULTITHREADED as u32) };
            (r >= 0).then_some(Com)
        }
    }

    impl Drop for Com {
        fn drop(&mut self) {
            // SAFETY: par do CoInitializeEx bem-sucedido desta thread.
            unsafe { CoUninitialize() };
        }
    }

    pub(super) fn servir(fila: Receiver<Pedido>, avisar: async_channel::Sender<bool>) {
        let Some(_com) = Com::iniciar() else {
            let _ = avisar.send_blocking(false);
            return;
        };
        let mut voz: Option<Sapi> = None;
        let mut lendo = false;
        loop {
            match fila.recv_timeout(Duration::from_millis(200)) {
                Ok(Pedido::Falar(texto)) => {
                    if voz.is_none() {
                        voz = Sapi::criar();
                    }
                    match &voz {
                        Some(v) if v.falar(&texto) => lendo = true,
                        _ => {
                            lendo = false;
                            let _ = avisar.send_blocking(false);
                        }
                    }
                }
                Ok(Pedido::Parar) => {
                    if let Some(v) = &voz {
                        v.parar();
                    }
                    lendo = false;
                }
                Err(RecvTimeoutError::Timeout) => {
                    if lendo && voz.as_ref().is_some_and(Sapi::acabou) {
                        lendo = false;
                        let _ = avisar.send_blocking(true);
                    }
                }
                // A janela fechou: a voz é solta antes do COM.
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        if let Some(v) = &voz {
            v.parar();
        }
        drop(voz);
    }
}

#[cfg(not(windows))]
mod sapi {
    use super::Pedido;
    use std::sync::mpsc::Receiver;

    /// Fora do Windows não há SAPI: cada pedido de leitura avisa que a voz não existe.
    pub(super) fn servir(fila: Receiver<Pedido>, avisar: async_channel::Sender<bool>) {
        while let Ok(pedido) = fila.recv() {
            if let Pedido::Falar(_) = pedido {
                let _ = avisar.send_blocking(false);
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn texto_sai_limpo_para_a_voz() {
        assert_eq!(
            texto_para_voz("Olá,\n\n  mundo\t!").0,
            "Olá, mundo !",
            "espaços e quebras viram um espaço"
        );
        assert_eq!(
            texto_para_voz("a\u{202E}b\u{200B}c\u{0007}d\u{E000}").0,
            "abcd"
        );
        // Marcação não é removida (vai como texto puro com SPF_IS_NOT_XML): é lida como está.
        assert_eq!(texto_para_voz("<audio src=\"x\"/>").0, "<audio src=\"x\"/>");
        let (z, _) = texto_para_voz(&format!("e{}", "\u{0301}".repeat(40)));
        assert_eq!(z.chars().count(), 4);
        assert_eq!(texto_para_voz("नमस्ते 你好 ação").0, "नमस्ते 你好 ação");
        let (longo, cortado) = texto_para_voz(&"a".repeat(MAX_CARACTERES_VOZ + 10));
        assert!(cortado);
        assert_eq!(longo.chars().count(), MAX_CARACTERES_VOZ);
        assert!(!texto_para_voz("curto").1);
    }

    /// Confere a tabela de métodos montada à mão contra o SAPI real, sem tocar som.
    #[cfg(windows)]
    #[test]
    fn tabela_do_sapi_confere() {
        let _com = sapi::Com::iniciar().expect("COM");
        let voz = sapi::Sapi::criar().expect("SAPI faz parte do Windows");
        let (volume, velocidade) = voz.volume_e_velocidade().expect("GetVolume/GetRate");
        assert!(volume <= 100, "volume {volume}");
        assert!((-10..=10).contains(&velocidade), "velocidade {velocidade}");
        assert!(voz.acabou(), "nada na fila");
    }
}
