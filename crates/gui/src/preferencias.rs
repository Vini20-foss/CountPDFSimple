//! Preferências que sobrevivem entre sessões: tema, ajuste de visão e como a última
//! apresentação foi configurada.
//!
//! Arquivo de texto `chave=valor` em `%LOCALAPPDATA%\CountPDFSimple\preferencias.txt` (Windows)
//! ou `$XDG_CONFIG_HOME/CountPDFSimple/preferencias.txt` (Linux, padrão `~/.config`). Leitura
//! estrita: no máximo 4 KiB, só valores conhecidos; qualquer outra coisa é ignorada e vale o
//! padrão. Nada aqui muda o confinamento nem aponta para arquivos.

use std::io::Read;
use std::path::PathBuf;

use crate::cores::Visao;
use crate::idioma::Idioma;
use crate::tema::Tema;

const MAX_BYTES: u64 = 4096;
const ARQUIVO: &str = "preferencias.txt";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Preferencias {
    pub tema: Tema,
    pub visao: Visao,
    pub apresentacao: Apresentacao,
    /// `None` = automático (segue o sistema; sem tradução, inglês).
    pub idioma: Option<Idioma>,
    /// O pedido de doação (Pix) já apareceu na abertura; depois dele, só em Sobre.
    pub doacao_vista: bool,
    /// Linux: a leitura em voz alta como está nas preferências (voz interna, idioma).
    #[cfg(target_os = "linux")]
    pub leitura: Leitura,
}

/// Linux: escolhas da leitura em voz alta. Não existem no Windows (lá a voz é o SAPI).
#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Leitura {
    /// Usar sempre a voz interna, mesmo com o speech-dispatcher presente.
    pub voz_interna: bool,
    /// `None` = idioma de cada trecho pela escrita.
    pub idioma: Option<voz::protocolo::Idioma>,
}

/// Como a última apresentação foi configurada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Apresentacao {
    /// Avança sozinho a cada `intervalo_s` segundos.
    pub automatico: bool,
    pub intervalo_s: u32,
    /// Ao passar da última página, volta para a primeira.
    pub repetir: bool,
}

impl Apresentacao {
    pub const MIN_INTERVALO_S: u32 = 1;
    pub const MAX_INTERVALO_S: u32 = 3600;
}

impl Default for Apresentacao {
    fn default() -> Self {
        Apresentacao {
            automatico: false,
            intervalo_s: 10,
            repetir: false,
        }
    }
}

fn sim_nao(valor: &str) -> Option<bool> {
    match valor {
        "sim" => Some(true),
        "nao" => Some(false),
        _ => None,
    }
}

/// Lê do texto (puro, testável). A última linha válida de cada chave vale.
pub fn de_texto(texto: &str) -> Preferencias {
    let mut p = Preferencias::default();
    for linha in texto.lines() {
        let Some((chave, valor)) = linha.split_once('=') else {
            continue;
        };
        let valor = valor.trim();
        match chave.trim() {
            "tema" => {
                if let Some(t) = Tema::de_id(valor) {
                    p.tema = t;
                }
            }
            "idioma" => {
                if valor == "auto" {
                    p.idioma = None;
                } else if let Some(i) = Idioma::de_id(valor) {
                    p.idioma = Some(i);
                }
            }
            "visao" => {
                if let Some(v) = Visao::de_id(valor) {
                    p.visao = v;
                }
            }
            "apresentacao_automatico" => {
                if let Some(b) = sim_nao(valor) {
                    p.apresentacao.automatico = b;
                }
            }
            "apresentacao_repetir" => {
                if let Some(b) = sim_nao(valor) {
                    p.apresentacao.repetir = b;
                }
            }
            "doacao_vista" => {
                if let Some(b) = sim_nao(valor) {
                    p.doacao_vista = b;
                }
            }
            #[cfg(target_os = "linux")]
            "voz_interna" => {
                if let Some(b) = sim_nao(valor) {
                    p.leitura.voz_interna = b;
                }
            }
            #[cfg(target_os = "linux")]
            "idioma_leitura" => {
                if valor == "auto" {
                    p.leitura.idioma = None;
                } else if let Some(i) = voz::protocolo::Idioma::de_codigo(valor) {
                    p.leitura.idioma = Some(i);
                }
            }
            "apresentacao_intervalo" => {
                // Só dígitos (sem sinal, sem espaço no meio) e dentro dos limites.
                if valor.len() <= 4
                    && valor.bytes().all(|b| b.is_ascii_digit())
                    && let Ok(s) = valor.parse::<u32>()
                    && (Apresentacao::MIN_INTERVALO_S..=Apresentacao::MAX_INTERVALO_S).contains(&s)
                {
                    p.apresentacao.intervalo_s = s;
                }
            }
            _ => {}
        }
    }
    p
}

pub fn para_texto(p: &Preferencias) -> String {
    let a = &p.apresentacao;
    let sn = |b: bool| if b { "sim" } else { "nao" };
    #[allow(unused_mut)]
    let mut texto = format!(
        "tema={}\nvisao={}\napresentacao_automatico={}\napresentacao_intervalo={}\n\
         apresentacao_repetir={}\nidioma={}\ndoacao_vista={}\n",
        p.tema.id(),
        p.visao.id(),
        sn(a.automatico),
        a.intervalo_s,
        sn(a.repetir),
        p.idioma.map_or("auto", Idioma::id),
        sn(p.doacao_vista)
    );
    #[cfg(target_os = "linux")]
    texto.push_str(&format!(
        "voz_interna={}\nidioma_leitura={}\n",
        sn(p.leitura.voz_interna),
        p.leitura.idioma.map_or("auto", |i| i.codigo())
    ));
    texto
}

/// Pasta de dados do leitor do usuário (preferências, registro de falha).
#[cfg(windows)]
pub fn pasta() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join("CountPDFSimple"))
}

/// Pasta de dados do leitor do usuário (preferências, registro de falha).
#[cfg(not(windows))]
pub fn pasta() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|v| !v.is_empty())
                .map(|h| PathBuf::from(h).join(".config"))
        })?;
    Some(base.join("CountPDFSimple"))
}

/// Carrega; sem arquivo (ou ilegível) devolve o padrão.
pub fn carregar() -> Preferencias {
    let Some(caminho) = pasta().map(|p| p.join(ARQUIVO)) else {
        return Preferencias::default();
    };
    let Ok(arquivo) = std::fs::File::open(caminho) else {
        return Preferencias::default();
    };
    let mut bytes = Vec::new();
    if arquivo.take(MAX_BYTES).read_to_end(&mut bytes).is_err() {
        return Preferencias::default();
    }
    de_texto(&String::from_utf8_lossy(&bytes))
}

/// Grava de forma atômica (arquivo temporário e troca), para nunca deixar meio arquivo.
pub fn salvar(p: &Preferencias) -> std::io::Result<()> {
    let pasta = pasta().ok_or_else(|| std::io::Error::other("sem pasta de configuração"))?;
    std::fs::create_dir_all(&pasta)?;
    let temporario = pasta.join(format!("{ARQUIVO}.tmp"));
    std::fs::write(&temporario, para_texto(p))?;
    std::fs::rename(&temporario, pasta.join(ARQUIVO))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vai_e_volta() {
        let p = Preferencias {
            tema: Tema::Neon,
            visao: Visao::Deuteranopia,
            apresentacao: Apresentacao {
                automatico: true,
                intervalo_s: 45,
                repetir: true,
            },
            idioma: Some(Idioma::Ko),
            doacao_vista: true,
            #[cfg(target_os = "linux")]
            leitura: Leitura {
                voz_interna: true,
                idioma: Some(voz::protocolo::Idioma::Ru),
            },
        };
        assert_eq!(de_texto(&para_texto(&p)), p);
        let auto = Preferencias::default();
        assert!(para_texto(&auto).contains("idioma=auto"));
        assert_eq!(de_texto(&para_texto(&auto)), auto);
        assert_eq!(
            de_texto("idioma=xx-YY").idioma,
            None,
            "desconhecido vira automático"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn leitura_em_voz_alta_vai_e_volta_e_recusa_lixo() {
        let p = de_texto("voz_interna=sim\nidioma_leitura=ja\n");
        assert!(p.leitura.voz_interna);
        assert_eq!(p.leitura.idioma, Some(voz::protocolo::Idioma::Ja));
        let p = de_texto("voz_interna=talvez\nidioma_leitura=xx\n");
        assert_eq!(p.leitura, Leitura::default());
        assert!(para_texto(&Preferencias::default()).contains("idioma_leitura=auto"));
    }

    #[test]
    fn intervalo_fora_dos_limites_ou_malformado_e_ignorado() {
        for ruim in [
            "0",
            "3601",
            "-5",
            "+5",
            "1e3",
            "99999999999",
            "5 5",
            "",
            "0x10",
            "٣",
        ] {
            let p = de_texto(&format!("apresentacao_intervalo={ruim}\n"));
            assert_eq!(p.apresentacao.intervalo_s, 10, "{ruim:?}");
        }
        assert_eq!(
            de_texto("apresentacao_intervalo=1")
                .apresentacao
                .intervalo_s,
            1
        );
        assert_eq!(
            de_texto("apresentacao_intervalo=3600")
                .apresentacao
                .intervalo_s,
            3600
        );
        assert_eq!(
            de_texto(" apresentacao_intervalo = 07 ")
                .apresentacao
                .intervalo_s,
            7
        );
        let p = de_texto("apresentacao_automatico=talvez\napresentacao_repetir=SIM\n");
        assert_eq!(p.apresentacao, Apresentacao::default());
    }

    #[test]
    fn valores_desconhecidos_e_lixo_caem_no_padrao() {
        let p = de_texto("tema=roxo\nvisao=\n\u{0}lixo\n=x\ntema\nvisao=cinza=1\n");
        assert_eq!(p, Preferencias::default());
        let p = de_texto(" tema = escuro \r\nvisao=alto-contraste\r\n");
        assert_eq!(p.tema, Tema::Escuro);
        assert_eq!(p.visao, Visao::AltoContraste);
    }
}
