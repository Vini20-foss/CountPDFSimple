//! Formato `.cpsvoz`: um idioma da voz interna, baixado à parte.
//!
//! ```text
//! "CPSVOZ\0" + formato (1)          8 bytes
//! versão do motor                   3 bytes (maior, menor, correção)
//! idioma (código de Idioma)         1 byte
//! quantidade de entradas            1 byte (1..=16)
//! para cada entrada:
//!   tamanho do nome                 1 byte (1..=64)
//!   nome                            [a-z0-9_-] em partes separadas por '/'
//!   tamanho dos dados               u32 LE (≤ 16 MiB)
//!   dados
//! nada depois da última entrada
//! ```
//!
//! **Só se lê um pacote cujo SHA-384 já bateu com o manifesto compilado** (ver
//! [`crate::instalacao`]). Os limites daqui são a segunda barreira, não a primeira: bytes não
//! conferidos nunca chegam a este leitor.

use std::fmt;
use std::ops::Range;
use std::path::Path;

use crate::protocolo::Idioma;

const MAGICA: &[u8; 7] = b"CPSVOZ\0";
const FORMATO: u8 = 1;
const CABECALHO: usize = 13;

/// Entradas por pacote, no máximo.
pub const MAX_ENTRADAS: usize = 16;
/// Maior arquivo dentro do pacote (o dicionário russo tem 8,1 MiB).
pub const MAX_ENTRADA: usize = 16 * 1024 * 1024;
/// Maior pacote aceito, antes de qualquer conta.
pub const MAX_PACOTE: u64 = 32 * 1024 * 1024;
const MAX_NOME: usize = 64;

/// Pacote lido: os nomes e onde estão os bytes de cada entrada.
#[derive(Debug, PartialEq, Eq)]
pub struct Pacote {
    pub versao: [u8; 3],
    pub idioma: Idioma,
    pub entradas: Vec<(String, Range<usize>)>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ErroPacote {
    Magica,
    Formato(u8),
    Idioma(u8),
    Entradas(usize),
    Nome,
    Tamanho,
    Truncado,
    SobraNoFim,
    Repetido,
}

impl fmt::Display for ErroPacote {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ErroPacote::Magica => write!(f, "não é um pacote de voz"),
            ErroPacote::Formato(v) => write!(f, "formato {v} desconhecido"),
            ErroPacote::Idioma(v) => write!(f, "idioma {v} desconhecido"),
            ErroPacote::Entradas(n) => write!(f, "{n} entradas (máximo {MAX_ENTRADAS})"),
            ErroPacote::Nome => write!(f, "nome de arquivo recusado"),
            ErroPacote::Tamanho => write!(f, "arquivo grande demais"),
            ErroPacote::Truncado => write!(f, "pacote truncado"),
            ErroPacote::SobraNoFim => write!(f, "bytes depois da última entrada"),
            ErroPacote::Repetido => write!(f, "nome repetido"),
        }
    }
}

/// Nome aceito dentro do pacote: partes de `[a-z0-9_-]` separadas por `/`, sem parte vazia.
/// Sem `.`, então nem `..` nem nome oculto; sem `/` no começo, então nunca caminho absoluto.
pub fn nome_valido(nome: &str) -> bool {
    !nome.is_empty()
        && nome.len() <= MAX_NOME
        && nome.split('/').all(|parte| {
            !parte.is_empty()
                && parte
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
        })
}

/// Lê um pacote **já conferido pelo hash**.
pub fn ler(bytes: &[u8]) -> Result<Pacote, ErroPacote> {
    if bytes.len() < CABECALHO || &bytes[..7] != MAGICA {
        return Err(ErroPacote::Magica);
    }
    if bytes[7] != FORMATO {
        return Err(ErroPacote::Formato(bytes[7]));
    }
    let versao = [bytes[8], bytes[9], bytes[10]];
    let idioma = Idioma::de_u8(bytes[11]).ok_or(ErroPacote::Idioma(bytes[11]))?;
    let n = bytes[12] as usize;
    if n == 0 || n > MAX_ENTRADAS {
        return Err(ErroPacote::Entradas(n));
    }
    let mut pos = CABECALHO;
    let mut entradas: Vec<(String, Range<usize>)> = Vec::with_capacity(n);
    for _ in 0..n {
        let tam_nome = *bytes.get(pos).ok_or(ErroPacote::Truncado)? as usize;
        pos += 1;
        let nome = bytes.get(pos..pos + tam_nome).ok_or(ErroPacote::Truncado)?;
        let nome = std::str::from_utf8(nome).map_err(|_| ErroPacote::Nome)?;
        if !nome_valido(nome) {
            return Err(ErroPacote::Nome);
        }
        pos += tam_nome;
        let tam = bytes.get(pos..pos + 4).ok_or(ErroPacote::Truncado)?;
        let tam = u32::from_le_bytes([tam[0], tam[1], tam[2], tam[3]]) as usize;
        if tam > MAX_ENTRADA {
            return Err(ErroPacote::Tamanho);
        }
        pos += 4;
        let fim = pos.checked_add(tam).ok_or(ErroPacote::Truncado)?;
        if fim > bytes.len() {
            return Err(ErroPacote::Truncado);
        }
        if entradas.iter().any(|(n, _)| n == nome) {
            return Err(ErroPacote::Repetido);
        }
        entradas.push((nome.to_string(), pos..fim));
        pos = fim;
    }
    if pos != bytes.len() {
        return Err(ErroPacote::SobraNoFim);
    }
    Ok(Pacote {
        versao,
        idioma,
        entradas,
    })
}

/// Escreve um pacote (gerador e testes). Recusa o que [`ler`] recusaria.
pub fn escrever(
    versao: [u8; 3],
    idioma: Idioma,
    entradas: &[(&str, &[u8])],
) -> Result<Vec<u8>, ErroPacote> {
    if entradas.is_empty() || entradas.len() > MAX_ENTRADAS {
        return Err(ErroPacote::Entradas(entradas.len()));
    }
    let mut v = Vec::new();
    v.extend_from_slice(MAGICA);
    v.push(FORMATO);
    v.extend_from_slice(&versao);
    v.push(idioma as u8);
    v.push(entradas.len() as u8);
    for (i, (nome, dados)) in entradas.iter().enumerate() {
        if !nome_valido(nome) {
            return Err(ErroPacote::Nome);
        }
        if entradas[..i].iter().any(|(n, _)| n == nome) {
            return Err(ErroPacote::Repetido);
        }
        if dados.len() > MAX_ENTRADA {
            return Err(ErroPacote::Tamanho);
        }
        v.push(nome.len() as u8);
        v.extend_from_slice(nome.as_bytes());
        v.extend_from_slice(&(dados.len() as u32).to_le_bytes());
        v.extend_from_slice(dados);
    }
    Ok(v)
}

/// Arquivos do motor que vão no pacote base, sempre presentes (além de `lang/` e dos
/// dicionários da base). `voices/` (variantes como "whisper") fica de fora.
pub const NUCLEO: [&str; 4] = ["phondata", "phonindex", "phontab", "intonations"];

/// Gera o pacote de um idioma a partir de uma `espeak-ng-data` completa.
pub fn gerar(dados: &Path, versao: [u8; 3], idioma: Idioma) -> std::io::Result<Vec<u8>> {
    let nome = idioma.dicionario();
    let bytes = std::fs::read(dados.join(nome))?;
    escrever(versao, idioma, &[(nome, &bytes)])
        .map_err(|e| std::io::Error::other(format!("{nome}: {e}")))
}

#[cfg(test)]
mod testes {
    use super::*;

    fn exemplo() -> Vec<u8> {
        escrever(
            [1, 52, 0],
            Idioma::Ru,
            &[("ru_dict", b"abc"), ("lang/x", b"")],
        )
        .unwrap()
    }

    #[test]
    fn vai_e_volta() {
        let b = exemplo();
        let p = ler(&b).unwrap();
        assert_eq!(p.versao, [1, 52, 0]);
        assert_eq!(p.idioma, Idioma::Ru);
        assert_eq!(p.entradas.len(), 2);
        assert_eq!(&b[p.entradas[0].1.clone()], b"abc");
        assert_eq!(p.entradas[1].0, "lang/x");
        assert!(p.entradas[1].1.is_empty());
    }

    #[test]
    fn nomes_perigosos_recusados() {
        for ruim in [
            "",
            "/etc/passwd",
            "../x",
            "a/../b",
            "a//b",
            "a/",
            ".oculto",
            "Ru_dict",
            "a b",
            "a\\b",
            "x.y",
        ] {
            assert!(!nome_valido(ruim), "{ruim:?}");
        }
        assert!(nome_valido("ru_dict"));
        assert!(nome_valido("lang/zle/ru"));
        assert!(!nome_valido(&"a".repeat(65)));
    }

    #[test]
    fn cada_byte_do_cabecalho_e_conferido() {
        let b = exemplo();
        let mut m = b.clone();
        m[0] = b'X';
        assert_eq!(ler(&m), Err(ErroPacote::Magica));
        let mut m = b.clone();
        m[7] = 2;
        assert_eq!(ler(&m), Err(ErroPacote::Formato(2)));
        let mut m = b.clone();
        m[11] = 99;
        assert_eq!(ler(&m), Err(ErroPacote::Idioma(99)));
        let mut m = b.clone();
        m[12] = 0;
        assert_eq!(ler(&m), Err(ErroPacote::Entradas(0)));
        let mut m = b.clone();
        m[12] = 17;
        assert_eq!(ler(&m), Err(ErroPacote::Entradas(17)));
        let mut m = b.clone();
        m[12] = 3;
        assert_eq!(ler(&m), Err(ErroPacote::Truncado));
    }

    #[test]
    fn truncado_sobra_e_tamanho() {
        let b = exemplo();
        for corte in CABECALHO..b.len() {
            assert!(ler(&b[..corte]).is_err(), "corte {corte}");
        }
        let mut m = b.clone();
        m.push(0);
        assert_eq!(ler(&m), Err(ErroPacote::SobraNoFim));
        // tamanho da primeira entrada = 17 MiB
        let mut m = b.clone();
        let pos = CABECALHO + 1 + "ru_dict".len();
        m[pos..pos + 4].copy_from_slice(&(17u32 * 1024 * 1024).to_le_bytes());
        assert_eq!(ler(&m), Err(ErroPacote::Tamanho));
        // u32::MAX não estoura a conta
        m[pos..pos + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(ler(&m).is_err());
    }

    #[test]
    fn repetido_e_nome_ruim_no_pacote() {
        assert_eq!(
            escrever([1, 52, 0], Idioma::Ru, &[("a", b""), ("a", b"")]),
            Err(ErroPacote::Repetido)
        );
        let mut b = escrever([1, 52, 0], Idioma::Ru, &[("ab", b"")]).unwrap();
        b[CABECALHO + 1] = b'.';
        b[CABECALHO + 2] = b'.';
        assert_eq!(ler(&b), Err(ErroPacote::Nome));
    }
}
