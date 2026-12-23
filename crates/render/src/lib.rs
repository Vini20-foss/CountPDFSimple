//! Superfície de fuzz do renderizador: abre bytes e renderiza a primeira página.
//!
//! Não é usada pelo binário em produção; existe para o alvo libFuzzer exercitar o
//! caminho de parsing/rasterização em processo, com limites de tamanho para não
//! transformar cada entrada em uma bomba de memória.

#![deny(unsafe_op_in_unsafe_fn)]

pub mod javascript;

/// Abre `dados` como PDF e renderiza a primeira página numa superfície pequena.
///
/// Qualquer falha de parsing/geometria é erro normal (retorna sem pânico); o alvo
/// de fuzz existe para encontrar pânico, aborto ou corrupção.
pub fn fuzz_render(dados: &[u8]) {
    let bytes = glib::Bytes::from(dados);
    let Ok(doc) = poppler::Document::from_bytes(&bytes, None) else {
        return;
    };
    if doc.n_pages() <= 0 {
        return;
    }
    let Some(page) = doc.page(0) else {
        return;
    };
    let (largura_pt, altura_pt) = page.size();
    if !largura_pt.is_finite() || !altura_pt.is_finite() {
        return;
    }
    if largura_pt <= 0.0 || altura_pt <= 0.0 || largura_pt > 10_000.0 || altura_pt > 10_000.0 {
        return;
    }
    // Escala baixa e teto de lado: mantém cada entrada barata.
    let escala = 0.25;
    let largura = ((largura_pt * escala).ceil() as i32).clamp(1, 2048);
    let altura = ((altura_pt * escala).ceil() as i32).clamp(1, 2048);
    let Ok(superficie) = cairo::ImageSurface::create(cairo::Format::ARgb32, largura, altura) else {
        return;
    };
    let Ok(contexto) = cairo::Context::new(&superficie) else {
        return;
    };
    contexto.set_source_rgb(1.0, 1.0, 1.0);
    contexto.paint().ok();
    contexto.scale(escala, escala);
    page.render(&contexto);
}

#[cfg(test)]
mod tests {
    use super::*;

    const PDF: &[u8] = b"%PDF-1.4\n\
1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n\
2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n\
3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]>>endobj\n\
trailer<</Root 1 0 R/Size 4>>\n%%EOF\n";

    #[test]
    fn renderiza_pdf_minimo_sem_panico() {
        fuzz_render(PDF);
    }

    #[test]
    fn bytes_arbitrarios_nao_entram_em_panico() {
        fuzz_render(b"nao e um pdf");
        fuzz_render(&[]);
        let mut aleatorio = vec![0u8; 4096];
        for (i, byte) in aleatorio.iter_mut().enumerate() {
            *byte = (i.wrapping_mul(2_654_435_761) % 251) as u8;
        }
        fuzz_render(&aleatorio);
    }
}
