//! Mensagens entre a GUI e o `cps-voz`, uma por pacote SEQPACKET.
//!
//! Pedido (GUI → voz): `[0x56, versão, tipo=1, idioma, tamanho u16 LE, texto UTF-8]`.
//! Resposta (voz → GUI): `[0x56, versão, tipo, código, amostras u32 LE]`, com o memfd do áudio
//! anexado quando `tipo = Audio` e `amostras > 0`.
//!
//! Os dois lados validam tudo: o `cps-voz` não confia na GUI (ela pode estar com bug) e a GUI
//! não confia no `cps-voz` (ele lê texto vindo do PDF e pode ter sido tomado).

use std::ffi::CStr;
use std::fmt;

const MAGICA: u8 = 0x56;
const VERSAO: u8 = 1;
const TIPO_FALAR: u8 = 1;
const TIPO_AUDIO: u8 = 1;
const TIPO_ERRO: u8 = 2;
const CABECALHO_PEDIDO: usize = 6;

/// Maior texto por pedido, em bytes UTF-8. 1 KiB dá uns 60 s de fala (fase 0).
pub const MAX_TEXTO: usize = 1024;
/// Maior pedido possível.
pub const MAX_PEDIDO: usize = CABECALHO_PEDIDO + MAX_TEXTO;
/// Tamanho fixo da resposta.
pub const TAM_RESPOSTA: usize = 8;
/// Taxa de amostragem do espeak-ng (conferida pelo `cps-voz` ao iniciar).
pub const TAXA: u32 = 22_050;
/// Teto de amostras por trecho: 4 Mi amostras = 8 MiB ≈ 190 s, o triplo do que 1 KiB rende.
pub const MAX_AMOSTRAS: u32 = 4 * 1024 * 1024;

/// Idiomas da interface que a voz própria conhece.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Idioma {
    Pt = 1,
    En = 2,
    Es = 3,
    Ru = 4,
    Zh = 5,
    Ar = 6,
    Hi = 7,
    Ko = 8,
    Ja = 9,
}

impl Idioma {
    pub const TODOS: [Idioma; 9] = [
        Idioma::Pt,
        Idioma::En,
        Idioma::Es,
        Idioma::Ru,
        Idioma::Zh,
        Idioma::Ar,
        Idioma::Hi,
        Idioma::Ko,
        Idioma::Ja,
    ];

    pub fn de_u8(v: u8) -> Option<Idioma> {
        Idioma::TODOS.into_iter().find(|i| *i as u8 == v)
    }

    /// Inverso de [`Idioma::codigo`].
    pub fn de_codigo(codigo: &str) -> Option<Idioma> {
        Idioma::TODOS.into_iter().find(|i| i.codigo() == codigo)
    }

    /// Código curto, o mesmo dos pacotes de idioma (`cps-voz-<código>-<versão>.cpsvoz`).
    pub fn codigo(self) -> &'static str {
        match self {
            Idioma::Pt => "pt",
            Idioma::En => "en",
            Idioma::Es => "es",
            Idioma::Ru => "ru",
            Idioma::Zh => "zh",
            Idioma::Ar => "ar",
            Idioma::Hi => "hi",
            Idioma::Ko => "ko",
            Idioma::Ja => "ja",
        }
    }

    /// Nome da voz no espeak-ng (`lang/…`). Português do Brasil e inglês americano.
    pub fn voz(self) -> &'static CStr {
        match self {
            Idioma::Pt => c"pt-BR",
            Idioma::En => c"en-US",
            Idioma::Es => c"es",
            Idioma::Ru => c"ru",
            Idioma::Zh => c"cmn",
            Idioma::Ar => c"ar",
            Idioma::Hi => c"hi",
            Idioma::Ko => c"ko",
            Idioma::Ja => c"ja",
        }
    }

    /// Dicionário que a voz carrega. O motor não avisa quando ele falta (fase 0), então o
    /// `cps-voz` confere antes.
    pub fn dicionario(self) -> &'static str {
        match self {
            Idioma::Pt => "pt_dict",
            Idioma::En => "en_dict",
            Idioma::Es => "es_dict",
            Idioma::Ru => "ru_dict",
            Idioma::Zh => "cmn_dict",
            Idioma::Ar => "ar_dict",
            Idioma::Hi => "hi_dict",
            Idioma::Ko => "ko_dict",
            Idioma::Ja => "ja_dict",
        }
    }
}

/// Motivo de uma resposta de erro.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum CodigoErro {
    /// Pedido malformado ou texto recusado pelas regras de [`texto_aceitavel`].
    Pedido = 1,
    /// O dicionário do idioma não está na pasta de dados.
    IdiomaAusente = 2,
    /// O motor recusou a síntese.
    Motor = 3,
    /// O áudio passaria de [`MAX_AMOSTRAS`].
    AudioGrande = 4,
    /// Falha ao criar ou enviar o memfd.
    Interno = 5,
}

impl CodigoErro {
    fn de_u8(v: u8) -> Option<CodigoErro> {
        [
            CodigoErro::Pedido,
            CodigoErro::IdiomaAusente,
            CodigoErro::Motor,
            CodigoErro::AudioGrande,
            CodigoErro::Interno,
        ]
        .into_iter()
        .find(|c| *c as u8 == v)
    }
}

impl fmt::Display for CodigoErro {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            CodigoErro::Pedido => "pedido recusado",
            CodigoErro::IdiomaAusente => "idioma não instalado",
            CodigoErro::Motor => "o motor de voz recusou o texto",
            CodigoErro::AudioGrande => "áudio grande demais",
            CodigoErro::Interno => "falha interna da voz",
        };
        f.write_str(s)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resposta {
    Audio { amostras: u32 },
    Erro(CodigoErro),
}

#[derive(Debug, PartialEq, Eq)]
pub struct ErroProtocolo(pub &'static str);

impl fmt::Display for ErroProtocolo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for ErroProtocolo {}

/// Regras do texto, iguais nos dois lados: não vazio, até [`MAX_TEXTO`] bytes e sem caractere
/// de controle além de quebra de linha e tabulação (NUL incluso: o motor recebe string C).
pub fn texto_aceitavel(texto: &str) -> Result<(), ErroProtocolo> {
    if texto.is_empty() {
        return Err(ErroProtocolo("texto vazio"));
    }
    if texto.len() > MAX_TEXTO {
        return Err(ErroProtocolo("texto grande demais"));
    }
    if texto
        .chars()
        .any(|c| c.is_control() && c != '\n' && c != '\t')
    {
        return Err(ErroProtocolo("caractere de controle no texto"));
    }
    Ok(())
}

pub fn codificar_pedido(idioma: Idioma, texto: &str) -> Result<Vec<u8>, ErroProtocolo> {
    texto_aceitavel(texto)?;
    let mut v = Vec::with_capacity(CABECALHO_PEDIDO + texto.len());
    v.extend_from_slice(&[MAGICA, VERSAO, TIPO_FALAR, idioma as u8]);
    v.extend_from_slice(&(texto.len() as u16).to_le_bytes());
    v.extend_from_slice(texto.as_bytes());
    Ok(v)
}

pub fn decodificar_pedido(buf: &[u8]) -> Result<(Idioma, &str), ErroProtocolo> {
    if buf.len() < CABECALHO_PEDIDO {
        return Err(ErroProtocolo("pedido curto"));
    }
    if buf[0] != MAGICA || buf[1] != VERSAO {
        return Err(ErroProtocolo("assinatura ou versão do pedido"));
    }
    if buf[2] != TIPO_FALAR {
        return Err(ErroProtocolo("tipo de pedido"));
    }
    let idioma = Idioma::de_u8(buf[3]).ok_or(ErroProtocolo("idioma desconhecido"))?;
    let tamanho = u16::from_le_bytes([buf[4], buf[5]]) as usize;
    if buf.len() != CABECALHO_PEDIDO + tamanho {
        return Err(ErroProtocolo("tamanho do texto não confere"));
    }
    let texto = std::str::from_utf8(&buf[CABECALHO_PEDIDO..])
        .map_err(|_| ErroProtocolo("texto não é UTF-8"))?;
    texto_aceitavel(texto)?;
    Ok((idioma, texto))
}

pub fn codificar_resposta(r: Resposta) -> [u8; TAM_RESPOSTA] {
    let (tipo, codigo, amostras) = match r {
        Resposta::Audio { amostras } => (TIPO_AUDIO, 0, amostras),
        Resposta::Erro(c) => (TIPO_ERRO, c as u8, 0),
    };
    let a = amostras.to_le_bytes();
    [MAGICA, VERSAO, tipo, codigo, a[0], a[1], a[2], a[3]]
}

pub fn decodificar_resposta(buf: &[u8]) -> Result<Resposta, ErroProtocolo> {
    if buf.len() != TAM_RESPOSTA {
        return Err(ErroProtocolo("resposta com tamanho errado"));
    }
    if buf[0] != MAGICA || buf[1] != VERSAO {
        return Err(ErroProtocolo("assinatura ou versão da resposta"));
    }
    let amostras = u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]);
    match buf[2] {
        TIPO_AUDIO if buf[3] == 0 => {
            if amostras > MAX_AMOSTRAS {
                return Err(ErroProtocolo("áudio acima do teto"));
            }
            Ok(Resposta::Audio { amostras })
        }
        TIPO_ERRO if amostras == 0 => CodigoErro::de_u8(buf[3])
            .map(Resposta::Erro)
            .ok_or(ErroProtocolo("código de erro desconhecido")),
        _ => Err(ErroProtocolo("tipo de resposta")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pedido_ida_e_volta_em_todos_os_idiomas() {
        for idioma in Idioma::TODOS {
            let b = codificar_pedido(idioma, "Olá, mundo.\nLinha 2\t.").unwrap();
            assert_eq!(
                decodificar_pedido(&b).unwrap(),
                (idioma, "Olá, mundo.\nLinha 2\t.")
            );
        }
    }

    #[test]
    fn texto_fora_das_regras_e_recusado_nos_dois_lados() {
        for ruim in ["", "a\0b", "a\u{1b}[31m", "\u{7f}", "a\u{85}b"] {
            assert!(codificar_pedido(Idioma::Pt, ruim).is_err(), "{ruim:?}");
            let mut b = vec![MAGICA, VERSAO, TIPO_FALAR, 1];
            b.extend_from_slice(&(ruim.len() as u16).to_le_bytes());
            b.extend_from_slice(ruim.as_bytes());
            assert!(decodificar_pedido(&b).is_err(), "{ruim:?}");
        }
        let grande = "a".repeat(MAX_TEXTO + 1);
        assert!(codificar_pedido(Idioma::Pt, &grande).is_err());
        assert!(codificar_pedido(Idioma::Pt, &"a".repeat(MAX_TEXTO)).is_ok());
    }

    #[test]
    fn pedido_malformado_e_recusado() {
        let bom = codificar_pedido(Idioma::Ru, "Привет").unwrap();
        let mut b = bom.clone();
        b[0] = 0;
        assert!(decodificar_pedido(&b).is_err());
        let mut b = bom.clone();
        b[3] = 0;
        assert!(decodificar_pedido(&b).is_err());
        let mut b = bom.clone();
        b[3] = 10;
        assert!(decodificar_pedido(&b).is_err());
        let mut b = bom.clone();
        b.push(b'x');
        assert!(decodificar_pedido(&b).is_err());
        let mut b = bom.clone();
        let n = b.len();
        b[n - 1] = 0xff; // UTF-8 quebrado
        assert!(decodificar_pedido(&b).is_err());
        assert!(decodificar_pedido(&bom[..5]).is_err());
    }

    #[test]
    fn resposta_ida_e_volta_e_teto() {
        for r in [
            Resposta::Audio { amostras: 0 },
            Resposta::Audio {
                amostras: MAX_AMOSTRAS,
            },
            Resposta::Erro(CodigoErro::IdiomaAusente),
            Resposta::Erro(CodigoErro::Interno),
        ] {
            assert_eq!(decodificar_resposta(&codificar_resposta(r)).unwrap(), r);
        }
        let mut b = codificar_resposta(Resposta::Audio { amostras: 0 });
        b[4..8].copy_from_slice(&(MAX_AMOSTRAS + 1).to_le_bytes());
        assert!(decodificar_resposta(&b).is_err());
        let mut b = codificar_resposta(Resposta::Erro(CodigoErro::Motor));
        b[3] = 99;
        assert!(decodificar_resposta(&b).is_err());
        let mut b = codificar_resposta(Resposta::Erro(CodigoErro::Motor));
        b[4] = 1; // erro com amostras
        assert!(decodificar_resposta(&b).is_err());
    }

    #[test]
    fn bytes_aleatorios_nunca_derrubam_os_decodificadores() {
        let mut x: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut prox = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        for _ in 0..20_000 {
            let n = (prox() % 40) as usize;
            let mut b: Vec<u8> = (0..n).map(|_| prox() as u8).collect();
            if n > 2 && prox() % 2 == 0 {
                b[0] = MAGICA;
                b[1] = VERSAO;
            }
            let _ = decodificar_pedido(&b);
            let _ = decodificar_resposta(&b);
        }
    }

    #[test]
    fn nomes_de_voz_e_dicionario_batem_com_o_espeak() {
        for i in Idioma::TODOS {
            assert!(i.dicionario().ends_with("_dict"));
            assert!(!i.voz().to_bytes().is_empty());
            assert_eq!(Idioma::de_u8(i as u8), Some(i));
        }
    }
}
