//! Modo protocolo do renderizador: serve um documento por um canal já aberto.
//!
//! Linux: socket herdado como fd 3, PDF por `SCM_RIGHTS`, confinamento (Landlock + seccomp)
//! aplicado antes do primeiro pedido. Windows: pipes no stdin/stdout, PDF por handle duplicado
//! pela GUI. O que muda entre os dois fica em `plataforma.rs`; este laço é o mesmo.

use std::io;

use protocolo::{
    CABECALHO_LEN, MAX_ACHADOS_PAGINA, MAX_MENSAGEM, MAX_MINIATURA_PX, MAX_TEXTO_SELECIONADO_BYTES,
    Pedido, Resposta, RetanguloPt,
};

use crate::geometria::{ErroGeometria, dimensoes};
use crate::plataforma::{self, Buffer, Canal};

pub const ERRO_ABRIR: u16 = 1;
pub const ERRO_SEM_DOCUMENTO: u16 = 2;
pub const ERRO_PAGINA: u16 = 3;
pub const ERRO_GEOMETRIA: u16 = 4;
pub const ERRO_BITMAP: u16 = 5;
/// A resposta em si ficou fora dos limites do protocolo (ex.: retângulo de busca em
/// página maior que o teto de coordenadas). Não é erro do PDF nem do pedido.
pub const ERRO_RESPOSTA: u16 = 6;
/// O documento pede senha, ou a senha enviada está errada (o poppler não distingue os dois).
pub const ERRO_SENHA: u16 = protocolo::ERRO_SENHA;

fn responder(sock: &Canal, id: u32, resposta: &Resposta, anexo: Option<&Buffer>) -> io::Result<()> {
    // Uma resposta fora dos limites (página gigante, bitmap acima do teto) não pode
    // derrubar o servidor inteiro: o pedido recebe um Erro e o laço continua. Erro de
    // transporte, esse sim, propaga e encerra.
    let (quadro, anexo) = match protocolo::codificar_resposta(id, resposta) {
        Ok(quadro) => (quadro, anexo),
        Err(_) => {
            let quadro = protocolo::codificar_resposta(
                id,
                &Resposta::Erro {
                    codigo: ERRO_RESPOSTA,
                },
            )
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
            (quadro, None)
        }
    };
    plataforma::enviar(sock, &quadro, anexo)
}

fn erro(sock: &Canal, id: u32, codigo: u16) -> io::Result<()> {
    responder(sock, id, &Resposta::Erro { codigo }, None)
}

/// Retângulo de um achado, dentro da página e com origem no topo-esquerdo (igual ao Cairo e à
/// seleção); `poppler_page_find_text` devolve y com origem na base. `None` se o documento levou o
/// poppler a uma coordenada que não é número: `clamp` entra em pânico com limite NaN (R-65).
fn achado_na_pagina(
    [x1, y1, x2, y2]: [f64; 4],
    largura_pt: f64,
    altura_pt: f64,
) -> Option<RetanguloPt> {
    if [x1, y1, x2, y2].iter().any(|v| v.is_nan()) {
        return None;
    }
    let (topo, base) = (altura_pt - y2, altura_pt - y1);
    let x1 = x1.clamp(0.0, largura_pt);
    let y1 = topo.clamp(0.0, altura_pt);
    Some(RetanguloPt {
        x1,
        y1,
        x2: x2.clamp(x1, largura_pt),
        y2: base.clamp(y1, altura_pt),
    })
}

fn interrompido(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::Interrupted
}

fn bitmap_tile(
    page: &poppler::Page,
    x: i32,
    y: i32,
    largura: i32,
    altura: i32,
    escala: f64,
) -> io::Result<Buffer> {
    let stride = largura * 4;
    let bytes = stride as usize * altura as usize;
    let mem = plataforma::criar_buffer(c"tile", bytes)?;
    let mapeamento = plataforma::mapear_escrita(&mem)?;
    let superficie = cairo::ImageSurface::create_for_data(
        mapeamento,
        cairo::Format::ARgb32,
        largura,
        altura,
        stride,
    )
    .map_err(|e| io::Error::other(e.to_string()))?;
    {
        let contexto =
            cairo::Context::new(&superficie).map_err(|e| io::Error::other(e.to_string()))?;
        contexto.set_source_rgb(1.0, 1.0, 1.0);
        contexto.paint().ok();
        contexto.translate(-f64::from(x), -f64::from(y));
        contexto.scale(escala, escala);
        page.render(&contexto);
    }
    drop(superficie);
    plataforma::finalizar(&mem)?;
    Ok(mem)
}

fn bitmap(page: &poppler::Page, largura: i32, altura: i32, escala: f64) -> io::Result<Buffer> {
    let stride = largura * 4;
    let bytes = stride as usize * altura as usize;
    let mem = plataforma::criar_buffer(c"pagina", bytes)?;
    let mapeamento = plataforma::mapear_escrita(&mem)?;
    let superficie = cairo::ImageSurface::create_for_data(
        mapeamento,
        cairo::Format::ARgb32,
        largura,
        altura,
        stride,
    )
    .map_err(|e| io::Error::other(e.to_string()))?;
    {
        // O contexto precisa morrer antes de selar: F_SEAL_WRITE falha com mapeamento vivo.
        let contexto =
            cairo::Context::new(&superficie).map_err(|e| io::Error::other(e.to_string()))?;
        contexto.set_source_rgb(1.0, 1.0, 1.0);
        contexto.paint().ok();
        contexto.scale(escala, escala);
        page.render(&contexto);
    }
    drop(superficie);
    plataforma::finalizar(&mem)?;
    Ok(mem)
}

fn memfd_texto(bytes: &[u8]) -> io::Result<Buffer> {
    let mem = plataforma::criar_buffer(c"texto", bytes.len())?;
    {
        let mut mapeamento = plataforma::mapear_escrita(&mem)?;
        mapeamento.as_mut()[..bytes.len()].copy_from_slice(bytes);
    }
    plataforma::finalizar(&mem)?;
    Ok(mem)
}

/// Serve pedidos até a GUI fechar o canal ou pedir `Encerrar`. `sock` vem de
/// `plataforma::iniciar`, que já aplicou o confinamento (ou recusou).
pub fn servir(sock: Canal) -> io::Result<()> {
    let mut documento: Option<poppler::Document> = None;
    let mut buf = vec![0u8; CABECALHO_LEN + MAX_MENSAGEM];

    loop {
        let (n, anexo) = match plataforma::receber(&sock, &mut buf) {
            Ok(v) => v,
            Err(e) if interrompido(&e) => continue,
            Err(e) => return Err(e),
        };
        if n == 0 {
            return Ok(()); // a GUI fechou a ponta dela
        }
        let (id, pedido) = protocolo::decodificar_pedido(&buf[..n])
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
        // O quadro pode ter trazido a senha do documento: já decodificado, não fica no buffer.
        zeroize::Zeroize::zeroize(&mut buf[..n]);

        match pedido {
            Pedido::Abrir { senha } => {
                let Some(anexo) = anexo else {
                    erro(&sock, id, ERRO_ABRIR)?;
                    continue;
                };
                // Detector próprio antes do poppler (EP-CPS-24, R-36).
                let (aberto, proprio) = plataforma::abrir(anexo, senha.as_ref());
                // A senha não é mais necessária (o poppler guardou a dele): zerada aqui.
                drop(senha);
                match aberto {
                    Ok(d) => {
                        let paginas = d.n_pages().max(1) as u32;
                        let javascript = proprio.javascript || d.has_javascript();
                        // O poppler só conta a lista de anexos do documento; o detector próprio
                        // acha também o anexo preso a uma anotação (conta como pelo menos um).
                        let anexos = d
                            .n_attachments()
                            .max(u32::from(proprio.anexos))
                            .min(protocolo::MAX_ANEXOS);
                        documento = Some(d);
                        responder(
                            &sock,
                            id,
                            &Resposta::Aberto {
                                paginas,
                                javascript,
                                anexos,
                                midia: proprio.midia,
                            },
                            None,
                        )?;
                    }
                    Err(e) if e.matches(poppler::Error::Encrypted) => erro(&sock, id, ERRO_SENHA)?,
                    Err(e) if e.matches(glib::ConvertError::IllegalSequence) => {
                        erro(&sock, id, protocolo::ERRO_SENHA_NAO_SUPORTADA)?
                    }
                    Err(_) => erro(&sock, id, ERRO_ABRIR)?,
                }
            }
            Pedido::Renderizar { pagina, escala } => {
                let Some(doc) = documento.as_ref() else {
                    erro(&sock, id, ERRO_SEM_DOCUMENTO)?;
                    continue;
                };
                if pagina as i32 >= doc.n_pages() {
                    erro(&sock, id, ERRO_PAGINA)?;
                    continue;
                }
                let Some(page) = doc.page(pagina as i32) else {
                    erro(&sock, id, ERRO_PAGINA)?;
                    continue;
                };
                let (largura_pt, altura_pt) = page.size();
                let (largura, altura) = match dimensoes(largura_pt, altura_pt, escala) {
                    Ok(v) => v,
                    Err(ErroGeometria::Invalida) => {
                        erro(&sock, id, ERRO_GEOMETRIA)?;
                        continue;
                    }
                    Err(ErroGeometria::LadoAcima { .. })
                    | Err(ErroGeometria::BytesAcima { .. }) => {
                        erro(&sock, id, ERRO_GEOMETRIA)?;
                        continue;
                    }
                };
                let mem = match bitmap(&page, largura, altura, escala) {
                    Ok(m) => m,
                    Err(_) => {
                        erro(&sock, id, ERRO_BITMAP)?;
                        continue;
                    }
                };
                responder(
                    &sock,
                    id,
                    &Resposta::Pagina {
                        pagina,
                        largura: largura as u32,
                        altura: altura as u32,
                        stride: (largura * 4) as u32,
                    },
                    Some(&mem),
                )?;
            }
            Pedido::Miniatura { pagina, largura } => {
                let Some(doc) = documento.as_ref() else {
                    erro(&sock, id, ERRO_SEM_DOCUMENTO)?;
                    continue;
                };
                let Some(page) = doc.page(pagina as i32) else {
                    erro(&sock, id, ERRO_PAGINA)?;
                    continue;
                };
                let (largura_pt, altura_pt) = page.size();
                let mut escala = f64::from(largura) / largura_pt;
                // Página muito alta: reduz a escala para a miniatura caber também em altura.
                if altura_pt * escala > f64::from(MAX_MINIATURA_PX) {
                    escala = f64::from(MAX_MINIATURA_PX) / altura_pt;
                }
                let (px, py) = match dimensoes(largura_pt, altura_pt, escala) {
                    Ok(v) => v,
                    Err(_) => {
                        erro(&sock, id, ERRO_GEOMETRIA)?;
                        continue;
                    }
                };
                let mem = match bitmap(&page, px, py, escala) {
                    Ok(m) => m,
                    Err(_) => {
                        erro(&sock, id, ERRO_BITMAP)?;
                        continue;
                    }
                };
                responder(
                    &sock,
                    id,
                    &Resposta::Miniatura {
                        pagina,
                        largura: px as u32,
                        altura: py as u32,
                        stride: (px * 4) as u32,
                    },
                    Some(&mem),
                )?;
            }
            Pedido::Tamanho { pagina, escala } => {
                let Some(doc) = documento.as_ref() else {
                    erro(&sock, id, ERRO_SEM_DOCUMENTO)?;
                    continue;
                };
                let Some(page) = doc.page(pagina as i32) else {
                    erro(&sock, id, ERRO_PAGINA)?;
                    continue;
                };
                let (largura_pt, altura_pt) = page.size();
                let (px, py) = match dimensoes(largura_pt, altura_pt, escala) {
                    Ok(v) => v,
                    Err(_) => {
                        erro(&sock, id, ERRO_GEOMETRIA)?;
                        continue;
                    }
                };
                responder(
                    &sock,
                    id,
                    &Resposta::Tamanho {
                        pagina,
                        largura: px as u32,
                        altura: py as u32,
                    },
                    None,
                )?;
            }
            Pedido::Tile {
                pagina,
                escala,
                x,
                y,
                largura,
                altura,
            } => {
                let Some(doc) = documento.as_ref() else {
                    erro(&sock, id, ERRO_SEM_DOCUMENTO)?;
                    continue;
                };
                let Some(page) = doc.page(pagina as i32) else {
                    erro(&sock, id, ERRO_PAGINA)?;
                    continue;
                };
                let (largura_pt, altura_pt) = page.size();
                let (pagina_largura, pagina_altura) = match dimensoes(largura_pt, altura_pt, escala)
                {
                    Ok(v) => v,
                    Err(_) => {
                        erro(&sock, id, ERRO_GEOMETRIA)?;
                        continue;
                    }
                };
                let x = x.min(pagina_largura as u32);
                let y = y.min(pagina_altura as u32);
                let largura = largura.min((pagina_largura as u32).saturating_sub(x));
                let altura = altura.min((pagina_altura as u32).saturating_sub(y));
                if largura == 0 || altura == 0 {
                    erro(&sock, id, ERRO_GEOMETRIA)?;
                    continue;
                }
                let mem = match bitmap_tile(
                    &page,
                    x as i32,
                    y as i32,
                    largura as i32,
                    altura as i32,
                    escala,
                ) {
                    Ok(m) => m,
                    Err(_) => {
                        erro(&sock, id, ERRO_BITMAP)?;
                        continue;
                    }
                };
                responder(
                    &sock,
                    id,
                    &Resposta::Tile {
                        pagina,
                        x,
                        y,
                        largura,
                        altura,
                        stride: largura * 4,
                        pagina_largura: pagina_largura as u32,
                        pagina_altura: pagina_altura as u32,
                    },
                    Some(&mem),
                )?;
            }
            Pedido::SelecionarTexto {
                pagina,
                x1_pt,
                y1_pt,
                x2_pt,
                y2_pt,
            } => {
                let Some(doc) = documento.as_ref() else {
                    erro(&sock, id, ERRO_SEM_DOCUMENTO)?;
                    continue;
                };
                let Some(page) = doc.page(pagina as i32) else {
                    erro(&sock, id, ERRO_PAGINA)?;
                    continue;
                };
                let (largura_pt, altura_pt) = page.size();
                if !largura_pt.is_finite()
                    || !altura_pt.is_finite()
                    || largura_pt <= 0.0
                    || altura_pt <= 0.0
                {
                    erro(&sock, id, ERRO_GEOMETRIA)?;
                    continue;
                }
                let mut regiao = poppler::Rectangle::new();
                let x1 = x1_pt.clamp(0.0, largura_pt);
                let y1 = y1_pt.clamp(0.0, altura_pt);
                let x2 = x2_pt.clamp(x1, largura_pt);
                let y2 = y2_pt.clamp(y1, altura_pt);
                regiao.set_x1(x1);
                regiao.set_y1(y1);
                regiao.set_x2(x2);
                regiao.set_y2(y2);

                let bruto = page
                    .selected_text(poppler::SelectionStyle::Glyph, &mut regiao)
                    .map(|s| s.to_string())
                    .unwrap_or_default();
                let limite = bruto.floor_char_boundary(MAX_TEXTO_SELECIONADO_BYTES as usize);
                let fatia = &bruto.as_bytes()[..limite];
                if fatia.is_empty() {
                    responder(
                        &sock,
                        id,
                        &Resposta::TextoSelecionado { pagina, tamanho: 0 },
                        None,
                    )?;
                } else {
                    let mem = match memfd_texto(fatia) {
                        Ok(m) => m,
                        Err(_) => {
                            erro(&sock, id, ERRO_BITMAP)?;
                            continue;
                        }
                    };
                    responder(
                        &sock,
                        id,
                        &Resposta::TextoSelecionado {
                            pagina,
                            tamanho: fatia.len() as u32,
                        },
                        Some(&mem),
                    )?;
                }
            }
            Pedido::Buscar { pagina, termo } => {
                let Some(doc) = documento.as_ref() else {
                    erro(&sock, id, ERRO_SEM_DOCUMENTO)?;
                    continue;
                };
                let Some(page) = doc.page(pagina as i32) else {
                    erro(&sock, id, ERRO_PAGINA)?;
                    continue;
                };
                let (largura_pt, altura_pt) = page.size();
                if !largura_pt.is_finite()
                    || !altura_pt.is_finite()
                    || largura_pt <= 0.0
                    || altura_pt <= 0.0
                {
                    erro(&sock, id, ERRO_GEOMETRIA)?;
                    continue;
                }
                let encontrados =
                    page.find_text_with_options(&termo, poppler::FindFlags::IGNORE_DIACRITICS);
                let total = (encontrados.len() as u32).min(protocolo::MAX_PAGINAS);
                let mut retangulos = Vec::with_capacity(encontrados.len().min(MAX_ACHADOS_PAGINA));
                for r in encontrados.into_iter().take(MAX_ACHADOS_PAGINA) {
                    retangulos.extend(achado_na_pagina(
                        [r.x1(), r.y1(), r.x2(), r.y2()],
                        largura_pt,
                        altura_pt,
                    ));
                }
                responder(
                    &sock,
                    id,
                    &Resposta::Achados {
                        pagina,
                        total,
                        retangulos,
                    },
                    None,
                )?;
            }
            Pedido::Encerrar => return Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn resposta_fora_do_teto_vira_erro_e_nao_derruba_o_servidor() {
        let (a, b) = transporte::par().expect("socketpair");
        // Retângulo acima de MAX_LADO_PX: `codificar_resposta` recusa.
        let invalida = Resposta::Achados {
            pagina: 0,
            total: 1,
            retangulos: vec![RetanguloPt {
                x1: 20_000.0,
                y1: 0.0,
                x2: 20_001.0,
                y2: 1.0,
            }],
        };
        responder(&a, 42, &invalida, None).expect("responder não pode falhar");
        let mut buf = vec![0u8; CABECALHO_LEN + MAX_MENSAGEM];
        let (n, fd) = plataforma::receber(&b, &mut buf).expect("receber");
        assert!(fd.is_none());
        let (id, resposta) = protocolo::decodificar_resposta(&buf[..n]).expect("decodificar");
        assert_eq!(id, 42);
        assert_eq!(
            resposta,
            Resposta::Erro {
                codigo: ERRO_RESPOSTA
            }
        );
    }

    #[test]
    fn achado_fica_na_pagina_e_coordenada_invalida_e_descartada() {
        let r = achado_na_pagina([10.0, 20.0, 50.0, 30.0], 200.0, 100.0).expect("válido");
        assert_eq!((r.x1, r.y1, r.x2, r.y2), (10.0, 70.0, 50.0, 80.0));
        let inf = f64::INFINITY;
        let r = achado_na_pagina([-inf, -inf, inf, inf], 200.0, 100.0).expect("infinito é cortado");
        assert_eq!((r.x1, r.y1, r.x2, r.y2), (0.0, 0.0, 200.0, 100.0));
        for i in 0..4 {
            let mut c = [10.0, 20.0, 50.0, 30.0];
            c[i] = f64::NAN;
            assert!(
                achado_na_pagina(c, 200.0, 100.0).is_none(),
                "NaN na posição {i}"
            );
        }
    }

    #[test]
    fn so_eintr_e_tratado_como_interrupcao() {
        let intr = io::Error::from(io::ErrorKind::Interrupted);
        let outro = io::Error::from(io::ErrorKind::ConnectionReset);
        assert!(interrompido(&intr));
        assert!(!interrompido(&outro));
    }
}
