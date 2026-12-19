//! Manifesto compilado: os únicos pacotes de idioma que este binário aceita.
//!
//! Cada pacote é preso à versão do motor (plano, 4.1): um dicionário de outra versão pode
//! carregar e falar errado sem aviso. Trocar o motor exige gerar os pacotes de novo
//! (`scripts/voz/empacotar-idiomas.sh`) e colar aqui a tabela que ele imprime. O teste
//! `pacotes_reproduzem_o_manifesto` (feature `motor`) refaz os pacotes a partir do motor
//! compilado e confere cada hash.

use crate::protocolo::Idioma;

/// Versão do espeak-ng de `scripts/voz/construir-espeak.sh`.
pub const VERSAO_MOTOR: [u8; 3] = [1, 52, 0];

/// Idiomas que vêm com o leitor (pacote base); os outros são baixados à parte.
pub const BASE: [Idioma; 2] = [Idioma::Pt, Idioma::En];

/// Um conjunto de pacotes aceitos: a versão do motor e o SHA-384 (hex) de cada pacote.
#[derive(Clone, Copy, Debug)]
pub struct Manifesto {
    pub versao: [u8; 3],
    pub pacotes: &'static [(Idioma, &'static str)],
}

/// O manifesto deste binário.
pub const OFICIAL: Manifesto = Manifesto {
    versao: VERSAO_MOTOR,
    pacotes: &PACOTES,
};

// Gerado por `scripts/voz/empacotar-idiomas.sh` (espeak-ng 1.52.0, commit 4870adf, com
// scripts/voz/espeak-ng-ordem-estavel.patch: ko e ja mudaram com ele, os outros não).
const PACOTES: [(Idioma, &str); 7] = [
    (
        Idioma::Es,
        "31ea5387742129e848ee9fbb5f1593b28dab7cc3320db7cfd6bd67c1e73b3dfa71782d298fdbe722e34475a3f5381a4f",
    ),
    (
        Idioma::Ru,
        "c89c2f8cf89cfe41d91c217e0175613180c13e2d174217721f2f757e9dade3714f9f04ad30f29bee300d503e0a81008f",
    ),
    (
        Idioma::Zh,
        "2291ac965ec11a2fd36d87e76eb5eb289ccb93072122b9a057d6bfced01205db9ac4055bee9b3937e2b33b9f03a64cd2",
    ),
    (
        Idioma::Ar,
        "bb3d67f94b977d46b113815924c5f8a9200d5fe33239f56995b6e9032abc1678b2956389c5711d3fa50159e49d592ded",
    ),
    (
        Idioma::Hi,
        "5d990c90f3a27c74f74960195ac3405b007d1e64d2cf964ddb39d670af8ac318448e0ec3193764e4792abab08a4fae1d",
    ),
    (
        Idioma::Ko,
        "1e4eae76367d844b7d99627adea4ab37f4cd76e3e04f1b6f293649a3a830e0d87eb2be1c93eefe6f038cf3a09c707eaf",
    ),
    (
        Idioma::Ja,
        "7d5dbec543aaae06b3bbb878072c475e969c88048d0ca8fbed3d00652349ebc94a444094b3da72be7d532692ad146b93",
    ),
];

impl Manifesto {
    /// `"1.52.0"`.
    pub fn versao_texto(&self) -> String {
        let [a, b, c] = self.versao;
        format!("{a}.{b}.{c}")
    }

    /// Idioma do pacote com este SHA-384, se ele for um dos aceitos.
    pub fn idioma_do_hash(&self, sha384: &[u8; 48]) -> Option<Idioma> {
        let hex = hex(sha384);
        self.pacotes
            .iter()
            .find(|(_, h)| h.eq_ignore_ascii_case(&hex))
            .map(|(i, _)| *i)
    }

    /// Nome canônico do arquivo: `cps-voz-ru-1.52.0.cpsvoz`.
    pub fn nome_arquivo(&self, idioma: Idioma) -> String {
        format!("cps-voz-{}-{}.cpsvoz", idioma.codigo(), self.versao_texto())
    }

    /// Idiomas que podem ser instalados à parte.
    pub fn idiomas(&self) -> impl Iterator<Item = Idioma> + '_ {
        self.pacotes.iter().map(|(i, _)| *i)
    }
}

/// Versão escrita no **nome** do arquivo (`cps-voz-<código>-<versão>.cpsvoz`), para dizer
/// "é de outra versão" sem abrir o conteúdo de um arquivo que não conferiu.
pub fn versao_no_nome(nome: &str) -> Option<(Idioma, String)> {
    let resto = nome.strip_prefix("cps-voz-")?.strip_suffix(".cpsvoz")?;
    let (codigo, versao) = resto.split_once('-')?;
    let idioma = Idioma::de_codigo(codigo)?;
    let partes: Vec<&str> = versao.split('.').collect();
    let ok = partes.len() == 3
        && partes
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 3 && p.bytes().all(|b| b.is_ascii_digit()));
    ok.then(|| (idioma, versao.to_string()))
}

/// SHA-384 em hexadecimal minúsculo.
pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn nome_e_versao() {
        assert_eq!(OFICIAL.nome_arquivo(Idioma::Ru), "cps-voz-ru-1.52.0.cpsvoz");
        assert_eq!(
            versao_no_nome("cps-voz-ru-1.51.0.cpsvoz"),
            Some((Idioma::Ru, "1.51.0".to_string()))
        );
        assert_eq!(versao_no_nome("cps-voz-xx-1.51.0.cpsvoz"), None);
        assert_eq!(versao_no_nome("cps-voz-ru-1.51.cpsvoz"), None);
        assert_eq!(versao_no_nome("cps-voz-ru-1.5a.0.cpsvoz"), None);
        assert_eq!(versao_no_nome("ru.cpsvoz"), None);
    }

    #[test]
    fn manifesto_oficial_tem_os_sete_fora_da_base() {
        let fora: Vec<Idioma> = Idioma::TODOS
            .into_iter()
            .filter(|i| !BASE.contains(i))
            .collect();
        assert_eq!(OFICIAL.idiomas().collect::<Vec<_>>(), fora);
        for (_, h) in OFICIAL.pacotes {
            assert_eq!(h.len(), 96, "SHA-384 em hex");
            assert!(h.bytes().all(|b| b.is_ascii_hexdigit()));
        }
    }

    #[test]
    fn procura_pelo_hash() {
        let h = [7u8; 48];
        let hx = hex(&h);
        let tabela: &'static [(Idioma, &'static str)] =
            Box::leak(Box::new([(Idioma::Ko, &*Box::leak(hx.into_boxed_str()))]));
        let m = Manifesto {
            versao: [9, 9, 9],
            pacotes: tabela,
        };
        assert_eq!(m.idioma_do_hash(&h), Some(Idioma::Ko));
        assert_eq!(m.idioma_do_hash(&[8u8; 48]), None);
    }
}
