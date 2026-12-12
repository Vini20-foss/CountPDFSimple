//! Modo protocolo do renderizador: serve um documento por um socket já aberto.
//!
//! Fase 2: **sem confinamento** — o Landlock/seccomp entra na fase 3, antes de qualquer
//! PDF de origem externa. O socket chega como fd 3, e o PDF chega por `SCM_RIGHTS`.

use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, IntoRawFd, OwnedFd};

use protocolo::{
    CABECALHO_LEN, MAX_ACHADOS_PAGINA, MAX_MENSAGEM, MAX_MINIATURA_PX, MAX_TEXTO_SELECIONADO_BYTES,
    Pedido, Resposta, RetanguloPt,
};
use transporte::{Memfd, enviar, receber};

use crate::geometria::{ErroGeometria, dimensoes};

pub const ERRO_ABRIR: u16 = 1;
pub const ERRO_SEM_DOCUMENTO: u16 = 2;
pub const ERRO_PAGINA: u16 = 3;
pub const ERRO_GEOMETRIA: u16 = 4;
pub const ERRO_BITMAP: u16 = 5;
/// A resposta em si ficou fora dos limites do protocolo (ex.: retângulo de busca em
/// página maior que o teto de coordenadas). Não é erro do PDF nem do pedido.
pub const ERRO_RESPOSTA: u16 = 6;

fn responder(
    sock: &OwnedFd,
    id: u32,
    resposta: &Resposta,
    anexo: Option<BorrowedFd<'_>>,
) -> io::Result<()> {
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
    enviar(sock, &quadro, anexo)
}

fn erro(sock: &OwnedFd, id: u32, codigo: u16) -> io::Result<()> {
    responder(sock, id, &Resposta::Erro { codigo }, None)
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
) -> io::Result<Memfd> {
    let stride = largura * 4;
    let bytes = stride as usize * altura as usize;
    let mem = Memfd::criar(c"tile", bytes)?;
    let mapeamento = mem.mapear_para_escrita()?;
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
    mem.selar()?;
    Ok(mem)
}

fn bitmap(page: &poppler::Page, largura: i32, altura: i32, escala: f64) -> io::Result<Memfd> {
    let stride = largura * 4;
    let bytes = stride as usize * altura as usize;
    let mem = Memfd::criar(c"pagina", bytes)?;
    let mapeamento = mem.mapear_para_escrita()?;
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
    mem.selar()?;
    Ok(mem)
}

fn memfd_texto(bytes: &[u8]) -> io::Result<Memfd> {
    let mem = Memfd::criar(c"texto", bytes.len())?;
    {
        let mut mapeamento = mem.mapear_para_escrita()?;
        let destino = mapeamento
            .as_mut_slice()
            .ok_or_else(|| io::Error::other("mapeamento de texto sem escrita"))?;
        destino.copy_from_slice(bytes);
    }
    mem.selar()?;
    Ok(mem)
}

/// Teto do arquivo examinado pelo detector (o mesmo limite de documento da GUI).
const MAX_ARQUIVO_JS: u64 = 512 * 1024 * 1024;

/// Mapeia o documento somente leitura e procura JavaScript com o detector próprio
/// (`render::javascript`). Roda já confinado; usa só `fstat`, `mmap` e `munmap`, que estão na
/// allowlist do seccomp. Qualquer falha devolve `false` e o resultado do poppler continua valendo.
fn javascript_no_arquivo(fd: BorrowedFd<'_>) -> bool {
    let mut st = std::mem::MaybeUninit::<libc::stat>::uninit();
    // SAFETY: fd válido emprestado; `st` é um buffer do tamanho de `stat`.
    if unsafe { libc::fstat(fd.as_raw_fd(), st.as_mut_ptr()) } != 0 {
        return false;
    }
    // SAFETY: fstat retornou 0, então preencheu `st`.
    let tamanho = unsafe { st.assume_init() }.st_size;
    let Ok(tamanho) = u64::try_from(tamanho) else {
        return false;
    };
    if tamanho == 0 || tamanho > MAX_ARQUIVO_JS {
        return false;
    }
    let tamanho = tamanho as usize;
    // SAFETY: mapeamento novo, privado e só de leitura; o endereço é escolhido pelo kernel.
    let base = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            tamanho,
            libc::PROT_READ,
            libc::MAP_PRIVATE,
            fd.as_raw_fd(),
            0,
        )
    };
    if base == libc::MAP_FAILED {
        return false;
    }
    // SAFETY: `base` aponta para `tamanho` bytes legíveis até o munmap abaixo, e nada mais
    // escreve no mapeamento privado. (Se outro processo truncar o arquivo durante a leitura, o
    // acesso gera SIGBUS e o renderizador morre: falha fechada, a GUI mostra erro.)
    let bytes = unsafe { std::slice::from_raw_parts(base.cast::<u8>(), tamanho) };
    let achou = render::javascript::contem_javascript(bytes);
    // SAFETY: desfaz exatamente o mapeamento criado acima; `bytes` não é usado depois.
    unsafe { libc::munmap(base, tamanho) };
    achou
}

pub fn servir(fd: i32) -> io::Result<()> {
    // Confinamento **antes** de qualquer byte do PDF ser interpretado. Falha aqui encerra
    // o renderizador: o modo socket nunca roda sem Landlock/seccomp.
    if let Err(e) = confinamento::aplicar() {
        return Err(io::Error::other(format!("confinamento: {e}")));
    }
    // SAFETY: o fd chegou do processo pai por contrato (posição 3) e passa a ser nosso;
    // o pai não o usa mais depois do exec.
    let sock = unsafe { OwnedFd::from_raw_fd(fd) };
    let mut documento: Option<poppler::Document> = None;
    let mut buf = vec![0u8; CABECALHO_LEN + MAX_MENSAGEM];

    loop {
        let (n, anexo) = match receber(&sock, &mut buf) {
            Ok(v) => v,
            Err(e) if interrompido(&e) => continue,
            Err(e) => return Err(e),
        };
        if n == 0 {
            return Ok(()); // a GUI fechou a ponta dela
        }
        let (id, pedido) = protocolo::decodificar_pedido(&buf[..n])
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;

        match pedido {
            Pedido::Abrir { senha } => {
                let Some(anexo) = anexo else {
                    erro(&sock, id, ERRO_ABRIR)?;
                    continue;
                };
                // Detector próprio antes de o poppler assumir o fd (EP-CPS-24, R-36).
                let js_proprio = javascript_no_arquivo(anexo.as_fd());
                // SAFETY: o fd veio por SCM_RIGHTS e é nosso; o poppler assume a posse.
                let raw = anexo.into_raw_fd();
                match poppler::Document::from_fd(raw, senha.as_deref()) {
                    Ok(d) => {
                        let paginas = d.n_pages().max(1) as u32;
                        let javascript = js_proprio || d.has_javascript();
                        let anexos = d.n_attachments();
                        documento = Some(d);
                        responder(
                            &sock,
                            id,
                            &Resposta::Aberto {
                                paginas,
                                javascript,
                                anexos,
                            },
                            None,
                        )?;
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
                    Some(mem.fd()),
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
                    Some(mem.fd()),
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
                    Some(mem.fd()),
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
                        Some(mem.fd()),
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
                    // poppler_page_find_text devolve y com origem na base da página;
                    // convertemos para origem no topo-esquerdo (igual ao Cairo e à seleção).
                    let x1 = r.x1().clamp(0.0, largura_pt);
                    let x2 = r.x2().clamp(x1, largura_pt);
                    let y1 = (altura_pt - r.y2()).clamp(0.0, altura_pt);
                    let y2 = (altura_pt - r.y1()).clamp(y1, altura_pt);
                    retangulos.push(RetanguloPt { x1, y1, x2, y2 });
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
        let (n, fd) = receber(&b, &mut buf).expect("receber");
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
    fn so_eintr_e_tratado_como_interrupcao() {
        let intr = io::Error::from(io::ErrorKind::Interrupted);
        let outro = io::Error::from(io::ErrorKind::ConnectionReset);
        assert!(interrompido(&intr));
        assert!(!interrompido(&outro));
    }
}
