//! FFI mínima do espeak-ng 1.52 (só no `cps-voz`, feature `motor`).
//!
//! O motor é compilado por `scripts/voz/construir-espeak.sh` sem fila assíncrona e sem saída de
//! áudio: não cria thread nem abre socket (medido na fase 0). Síntese síncrona, com o áudio
//! entregue a [`receber`] e acumulado até [`MAX_AMOSTRAS`]. SSML e fonemas (`[[…]]`) ficam
//! desligados: o texto vem do PDF e é lido literalmente.

use std::ffi::{CString, c_char, c_int, c_short, c_uint, c_void};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::protocolo::{CodigoErro, Idioma, MAX_AMOSTRAS, TAXA};

const ENS_OK: c_int = 0;
const EE_OK: c_int = 0;
const ENOUTPUT_MODE_SYNCHRONOUS: c_int = 0x0001;
const POS_CHARACTER: c_int = 1;
const ESPEAK_CHARS_UTF8: c_uint = 1;
const ESPEAK_ENDPAUSE: c_uint = 0x1000;

type Callback = extern "C" fn(*mut c_short, c_int, *mut c_void) -> c_int;

// Assinaturas de `espeak-ng/espeak_ng.h` e `speak_lib.h` (1.52.0). Enums do C são `int`;
// `espeak_ng_Initialize` recebe `espeak_ng_ERROR_CONTEXT *` (aceita NULL).
unsafe extern "C" {
    fn espeak_ng_InitializePath(path: *const c_char);
    fn espeak_ng_Initialize(contexto: *mut c_void) -> c_int;
    fn espeak_ng_InitializeOutput(modo: c_int, buffer: c_int, dispositivo: *const c_char) -> c_int;
    fn espeak_ng_GetSampleRate() -> c_int;
    fn espeak_SetSynthCallback(cb: Callback);
    fn espeak_ng_SetVoiceByName(nome: *const c_char) -> c_int;
    #[allow(clippy::too_many_arguments)]
    fn espeak_Synth(
        texto: *const c_void,
        tamanho: usize,
        posicao: c_uint,
        tipo_posicao: c_int,
        fim: c_uint,
        flags: c_uint,
        id: *mut c_uint,
        dados: *mut c_void,
    ) -> c_int;
    fn espeak_ng_Synchronize() -> c_int;
}

/// Áudio do trecho em andamento. O motor é síncrono e o processo tem uma thread só; o `Mutex`
/// só existe porque o callback é uma função C sem contexto.
static ACUMULADOR: Mutex<Acumulador> = Mutex::new(Acumulador::novo(MAX_AMOSTRAS as usize));

struct Acumulador {
    amostras: Vec<i16>,
    teto: usize,
    estourou: bool,
}

impl Acumulador {
    const fn novo(teto: usize) -> Self {
        Acumulador {
            amostras: Vec::new(),
            teto,
            estourou: false,
        }
    }

    fn limpar(&mut self) {
        self.amostras.clear();
        self.estourou = false;
    }

    /// Guarda o bloco; devolve `false` (pare a síntese) se passaria do teto.
    fn guardar(&mut self, bloco: &[i16]) -> bool {
        if self.estourou || self.amostras.len() + bloco.len() > self.teto {
            self.estourou = true;
            return false;
        }
        self.amostras.extend_from_slice(bloco);
        true
    }
}

extern "C" fn receber(wav: *mut c_short, n: c_int, _evento: *mut c_void) -> c_int {
    if wav.is_null() || n <= 0 {
        return 0;
    }
    // SAFETY: o espeak-ng garante `n` amostras válidas em `wav` durante esta chamada.
    let bloco = unsafe { std::slice::from_raw_parts(wav, n as usize) };
    let mut acc = ACUMULADOR.lock().unwrap_or_else(|e| e.into_inner());
    if acc.guardar(bloco) { 0 } else { 1 }
}

pub struct Motor {
    dados: PathBuf,
    atual: Option<Idioma>,
}

impl Motor {
    /// Inicia o motor com `dados` (a pasta `espeak-ng-data`). Chamar depois do confinamento.
    pub fn iniciar(dados: &Path) -> Result<Motor, String> {
        for f in ["phontab", "phonindex", "phondata", "intonations"] {
            std::fs::File::open(dados.join(f))
                .map_err(|e| format!("{}: {e}", dados.join(f).display()))?;
        }
        let c = CString::new(dados.as_os_str().as_encoded_bytes())
            .map_err(|_| "caminho da voz com NUL".to_string())?;
        // SAFETY: string C válida; o motor copia o caminho para um buffer próprio.
        unsafe { espeak_ng_InitializePath(c.as_ptr()) };
        // SAFETY: contexto NULL é aceito (só não devolve detalhes do erro).
        let st = unsafe { espeak_ng_Initialize(std::ptr::null_mut()) };
        if st != ENS_OK {
            return Err(format!("espeak_ng_Initialize: {st:#x}"));
        }
        // SAFETY: modo síncrono, sem dispositivo; o motor foi compilado sem saída de áudio.
        let st =
            unsafe { espeak_ng_InitializeOutput(ENOUTPUT_MODE_SYNCHRONOUS, 0, std::ptr::null()) };
        if st != ENS_OK {
            return Err(format!("espeak_ng_InitializeOutput: {st:#x}"));
        }
        // SAFETY: sem argumentos.
        let taxa = unsafe { espeak_ng_GetSampleRate() };
        if taxa != TAXA as c_int {
            return Err(format!("taxa {taxa}, esperado {TAXA}"));
        }
        // SAFETY: `receber` é `extern "C"` com a assinatura de `t_espeak_callback`.
        unsafe { espeak_SetSynthCallback(receber) };
        Ok(Motor {
            dados: dados.to_path_buf(),
            atual: None,
        })
    }

    /// Sintetiza `texto` (já validado pelo protocolo) em PCM s16 mono 22 050 Hz.
    pub fn falar(&mut self, idioma: Idioma, texto: &str) -> Result<Vec<i16>, CodigoErro> {
        if self.atual != Some(idioma) {
            // O motor fala errado em silêncio se o dicionário faltar: conferir antes.
            std::fs::File::open(self.dados.join(idioma.dicionario()))
                .map_err(|_| CodigoErro::IdiomaAusente)?;
            // SAFETY: nome é string C estática.
            if unsafe { espeak_ng_SetVoiceByName(idioma.voz().as_ptr()) } != ENS_OK {
                self.atual = None;
                return Err(CodigoErro::IdiomaAusente);
            }
            self.atual = Some(idioma);
        }
        let c = CString::new(texto).map_err(|_| CodigoErro::Pedido)?;
        let bytes = c.as_bytes_with_nul();
        ACUMULADOR
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .limpar();
        // SAFETY: texto UTF-8 terminado em NUL, vivo durante a chamada (síncrona); sem SSML
        // nem fonemas; ponteiros de id e dados do usuário nulos são aceitos.
        let st = unsafe {
            espeak_Synth(
                bytes.as_ptr().cast::<c_void>(),
                bytes.len(),
                0,
                POS_CHARACTER,
                0,
                ESPEAK_CHARS_UTF8 | ESPEAK_ENDPAUSE,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        // SAFETY: sem argumentos; no modo síncrono só confirma o fim.
        unsafe { espeak_ng_Synchronize() };
        let mut acc = ACUMULADOR.lock().unwrap_or_else(|e| e.into_inner());
        if acc.estourou {
            acc.limpar();
            return Err(CodigoErro::AudioGrande);
        }
        if st != EE_OK {
            acc.limpar();
            return Err(CodigoErro::Motor);
        }
        Ok(std::mem::take(&mut acc.amostras))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acumulador_para_no_teto_e_nao_guarda_o_excesso() {
        let mut a = Acumulador::novo(5);
        assert!(a.guardar(&[1, 2, 3]));
        assert!(!a.guardar(&[4, 5, 6]));
        assert!(a.estourou);
        assert_eq!(a.amostras, [1, 2, 3]);
        assert!(!a.guardar(&[7]), "depois de estourar, nada mais entra");
        a.limpar();
        assert!(a.guardar(&[1, 2, 3, 4, 5]));
    }
}
