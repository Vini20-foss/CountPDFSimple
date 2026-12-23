//! Mensagens e limites do protocolo GUI ⇄ renderizador (v1).
//!
//! A GUI trata tudo o que chega por aqui como entrada não confiável: o decodificador
//! valida cabeçalho, versão, tipo, tamanho e cada campo antes de expor a mensagem.
//! Este crate não depende de GTK nem de poppler e roda com `forbid(unsafe_code)`.

#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};

/// Versão do protocolo no cabeçalho das mensagens.
pub const VERSAO: u16 = 1;

/// Cabeçalho fixo: versão, tipo, id e tamanho do corpo.
pub const CABECALHO_LEN: usize = 12;

/// Teto de uma mensagem no socket (pixels nunca vão aqui; vão em memfd).
pub const MAX_MENSAGEM: usize = 64 * 1024;

/// Teto de texto em qualquer campo (título, mensagem de erro). Fica abaixo de
/// `MAX_MENSAGEM` com folga para o quadro: texto no teto ainda precisa caber no corpo.
pub const MAX_TEXTO: usize = MAX_MENSAGEM - 1024;

/// Teto da senha de um documento, em bytes UTF-8. O PDF usa no máximo 127 bytes (AES-256,
/// revisão 6); 1 KiB sobra para qualquer leitor e mantém o pedido pequeno.
pub const MAX_SENHA: usize = 1024;

/// Código de `Resposta::Erro` para "o documento pede senha, ou a senha está errada". Os outros
/// códigos ficam no renderizador; este é compartilhado porque a GUI reage a ele (pede a senha).
pub const ERRO_SENHA: u16 = 7;
/// A senha tem caracteres que o poppler em uso não consegue receber com segurança (acima de
/// U+00FF, ou conversor Latin-1 indisponível, a partir do poppler 26.05). Não é "senha errada":
/// ela nem chegou a ser testada.
pub const ERRO_SENHA_NAO_SUPORTADA: u16 = 8;

/// Teto de página aceito do renderizador.
pub const MAX_PAGINAS: u32 = 100_000;

/// Teto de anexos declarados pelo renderizador.
pub const MAX_ANEXOS: u32 = 10_000;

/// Teto de dimensão de bitmap aceito pela GUI.
pub const MAX_LADO_PX: u32 = 16_384;

/// Teto de bytes por bitmap.
pub const MAX_BITMAP_BYTES: u64 = 256 * 1024 * 1024;

/// Teto de escala por pedido.
pub const MAX_ESCALA: f64 = 64.0;

/// Largura máxima de uma miniatura.
pub const MAX_MINIATURA_PX: u32 = 1024;

/// Lado máximo de um ladrilho pedido pela GUI.
pub const MAX_TILE_PX: u32 = 1024;

/// Teto de bytes para texto selecionado entregue via `memfd` selado.
pub const MAX_TEXTO_SELECIONADO_BYTES: u32 = 4 * 1024 * 1024;

/// Tamanho máximo (em bytes UTF-8) do termo de busca textual.
pub const MAX_TERMO_BUSCA: usize = 256;

/// Quantidade máxima de retângulos de busca retornados por página.
pub const MAX_ACHADOS_PAGINA: usize = 256;

pub const TIPO_PEDIDO: u16 = 1;
pub const TIPO_RESPOSTA: u16 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cabecalho {
    pub versao: u16,
    pub tipo: u16,
    pub id: u32,
    pub tamanho: u32,
}

impl Cabecalho {
    pub fn para_bytes(self) -> [u8; CABECALHO_LEN] {
        let mut b = [0u8; CABECALHO_LEN];
        b[0..2].copy_from_slice(&self.versao.to_le_bytes());
        b[2..4].copy_from_slice(&self.tipo.to_le_bytes());
        b[4..8].copy_from_slice(&self.id.to_le_bytes());
        b[8..12].copy_from_slice(&self.tamanho.to_le_bytes());
        b
    }

    pub fn de_bytes(bytes: &[u8]) -> Result<Self, ErroProtocolo> {
        if bytes.len() < CABECALHO_LEN {
            return Err(ErroProtocolo::Curto);
        }
        let versao = u16::from_le_bytes([bytes[0], bytes[1]]);
        let tipo = u16::from_le_bytes([bytes[2], bytes[3]]);
        let id = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
        let tamanho = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
        Ok(Cabecalho {
            versao,
            tipo,
            id,
            tamanho,
        })
    }
}

/// Senha de um documento protegido.
///
/// Só existe para ir da GUI ao renderizador. Regras:
/// - `Debug` nunca mostra o valor (um `{:?}` num log ou num pânico não a vaza);
/// - a memória é zerada quando o valor sai de escopo (`Drop`), inclusive nas cópias (`Clone`);
/// - no fio é um texto comum (`serde(transparent)`): o formato do protocolo não muda.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Senha(String);

impl Senha {
    pub fn nova(texto: String) -> Self {
        Senha(texto)
    }

    pub fn como_str(&self) -> &str {
        &self.0
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Drop for Senha {
    fn drop(&mut self) {
        // Zera a capacidade inteira, não só o comprimento.
        self.0.zeroize();
    }
}

impl std::fmt::Debug for Senha {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Senha(oculta)")
    }
}

/// Pedidos da GUI para o renderizador.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Pedido {
    /// Abre o documento já entregue por SCM_RIGHTS; senha é opcional.
    Abrir { senha: Option<Senha> },
    /// Renderiza uma página inteira na escala pedida.
    Renderizar { pagina: u32, escala: f64 },
    /// Renderiza uma miniatura da página com a largura pedida.
    Miniatura { pagina: u32, largura: u32 },
    /// Tamanho da página na escala pedida (necessário antes dos ladrilhos).
    Tamanho { pagina: u32, escala: f64 },
    /// Ladrilho em pixels da página já escalada; o renderizador recorta o que couber.
    Tile {
        pagina: u32,
        escala: f64,
        x: u32,
        y: u32,
        largura: u32,
        altura: u32,
    },
    /// Extrai o texto selecionado num retângulo (em pontos, origem no topo-esquerdo).
    SelecionarTexto {
        pagina: u32,
        x1_pt: f64,
        y1_pt: f64,
        x2_pt: f64,
        y2_pt: f64,
    },
    /// Busca um termo (UTF-8, não vazio) numa página e devolve os retângulos encontrados.
    Buscar { pagina: u32, termo: String },
    /// Encerra o renderizador de forma limpa.
    Encerrar,
}

/// Retângulo em pontos de PDF (origem no canto superior esquerdo da página).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RetanguloPt {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
}

/// Respostas do renderizador para a GUI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Resposta {
    /// Documento aberto; o tamanho de cada página vem com o bitmap.
    /// `javascript`/`anexos`/`midia` descrevem conteúdo ativo detectado (nunca executado, aberto
    /// nem reproduzido). `midia`: vídeo, som, RichMedia ou 3D.
    Aberto {
        paginas: u32,
        javascript: bool,
        anexos: u32,
        midia: bool,
    },
    /// Bitmap disponível em memfd selado; o fd acompanha esta mensagem.
    Pagina {
        pagina: u32,
        largura: u32,
        altura: u32,
        stride: u32,
    },
    /// Miniatura; o fd do memfd acompanha a mensagem.
    Miniatura {
        pagina: u32,
        largura: u32,
        altura: u32,
        stride: u32,
    },
    /// Tamanho da página em pixels na escala pedida.
    Tamanho {
        pagina: u32,
        largura: u32,
        altura: u32,
    },
    /// Ladrilho recortado; `pagina_largura`/`pagina_altura` são da página inteira.
    Tile {
        pagina: u32,
        x: u32,
        y: u32,
        largura: u32,
        altura: u32,
        stride: u32,
        pagina_largura: u32,
        pagina_altura: u32,
    },
    /// Texto selecionado; se `tamanho > 0`, um `memfd` selado acompanha a mensagem.
    TextoSelecionado { pagina: u32, tamanho: u32 },
    /// Ocorrências de busca numa página; `retangulos` é limitado a `MAX_ACHADOS_PAGINA`.
    Achados {
        pagina: u32,
        total: u32,
        retangulos: Vec<RetanguloPt>,
    },
    /// Falha; código curto e estável, sem texto do PDF.
    Erro { codigo: u16 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErroProtocolo {
    Curto,
    Versao { esperada: u16, recebida: u16 },
    Tipo { esperado: u16, recebido: u16 },
    TamanhoInvalido { declarado: u32, real: usize },
    MensagemGrande,
    Codec,
    Limite(&'static str),
}

impl std::fmt::Display for ErroProtocolo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ErroProtocolo::Curto => write!(f, "mensagem curta"),
            ErroProtocolo::Versao { esperada, recebida } => {
                write!(f, "versão {recebida}, esperada {esperada}")
            }
            ErroProtocolo::Tipo { esperado, recebido } => {
                write!(f, "tipo {recebido}, esperado {esperado}")
            }
            ErroProtocolo::TamanhoInvalido { declarado, real } => {
                write!(f, "tamanho declarado {declarado}, real {real}")
            }
            ErroProtocolo::MensagemGrande => write!(f, "mensagem acima do teto"),
            ErroProtocolo::Codec => write!(f, "corpo inválido"),
            ErroProtocolo::Limite(campo) => write!(f, "campo fora do limite: {campo}"),
        }
    }
}

impl std::error::Error for ErroProtocolo {}

fn quadro(id: u32, tipo: u16, corpo: &[u8]) -> Result<Vec<u8>, ErroProtocolo> {
    if corpo.len() > MAX_MENSAGEM {
        return Err(ErroProtocolo::MensagemGrande);
    }
    let cabecalho = Cabecalho {
        versao: VERSAO,
        tipo,
        id,
        tamanho: corpo.len() as u32,
    };
    let mut out = Vec::with_capacity(CABECALHO_LEN + corpo.len());
    out.extend_from_slice(&cabecalho.para_bytes());
    out.extend_from_slice(corpo);
    Ok(out)
}

fn corpo(bytes: &[u8], tipo_esperado: u16) -> Result<(u32, &[u8]), ErroProtocolo> {
    let cabecalho = Cabecalho::de_bytes(bytes)?;
    if cabecalho.versao != VERSAO {
        return Err(ErroProtocolo::Versao {
            esperada: VERSAO,
            recebida: cabecalho.versao,
        });
    }
    if cabecalho.tipo != tipo_esperado {
        return Err(ErroProtocolo::Tipo {
            esperado: tipo_esperado,
            recebido: cabecalho.tipo,
        });
    }
    let declarado = cabecalho.tamanho as usize;
    let real = bytes.len() - CABECALHO_LEN;
    if declarado != real {
        return Err(ErroProtocolo::TamanhoInvalido {
            declarado: cabecalho.tamanho,
            real,
        });
    }
    if declarado > MAX_MENSAGEM {
        return Err(ErroProtocolo::MensagemGrande);
    }
    Ok((cabecalho.id, &bytes[CABECALHO_LEN..]))
}

fn coordenada_valida(v: f64) -> bool {
    v.is_finite() && v >= 0.0 && v <= f64::from(MAX_LADO_PX)
}

fn retangulo_valido(x1: f64, y1: f64, x2: f64, y2: f64) -> bool {
    coordenada_valida(x1)
        && coordenada_valida(y1)
        && coordenada_valida(x2)
        && coordenada_valida(y2)
        && x1 <= x2
        && y1 <= y2
}

fn validar_pedido(p: &Pedido) -> Result<(), ErroProtocolo> {
    match p {
        Pedido::Abrir { senha } => {
            if senha.as_ref().is_some_and(|s| s.len() > MAX_SENHA) {
                return Err(ErroProtocolo::Limite("senha"));
            }
            Ok(())
        }
        Pedido::Renderizar { pagina, escala } => {
            if *pagina >= MAX_PAGINAS {
                return Err(ErroProtocolo::Limite("pagina"));
            }
            if !escala.is_finite() || *escala <= 0.0 || *escala > MAX_ESCALA {
                return Err(ErroProtocolo::Limite("escala"));
            }
            Ok(())
        }
        Pedido::Miniatura { pagina, largura } => {
            if *pagina >= MAX_PAGINAS {
                return Err(ErroProtocolo::Limite("pagina"));
            }
            if *largura == 0 || *largura > MAX_MINIATURA_PX {
                return Err(ErroProtocolo::Limite("miniatura"));
            }
            Ok(())
        }
        Pedido::Tamanho { pagina, escala } | Pedido::Tile { pagina, escala, .. } => {
            if *pagina >= MAX_PAGINAS {
                return Err(ErroProtocolo::Limite("pagina"));
            }
            if !escala.is_finite() || *escala <= 0.0 || *escala > MAX_ESCALA {
                return Err(ErroProtocolo::Limite("escala"));
            }
            if let Pedido::Tile {
                largura, altura, ..
            } = p
                && (*largura == 0
                    || *altura == 0
                    || *largura > MAX_TILE_PX
                    || *altura > MAX_TILE_PX)
            {
                return Err(ErroProtocolo::Limite("tile"));
            }
            Ok(())
        }
        Pedido::SelecionarTexto {
            pagina,
            x1_pt,
            y1_pt,
            x2_pt,
            y2_pt,
        } => {
            if *pagina >= MAX_PAGINAS {
                return Err(ErroProtocolo::Limite("pagina"));
            }
            if !retangulo_valido(*x1_pt, *y1_pt, *x2_pt, *y2_pt) {
                return Err(ErroProtocolo::Limite("selecao"));
            }
            Ok(())
        }
        Pedido::Buscar { pagina, termo } => {
            if *pagina >= MAX_PAGINAS {
                return Err(ErroProtocolo::Limite("pagina"));
            }
            if termo.trim().is_empty() || termo.len() > MAX_TERMO_BUSCA {
                return Err(ErroProtocolo::Limite("termo"));
            }
            Ok(())
        }
        Pedido::Encerrar => Ok(()),
    }
}

/// Bitmap de resposta: `lado_max` reimpõe no consumidor o mesmo teto do pedido
/// (página inteira usa `MAX_LADO_PX`; tile/miniatura usam o teto do respectivo pedido).
fn validar_bitmap_resposta(
    pagina: u32,
    largura: u32,
    altura: u32,
    stride: u32,
    lado_max: u32,
) -> Result<(), ErroProtocolo> {
    if pagina >= MAX_PAGINAS {
        return Err(ErroProtocolo::Limite("pagina"));
    }
    if largura == 0 || altura == 0 || largura > lado_max || altura > lado_max {
        return Err(ErroProtocolo::Limite("dimensao"));
    }
    if !stride.is_multiple_of(4) || stride != largura * 4 {
        return Err(ErroProtocolo::Limite("stride"));
    }
    let bytes = u64::from(stride) * u64::from(altura);
    if bytes > MAX_BITMAP_BYTES {
        return Err(ErroProtocolo::Limite("bitmap"));
    }
    Ok(())
}

fn validar_resposta(r: &Resposta) -> Result<(), ErroProtocolo> {
    match r {
        Resposta::Aberto {
            paginas, anexos, ..
        } => {
            if *paginas == 0 || *paginas > MAX_PAGINAS {
                return Err(ErroProtocolo::Limite("paginas"));
            }
            if *anexos > MAX_ANEXOS {
                return Err(ErroProtocolo::Limite("anexos"));
            }
            Ok(())
        }
        Resposta::Pagina {
            pagina,
            largura,
            altura,
            stride,
        } => validar_bitmap_resposta(*pagina, *largura, *altura, *stride, MAX_LADO_PX),
        Resposta::Miniatura {
            pagina,
            largura,
            altura,
            stride,
        } => validar_bitmap_resposta(*pagina, *largura, *altura, *stride, MAX_MINIATURA_PX),
        Resposta::Tile {
            pagina,
            largura,
            altura,
            stride,
            ..
        } => validar_bitmap_resposta(*pagina, *largura, *altura, *stride, MAX_TILE_PX),
        Resposta::Tamanho {
            pagina,
            largura,
            altura,
        } => {
            if *pagina >= MAX_PAGINAS {
                return Err(ErroProtocolo::Limite("pagina"));
            }
            if *largura == 0 || *altura == 0 || *largura > MAX_LADO_PX || *altura > MAX_LADO_PX {
                return Err(ErroProtocolo::Limite("dimensao"));
            }
            Ok(())
        }
        Resposta::TextoSelecionado { pagina, tamanho } => {
            if *pagina >= MAX_PAGINAS {
                return Err(ErroProtocolo::Limite("pagina"));
            }
            if *tamanho > MAX_TEXTO_SELECIONADO_BYTES {
                return Err(ErroProtocolo::Limite("texto"));
            }
            Ok(())
        }
        Resposta::Achados {
            pagina,
            total,
            retangulos,
        } => {
            if *pagina >= MAX_PAGINAS {
                return Err(ErroProtocolo::Limite("pagina"));
            }
            if retangulos.len() > MAX_ACHADOS_PAGINA
                || (*total as usize) < retangulos.len()
                || *total > MAX_PAGINAS
            {
                return Err(ErroProtocolo::Limite("achados"));
            }
            for r in retangulos {
                if !retangulo_valido(r.x1, r.y1, r.x2, r.y2) {
                    return Err(ErroProtocolo::Limite("retangulo"));
                }
            }
            Ok(())
        }
        Resposta::Erro { .. } => Ok(()),
    }
}

/// Codifica um pedido. O quadro volta em [`Zeroizing`]: um pedido pode levar a senha do
/// documento, e o buffer é zerado quando sai de escopo. O corpo é montado num buffer de tamanho
/// fixo (sem realocação, que deixaria cópias soltas na memória) e também é zerado.
pub fn codificar_pedido(id: u32, pedido: &Pedido) -> Result<Zeroizing<Vec<u8>>, ErroProtocolo> {
    validar_pedido(pedido)?;
    let mut rascunho = Zeroizing::new(vec![0u8; MAX_MENSAGEM]);
    let usado = postcard::to_slice(pedido, &mut rascunho[..])
        .map_err(|_| ErroProtocolo::Codec)?
        .len();
    quadro(id, TIPO_PEDIDO, &rascunho[..usado]).map(Zeroizing::new)
}

pub fn decodificar_pedido(bytes: &[u8]) -> Result<(u32, Pedido), ErroProtocolo> {
    let (id, corpo) = corpo(bytes, TIPO_PEDIDO)?;
    let pedido: Pedido = postcard::from_bytes(corpo).map_err(|_| ErroProtocolo::Codec)?;
    validar_pedido(&pedido)?;
    Ok((id, pedido))
}

pub fn codificar_resposta(id: u32, resposta: &Resposta) -> Result<Vec<u8>, ErroProtocolo> {
    validar_resposta(resposta)?;
    let corpo = postcard::to_stdvec(resposta).map_err(|_| ErroProtocolo::Codec)?;
    quadro(id, TIPO_RESPOSTA, &corpo)
}

pub fn decodificar_resposta(bytes: &[u8]) -> Result<(u32, Resposta), ErroProtocolo> {
    let (id, corpo) = corpo(bytes, TIPO_RESPOSTA)?;
    let resposta: Resposta = postcard::from_bytes(corpo).map_err(|_| ErroProtocolo::Codec)?;
    validar_resposta(&resposta)?;
    Ok((id, resposta))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn senha_vai_no_quadro_e_nunca_no_debug() {
        let s = Senha::nova("segredo-ção".to_owned());
        assert_eq!(s.como_str(), "segredo-ção");
        assert_eq!(s.len(), 13);
        assert!(!s.is_empty() && Senha::nova(String::new()).is_empty());
        let texto = format!("{s:?}");
        assert!(!texto.is_empty() && !texto.contains("segredo"), "{texto}");
        let pedido = Pedido::Abrir { senha: Some(s) };
        assert!(!format!("{pedido:?}").contains("segredo"));
        let quadro = codificar_pedido(7, &pedido).expect("codificar");
        let (id, volta) = decodificar_pedido(&quadro).expect("decodificar");
        assert_eq!((id, &volta), (7, &pedido));
    }

    #[test]
    fn limites_coerentes() {
        // Avaliado em tempo de compilação: os limites não podem se contradizer.
        const {
            assert!(MAX_LADO_PX as u64 * 4 <= MAX_BITMAP_BYTES);
            assert!(4096u64 * 4096 * 4 <= MAX_BITMAP_BYTES);
            assert!(16384u64 * 16384 * 4 > MAX_BITMAP_BYTES);
            assert!(MAX_MENSAGEM < MAX_BITMAP_BYTES as usize);
            assert!(MAX_MENSAGEM == 65_536);
            assert!(MAX_TEXTO + 1024 == MAX_MENSAGEM);
            assert!(MAX_TEXTO < MAX_MENSAGEM);
        }
    }

    #[test]
    fn cabecalho_ida_e_volta() {
        let c = Cabecalho {
            versao: VERSAO,
            tipo: TIPO_PEDIDO,
            id: 0xdead_beef,
            tamanho: 42,
        };
        assert_eq!(Cabecalho::de_bytes(&c.para_bytes()), Ok(c));
        assert_eq!(Cabecalho::para_bytes(c).len(), CABECALHO_LEN);
    }

    #[test]
    fn cabecalho_curto_e_rejeitado() {
        assert_eq!(Cabecalho::de_bytes(&[0u8; 11]), Err(ErroProtocolo::Curto));
    }

    #[test]
    fn pedido_ida_e_volta() {
        for pedido in [
            Pedido::Abrir { senha: None },
            Pedido::Abrir {
                senha: Some(Senha::nova("segredo".into())),
            },
            Pedido::Renderizar {
                pagina: 7,
                escala: 1.5,
            },
            Pedido::SelecionarTexto {
                pagina: 2,
                x1_pt: 10.0,
                y1_pt: 20.0,
                x2_pt: 120.0,
                y2_pt: 40.0,
            },
            Pedido::Buscar {
                pagina: 3,
                termo: "Speex".into(),
            },
            Pedido::Encerrar,
        ] {
            let bytes = codificar_pedido(9, &pedido).expect("codificar");
            let (id, de_volta) = decodificar_pedido(&bytes).expect("decodificar");
            assert_eq!(id, 9);
            assert_eq!(de_volta, pedido);
        }
    }

    #[test]
    fn resposta_ida_e_volta() {
        for resposta in [
            Resposta::Aberto {
                paginas: 65,
                javascript: false,
                anexos: 0,
                midia: false,
            },
            Resposta::Pagina {
                pagina: 0,
                largura: 612,
                altura: 792,
                stride: 2448,
            },
            Resposta::Miniatura {
                pagina: 4,
                largura: 160,
                altura: 207,
                stride: 640,
            },
            Resposta::Tamanho {
                pagina: 4,
                largura: 612,
                altura: 792,
            },
            Resposta::TextoSelecionado {
                pagina: 2,
                tamanho: 48,
            },
            Resposta::Achados {
                pagina: 3,
                total: 1,
                retangulos: vec![RetanguloPt {
                    x1: 12.0,
                    y1: 24.0,
                    x2: 88.0,
                    y2: 36.0,
                }],
            },
            Resposta::Erro { codigo: 7 },
        ] {
            let bytes = codificar_resposta(3, &resposta).expect("codificar");
            let (id, de_volta) = decodificar_resposta(&bytes).expect("decodificar");
            assert_eq!(id, 3);
            assert_eq!(de_volta, resposta);
        }
    }

    #[test]
    fn rejeita_versao_tipo_e_tamanho() {
        let mut bytes = codificar_pedido(1, &Pedido::Encerrar).expect("codificar");
        bytes[0] = 99; // versão
        assert!(matches!(
            decodificar_pedido(&bytes),
            Err(ErroProtocolo::Versao { .. })
        ));

        let mut bytes = codificar_pedido(1, &Pedido::Encerrar).expect("codificar");
        bytes[2] = TIPO_RESPOSTA as u8; // tipo
        assert!(matches!(
            decodificar_pedido(&bytes),
            Err(ErroProtocolo::Tipo { .. })
        ));

        let mut bytes = codificar_pedido(1, &Pedido::Encerrar).expect("codificar");
        bytes[8] = bytes[8].wrapping_add(1); // tamanho declarado
        assert!(matches!(
            decodificar_pedido(&bytes),
            Err(ErroProtocolo::TamanhoInvalido { .. })
        ));

        assert_eq!(decodificar_pedido(&[]), Err(ErroProtocolo::Curto));
        assert_eq!(decodificar_pedido(&[0u8; 11]), Err(ErroProtocolo::Curto));
    }

    #[test]
    fn recusa_campos_fora_do_teto() {
        assert!(matches!(
            codificar_pedido(
                1,
                &Pedido::Renderizar {
                    pagina: MAX_PAGINAS,
                    escala: 1.0
                }
            ),
            Err(ErroProtocolo::Limite("pagina"))
        ));
        for escala in [0.0, -1.0, f64::NAN, f64::INFINITY, MAX_ESCALA + 0.1] {
            assert!(
                codificar_pedido(1, &Pedido::Renderizar { pagina: 0, escala }).is_err(),
                "escala {escala} deveria falhar"
            );
        }
        assert!(matches!(
            codificar_resposta(
                1,
                &Resposta::Pagina {
                    pagina: 0,
                    largura: 10,
                    altura: 10,
                    stride: 41
                }
            ),
            Err(ErroProtocolo::Limite("stride"))
        ));
        assert!(matches!(
            codificar_resposta(
                1,
                &Resposta::Pagina {
                    pagina: 0,
                    largura: MAX_LADO_PX + 1,
                    altura: 1,
                    stride: 4 * (MAX_LADO_PX + 1)
                }
            ),
            Err(ErroProtocolo::Limite("dimensao"))
        ));
        assert!(matches!(
            codificar_resposta(
                1,
                &Resposta::Aberto {
                    paginas: 0,
                    javascript: false,
                    anexos: 0,
                    midia: false
                }
            ),
            Err(ErroProtocolo::Limite("paginas"))
        ));
    }

    #[test]
    fn limites_de_miniatura() {
        assert!(
            codificar_pedido(
                1,
                &Pedido::Miniatura {
                    pagina: 0,
                    largura: MAX_MINIATURA_PX
                }
            )
            .is_ok()
        );
        for largura in [0, MAX_MINIATURA_PX + 1] {
            assert_eq!(
                codificar_pedido(1, &Pedido::Miniatura { pagina: 0, largura }),
                Err(ErroProtocolo::Limite("miniatura")),
                "largura {largura}"
            );
        }
        assert_eq!(
            codificar_pedido(
                1,
                &Pedido::Miniatura {
                    pagina: MAX_PAGINAS,
                    largura: 100
                }
            ),
            Err(ErroProtocolo::Limite("pagina"))
        );
    }

    #[test]
    fn limites_de_selecao_e_busca() {
        assert!(
            codificar_pedido(
                1,
                &Pedido::SelecionarTexto {
                    pagina: 0,
                    x1_pt: 0.0,
                    y1_pt: 0.0,
                    x2_pt: f64::from(MAX_LADO_PX),
                    y2_pt: f64::from(MAX_LADO_PX),
                }
            )
            .is_ok()
        );
        // retângulo invertido ou negativo é rejeitado
        assert_eq!(
            codificar_pedido(
                1,
                &Pedido::SelecionarTexto {
                    pagina: 0,
                    x1_pt: 20.0,
                    y1_pt: 10.0,
                    x2_pt: 10.0,
                    y2_pt: 30.0,
                }
            ),
            Err(ErroProtocolo::Limite("selecao"))
        );
        assert_eq!(
            codificar_pedido(
                1,
                &Pedido::SelecionarTexto {
                    pagina: 0,
                    x1_pt: -1.0,
                    y1_pt: 0.0,
                    x2_pt: 10.0,
                    y2_pt: 10.0,
                }
            ),
            Err(ErroProtocolo::Limite("selecao"))
        );

        // busca vazia ou maior que MAX_TERMO_BUSCA é rejeitada
        assert_eq!(
            codificar_pedido(
                1,
                &Pedido::Buscar {
                    pagina: 0,
                    termo: "   ".into(),
                }
            ),
            Err(ErroProtocolo::Limite("termo"))
        );
        assert_eq!(
            codificar_pedido(
                1,
                &Pedido::Buscar {
                    pagina: 0,
                    termo: "a".repeat(MAX_TERMO_BUSCA + 1),
                }
            ),
            Err(ErroProtocolo::Limite("termo"))
        );
        assert!(
            codificar_pedido(
                1,
                &Pedido::Buscar {
                    pagina: 0,
                    termo: "a".repeat(MAX_TERMO_BUSCA),
                }
            )
            .is_ok()
        );

        // TextoSelecionado e Achados respeitam os tetos
        assert!(
            codificar_resposta(
                1,
                &Resposta::TextoSelecionado {
                    pagina: 0,
                    tamanho: MAX_TEXTO_SELECIONADO_BYTES,
                }
            )
            .is_ok()
        );
        assert_eq!(
            codificar_resposta(
                1,
                &Resposta::TextoSelecionado {
                    pagina: 0,
                    tamanho: MAX_TEXTO_SELECIONADO_BYTES + 1,
                }
            ),
            Err(ErroProtocolo::Limite("texto"))
        );
        assert_eq!(
            codificar_resposta(
                1,
                &Resposta::Achados {
                    pagina: 0,
                    total: 0,
                    retangulos: vec![RetanguloPt {
                        x1: 0.0,
                        y1: 0.0,
                        x2: 10.0,
                        y2: 10.0,
                    }],
                }
            ),
            Err(ErroProtocolo::Limite("achados"))
        );
    }

    #[test]
    fn recusa_texto_acima_do_teto() {
        let senha = Some(Senha::nova("x".repeat(MAX_SENHA + 1)));
        assert_eq!(
            codificar_pedido(1, &Pedido::Abrir { senha }),
            Err(ErroProtocolo::Limite("senha"))
        );
    }

    #[test]
    fn corpo_maior_que_o_teto_e_rejeitado() {
        let mut bytes = codificar_pedido(1, &Pedido::Encerrar).expect("codificar");
        bytes[8..12].copy_from_slice(&(MAX_MENSAGEM as u32 + 1).to_le_bytes());
        assert_eq!(
            decodificar_pedido(&bytes),
            Err(ErroProtocolo::TamanhoInvalido {
                declarado: MAX_MENSAGEM as u32 + 1,
                real: 1,
            })
        );
    }

    fn quadro_cru(declarado: u32, real: usize) -> Vec<u8> {
        let mut v = vec![0u8; CABECALHO_LEN + real];
        let c = Cabecalho {
            versao: VERSAO,
            tipo: TIPO_PEDIDO,
            id: 1,
            tamanho: declarado,
        };
        v[..CABECALHO_LEN].copy_from_slice(&c.para_bytes());
        v
    }

    #[test]
    fn limites_de_mensagem_sao_inclusivos() {
        // Corpo exatamente no teto passa; um byte a mais não.
        assert!(quadro(1, TIPO_PEDIDO, &vec![0u8; MAX_MENSAGEM]).is_ok());
        assert_eq!(
            quadro(1, TIPO_PEDIDO, &vec![0u8; MAX_MENSAGEM + 1]),
            Err(ErroProtocolo::MensagemGrande)
        );

        // Cabeçalho anunciando exatamente o teto convive com o corpo do tamanho real.
        assert!(corpo(&quadro_cru(MAX_MENSAGEM as u32, MAX_MENSAGEM), TIPO_PEDIDO).is_ok());
        assert_eq!(
            corpo(
                &quadro_cru(MAX_MENSAGEM as u32 + 1, MAX_MENSAGEM + 1),
                TIPO_PEDIDO
            ),
            Err(ErroProtocolo::MensagemGrande)
        );
    }

    #[test]
    fn senha_nunca_aparece_no_debug() {
        let pedido = Pedido::Abrir {
            senha: Some(Senha::nova("hunter2-segredo".into())),
        };
        let texto = format!("{pedido:?} {pedido:#?}");
        assert!(!texto.contains("hunter2"), "{texto}");
        assert!(texto.contains("Senha(oculta)"), "{texto}");
    }

    #[test]
    fn senha_tem_o_mesmo_formato_de_um_texto_no_fio() {
        // `serde(transparent)`: GUI e renderizador de versões vizinhas continuam se entendendo.
        let com_tipo = postcard::to_stdvec(&Senha::nova("abc".into())).unwrap();
        let texto = postcard::to_stdvec(&String::from("abc")).unwrap();
        assert_eq!(com_tipo, texto);
    }

    #[test]
    fn senha_acima_do_teto_e_recusada_na_decodificacao() {
        // Quem monta o quadro à mão (renderizador ou GUI adulterados) também esbarra no teto.
        let corpo = postcard::to_stdvec(&Pedido::Abrir {
            senha: Some(Senha::nova("x".repeat(MAX_SENHA + 1))),
        })
        .unwrap();
        let q = quadro(1, TIPO_PEDIDO, &corpo).unwrap();
        assert_eq!(decodificar_pedido(&q), Err(ErroProtocolo::Limite("senha")));
    }

    #[test]
    fn validacao_aceita_os_limites_exatos() {
        // A senha no teto cabe no quadro e volta inteira.
        let senha = Senha::nova("é".repeat(MAX_SENHA / 2));
        assert_eq!(senha.len(), MAX_SENHA);
        let quadro = codificar_pedido(
            1,
            &Pedido::Abrir {
                senha: Some(senha.clone()),
            },
        )
        .unwrap();
        assert_eq!(
            decodificar_pedido(&quadro).unwrap().1,
            Pedido::Abrir { senha: Some(senha) }
        );
        assert!(
            validar_pedido(&Pedido::Renderizar {
                pagina: 0,
                escala: MAX_ESCALA
            })
            .is_ok()
        );
        assert!(
            validar_pedido(&Pedido::Renderizar {
                pagina: MAX_PAGINAS - 1,
                escala: 1.0
            })
            .is_ok()
        );

        assert!(
            validar_resposta(&Resposta::Aberto {
                paginas: MAX_PAGINAS,
                javascript: false,
                anexos: 0,
                midia: false
            })
            .is_ok()
        );
        assert_eq!(
            validar_resposta(&Resposta::Aberto {
                paginas: MAX_PAGINAS + 1,
                javascript: false,
                anexos: 0,
                midia: false
            }),
            Err(ErroProtocolo::Limite("paginas"))
        );

        assert!(
            validar_resposta(&Resposta::Aberto {
                paginas: 1,
                javascript: true,
                anexos: MAX_ANEXOS,
                midia: false
            })
            .is_ok()
        );
        assert_eq!(
            validar_resposta(&Resposta::Aberto {
                paginas: 1,
                javascript: true,
                anexos: MAX_ANEXOS + 1,
                midia: false
            }),
            Err(ErroProtocolo::Limite("anexos"))
        );

        // Largura e altura têm teto e piso independentes.
        let base = |largura, altura| Resposta::Pagina {
            pagina: 0,
            largura,
            altura,
            stride: largura * 4,
        };
        assert_eq!(
            validar_resposta(&base(0, 1)),
            Err(ErroProtocolo::Limite("dimensao"))
        );
        assert_eq!(
            validar_resposta(&base(1, 0)),
            Err(ErroProtocolo::Limite("dimensao"))
        );
        assert_eq!(
            validar_resposta(&base(1, MAX_LADO_PX + 1)),
            Err(ErroProtocolo::Limite("dimensao"))
        );

        let largura = MAX_LADO_PX;
        assert!(validar_resposta(&base(1, MAX_LADO_PX)).is_ok());
        assert!(
            validar_resposta(&Resposta::Pagina {
                pagina: 0,
                largura,
                altura: 1,
                stride: largura * 4,
            })
            .is_ok()
        );
        // 8192x8192 ARGB32 = exatamente o teto de bytes.
        assert!(
            validar_resposta(&Resposta::Pagina {
                pagina: 0,
                largura: 8192,
                altura: 8192,
                stride: 8192 * 4,
            })
            .is_ok()
        );
        assert_eq!(
            validar_resposta(&Resposta::Pagina {
                pagina: 0,
                largura: 8192,
                altura: 8193,
                stride: 8192 * 4,
            }),
            Err(ErroProtocolo::Limite("bitmap"))
        );
        // Stride múltiplo de 4 mas diferente de largura*4 continua inválido:
        // distingue a checagem `a || b` de `a && b`.
        assert_eq!(
            validar_resposta(&Resposta::Pagina {
                pagina: 0,
                largura: 10,
                altura: 10,
                stride: 12,
            }),
            Err(ErroProtocolo::Limite("stride"))
        );
    }

    #[test]
    fn erros_tem_mensagem_util() {
        assert_eq!(
            ErroProtocolo::Limite("senha").to_string(),
            "campo fora do limite: senha"
        );
        assert_eq!(
            ErroProtocolo::Versao {
                esperada: 1,
                recebida: 2
            }
            .to_string(),
            "versão 2, esperada 1"
        );
        assert_eq!(
            ErroProtocolo::TamanhoInvalido {
                declarado: 5,
                real: 3
            }
            .to_string(),
            "tamanho declarado 5, real 3"
        );
    }
}

#[cfg(test)]
mod proptests {
    use super::*;
    use proptest::prelude::*;

    fn pedido_arb() -> impl Strategy<Value = Pedido> {
        prop_oneof![
            proptest::option::of(".{0,64}").prop_map(|s| Pedido::Abrir {
                senha: s.map(Senha::nova)
            }),
            (0u32..MAX_PAGINAS, 0.01f64..MAX_ESCALA)
                .prop_map(|(pagina, escala)| Pedido::Renderizar { pagina, escala }),
            (0u32..MAX_PAGINAS, 1u32..=MAX_MINIATURA_PX)
                .prop_map(|(pagina, largura)| Pedido::Miniatura { pagina, largura }),
            Just(Pedido::Encerrar),
        ]
    }

    fn resposta_arb() -> impl Strategy<Value = Resposta> {
        prop_oneof![
            (
                1u32..=MAX_PAGINAS,
                any::<bool>(),
                0u32..=MAX_ANEXOS,
                any::<bool>()
            )
                .prop_map(|(paginas, javascript, anexos, midia)| Resposta::Aberto {
                    paginas,
                    javascript,
                    anexos,
                    midia,
                }),
            (0u32..MAX_PAGINAS, 1u32..=4096, 1u32..=4096).prop_map(|(pagina, largura, altura)| {
                Resposta::Pagina {
                    pagina,
                    largura,
                    altura,
                    stride: largura * 4,
                }
            }),
            any::<u16>().prop_map(|codigo| Resposta::Erro { codigo }),
        ]
    }

    proptest! {
        #[test]
        fn pedido_sobrevive_ao_quadro(p in pedido_arb(), id in any::<u32>()) {
            let bytes = codificar_pedido(id, &p).unwrap();
            let (id2, p2) = decodificar_pedido(&bytes).unwrap();
            prop_assert_eq!(id, id2);
            prop_assert_eq!(p, p2);
        }

        #[test]
        fn resposta_sobrevive_ao_quadro(r in resposta_arb(), id in any::<u32>()) {
            let bytes = codificar_resposta(id, &r).unwrap();
            let (id2, r2) = decodificar_resposta(&bytes).unwrap();
            prop_assert_eq!(id, id2);
            prop_assert_eq!(r, r2);
        }

        #[test]
        fn bytes_arbitrarios_nunca_entram_em_panico(bytes in proptest::collection::vec(any::<u8>(), 0..300)) {
            let _ = decodificar_pedido(&bytes);
            let _ = decodificar_resposta(&bytes);
        }

        #[test]
        fn truncamento_nunca_entra_em_panico(p in pedido_arb(), corte in 0usize..200) {
            let bytes = codificar_pedido(1, &p).unwrap();
            let corte = corte.min(bytes.len());
            let _ = decodificar_pedido(&bytes[..corte]);
        }
    }
}

#[cfg(test)]
mod testes_de_limites_do_pedido {
    //! Cobertura que faltava: `Tamanho` e `Tile` não entravam na ida e volta genérica,
    //! então mutações nos limites desses pedidos sobreviviam.
    use super::*;

    fn tile(largura: u32, altura: u32) -> Pedido {
        Pedido::Tile {
            pagina: 0,
            escala: 1.0,
            x: 0,
            y: 0,
            largura,
            altura,
        }
    }

    #[test]
    fn tamanho_e_tile_ida_e_volta() {
        for pedido in [
            Pedido::Tamanho {
                pagina: 3,
                escala: 1.5,
            },
            tile(512, 512),
        ] {
            let bytes = codificar_pedido(7, &pedido).expect("codificar");
            let (id, de_volta) = decodificar_pedido(&bytes).expect("decodificar");
            assert_eq!(id, 7);
            assert_eq!(de_volta, pedido);
        }
    }

    #[test]
    fn tamanho_e_tile_recusam_pagina_e_escala_fora_do_teto() {
        for pedido in [
            Pedido::Tamanho {
                pagina: MAX_PAGINAS,
                escala: 1.0,
            },
            tile(1, 1),
        ] {
            let mut fora = pedido.clone();
            match &mut fora {
                Pedido::Tamanho { pagina, .. } | Pedido::Tile { pagina, .. } => {
                    *pagina = MAX_PAGINAS
                }
                _ => unreachable!(),
            }
            assert!(matches!(
                codificar_pedido(1, &fora),
                Err(ErroProtocolo::Limite("pagina"))
            ));
        }
        for escala in [0.0, -1.0, f64::NAN, f64::INFINITY, MAX_ESCALA + 0.1] {
            assert!(codificar_pedido(1, &Pedido::Tamanho { pagina: 0, escala }).is_err());
            let mut p = tile(1, 1);
            if let Pedido::Tile { escala: e, .. } = &mut p {
                *e = escala;
            }
            assert!(codificar_pedido(1, &p).is_err());
        }
    }

    #[test]
    fn tile_recusa_dimensao_zero_ou_acima_do_teto() {
        for (largura, altura) in [(0, 1), (1, 0), (MAX_TILE_PX + 1, 1), (1, MAX_TILE_PX + 1)] {
            assert!(
                matches!(
                    codificar_pedido(1, &tile(largura, altura)),
                    Err(ErroProtocolo::Limite("tile"))
                ),
                "tile {largura}x{altura} deveria ser recusado"
            );
        }
        assert!(codificar_pedido(1, &tile(MAX_TILE_PX, MAX_TILE_PX)).is_ok());
    }

    #[test]
    fn constantes_de_teto_tem_o_valor_publicado() {
        // Contrato documentado em contracts.md; pega mutação na expressão da constante.
        assert_eq!(MAX_TEXTO_SELECIONADO_BYTES, 4_194_304);
        assert_eq!(MAX_TILE_PX, 1024);
        assert_eq!(MAX_MINIATURA_PX, 1024);
        assert_eq!(MAX_LADO_PX, 16_384);
    }

    #[test]
    fn os_limites_exatos_de_tamanho_e_tile_sao_aceitos() {
        // Fronteiras inclusivas: mutações que trocam `>` por `>=` mudam o resultado aqui.
        assert!(
            codificar_pedido(
                1,
                &Pedido::Tamanho {
                    pagina: MAX_PAGINAS - 1,
                    escala: MAX_ESCALA,
                }
            )
            .is_ok()
        );
        let mut p = tile(1, 1);
        if let Pedido::Tile { pagina, escala, .. } = &mut p {
            *pagina = MAX_PAGINAS - 1;
            *escala = MAX_ESCALA;
        }
        assert!(codificar_pedido(1, &p).is_ok());
    }

    #[test]
    fn respostas_aceitam_os_limites_exatos() {
        assert!(
            codificar_resposta(
                1,
                &Resposta::Tamanho {
                    pagina: MAX_PAGINAS - 1,
                    largura: MAX_LADO_PX,
                    altura: MAX_LADO_PX,
                }
            )
            .is_ok()
        );
        assert!(
            codificar_resposta(
                1,
                &Resposta::TextoSelecionado {
                    pagina: 0,
                    tamanho: MAX_TEXTO_SELECIONADO_BYTES,
                }
            )
            .is_ok()
        );
        assert!(
            codificar_resposta(
                1,
                &Resposta::Achados {
                    pagina: 0,
                    total: MAX_PAGINAS,
                    retangulos: Vec::new(),
                }
            )
            .is_ok()
        );
        assert!(
            codificar_resposta(
                1,
                &Resposta::Achados {
                    pagina: 0,
                    total: 1,
                    retangulos: vec![RetanguloPt {
                        x1: 0.0,
                        y1: 0.0,
                        x2: f64::from(MAX_LADO_PX),
                        y2: 1.0,
                    }],
                }
            )
            .is_ok(),
            "coordenada exatamente no teto é válida"
        );
        assert!(matches!(
            codificar_resposta(
                1,
                &Resposta::Achados {
                    pagina: 0,
                    total: 1,
                    retangulos: vec![RetanguloPt {
                        x1: 0.0,
                        y1: 0.0,
                        x2: f64::from(MAX_LADO_PX) + 1.0,
                        y2: 1.0,
                    }],
                }
            ),
            Err(ErroProtocolo::Limite("retangulo"))
        ));

        // Cada condição de dimensão sozinha precisa rejeitar (pega mutações de `||`/`&&`).
        for (largura, altura) in [(0, 1), (1, 0), (MAX_LADO_PX + 1, 1), (1, MAX_LADO_PX + 1)] {
            assert!(
                matches!(
                    codificar_resposta(
                        1,
                        &Resposta::Tamanho {
                            pagina: 0,
                            largura,
                            altura,
                        }
                    ),
                    Err(ErroProtocolo::Limite("dimensao"))
                ),
                "Tamanho {largura}x{altura} deveria ser recusado"
            );
        }

        // Limite de quantidade de retângulos: 256 vale, 257 não.
        let rets = |n: usize| {
            (0..n)
                .map(|i| RetanguloPt {
                    x1: i as f64,
                    y1: 0.0,
                    x2: i as f64 + 1.0,
                    y2: 1.0,
                })
                .collect::<Vec<_>>()
        };
        assert!(
            codificar_resposta(
                1,
                &Resposta::Achados {
                    pagina: 0,
                    total: 256,
                    retangulos: rets(256),
                }
            )
            .is_ok()
        );
        assert!(matches!(
            codificar_resposta(
                1,
                &Resposta::Achados {
                    pagina: 0,
                    total: 257,
                    retangulos: rets(257),
                }
            ),
            Err(ErroProtocolo::Limite("achados"))
        ));
    }

    #[test]
    fn resposta_de_tile_e_miniatura_reimpõe_o_teto_do_pedido() {
        let resposta_tile = |lado: u32| Resposta::Tile {
            pagina: 0,
            x: 0,
            y: 0,
            largura: lado,
            altura: 1,
            stride: lado * 4,
            pagina_largura: lado,
            pagina_altura: 1,
        };
        assert!(codificar_resposta(1, &resposta_tile(MAX_TILE_PX)).is_ok());
        assert!(matches!(
            codificar_resposta(1, &resposta_tile(MAX_TILE_PX + 1)),
            Err(ErroProtocolo::Limite("dimensao"))
        ));
        let miniatura = |lado: u32| Resposta::Miniatura {
            pagina: 0,
            largura: lado,
            altura: 1,
            stride: lado * 4,
        };
        assert!(codificar_resposta(1, &miniatura(MAX_MINIATURA_PX)).is_ok());
        assert!(matches!(
            codificar_resposta(1, &miniatura(MAX_MINIATURA_PX + 1)),
            Err(ErroProtocolo::Limite("dimensao"))
        ));
        // Página inteira continua aceitando o teto maior.
        assert!(
            codificar_resposta(
                1,
                &Resposta::Pagina {
                    pagina: 0,
                    largura: MAX_LADO_PX,
                    altura: 1,
                    stride: MAX_LADO_PX * 4,
                }
            )
            .is_ok()
        );
    }
}
