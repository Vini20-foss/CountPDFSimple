//! Validação do bitmap recebido do renderizador.
//!
//! O renderizador pode estar comprometido: nada é exibido sem conferir dimensões, stride e
//! tamanho real do buffer. No Linux também os selos do memfd; no Windows, que não tem selos, a
//! seção é copiada antes de usar (`plataforma.rs`).

use protocolo::{MAX_BITMAP_BYTES, MAX_LADO_PX, MAX_TEXTO_SELECIONADO_BYTES};
#[cfg(target_os = "linux")]
use transporte::SELOS_BITMAP;

#[derive(Debug, PartialEq, Eq)]
pub enum ErroPagina {
    Dimensao,
    Stride,
    Tamanho,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Selos,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ErroTexto {
    Tamanho,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Selos,
    Utf8,
}

/// Tamanho declarado de um texto selecionado: não vazio e dentro do teto.
pub fn validar_texto_declarado(declarado: u32) -> Result<(), ErroTexto> {
    if declarado == 0 || declarado > MAX_TEXTO_SELECIONADO_BYTES {
        return Err(ErroTexto::Tamanho);
    }
    Ok(())
}

/// Confere o descritor `memfd` de um texto selecionado antes de mapear.
#[cfg(target_os = "linux")]
pub fn validar_texto_memfd(declarado: u32, selos: i32, tamanho_real: u64) -> Result<(), ErroTexto> {
    validar_texto_declarado(declarado)?;
    if tamanho_real != u64::from(declarado) {
        return Err(ErroTexto::Tamanho);
    }
    if selos & SELOS_BITMAP != SELOS_BITMAP {
        return Err(ErroTexto::Selos);
    }
    Ok(())
}

/// Valida UTF-8 e remove caracteres de controle (exceto `\n`, `\r`, `\t`) e overrides
/// bidirecionais antes de expor o texto do PDF à área de transferência.
pub fn higienizar_texto_copiado(bytes: &[u8]) -> Result<String, ErroTexto> {
    let bruto = std::str::from_utf8(bytes).map_err(|_| ErroTexto::Utf8)?;
    let limpo: String = bruto
        .chars()
        .filter(|&c| {
            let bidi = matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
            !bidi && (!c.is_control() || matches!(c, '\n' | '\r' | '\t'))
        })
        .collect();
    Ok(limpo)
}

/// Bytes que um bitmap com esta geometria declarada ocupa, se a geometria for aceitável.
pub fn bytes_esperados(largura: u32, altura: u32, stride: u32) -> Result<u64, ErroPagina> {
    if largura == 0 || altura == 0 || largura > MAX_LADO_PX || altura > MAX_LADO_PX {
        return Err(ErroPagina::Dimensao);
    }
    if stride != largura * 4 {
        return Err(ErroPagina::Stride);
    }
    let esperado = u64::from(stride) * u64::from(altura);
    if esperado > MAX_BITMAP_BYTES {
        return Err(ErroPagina::Tamanho);
    }
    Ok(esperado)
}

/// Confere a mensagem `Pagina` contra o descritor recebido antes de mapear.
///
/// `tamanho` é o tamanho real do memfd (`fstat`), não o declarado na mensagem.
#[cfg(target_os = "linux")]
pub fn validar_bitmap(
    largura: u32,
    altura: u32,
    stride: u32,
    selos: i32,
    tamanho: u64,
) -> Result<(), ErroPagina> {
    if tamanho != bytes_esperados(largura, altura, stride)? {
        return Err(ErroPagina::Tamanho);
    }
    if selos & SELOS_BITMAP != SELOS_BITMAP {
        return Err(ErroPagina::Selos);
    }
    Ok(())
}

#[cfg(test)]
mod tests_portaveis {
    use super::*;

    #[test]
    fn geometria_declarada_da_o_tamanho_esperado() {
        assert_eq!(bytes_esperados(200, 100, 800), Ok(80_000));
        assert_eq!(bytes_esperados(0, 100, 0), Err(ErroPagina::Dimensao));
        assert_eq!(bytes_esperados(200, 100, 804), Err(ErroPagina::Stride));
        // 8192x8192 ARGB32 = exatamente 256 MiB; uma linha a mais passa do teto.
        assert_eq!(bytes_esperados(8192, 8192, 8192 * 4), Ok(268_435_456));
        assert_eq!(
            bytes_esperados(8192, 8193, 8192 * 4),
            Err(ErroPagina::Tamanho)
        );
    }

    #[test]
    fn texto_declarado_vazio_ou_acima_do_teto_e_recusado() {
        assert_eq!(validar_texto_declarado(1), Ok(()));
        assert_eq!(validar_texto_declarado(0), Err(ErroTexto::Tamanho));
        assert_eq!(
            validar_texto_declarado(MAX_TEXTO_SELECIONADO_BYTES + 1),
            Err(ErroTexto::Tamanho)
        );
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn pagina_valida_passa() {
        assert_eq!(validar_bitmap(200, 100, 800, SELOS_BITMAP, 80_000), Ok(()));
    }

    #[test]
    fn dimensoes_invalidas() {
        assert_eq!(
            validar_bitmap(0, 100, 0, SELOS_BITMAP, 0),
            Err(ErroPagina::Dimensao)
        );
        assert_eq!(
            validar_bitmap(200, 0, 800, SELOS_BITMAP, 0),
            Err(ErroPagina::Dimensao)
        );
        assert_eq!(
            validar_bitmap(MAX_LADO_PX + 1, 1, (MAX_LADO_PX + 1) * 4, SELOS_BITMAP, 1),
            Err(ErroPagina::Dimensao)
        );
    }

    #[test]
    fn stride_precisa_casar_com_a_largura() {
        assert_eq!(
            validar_bitmap(200, 100, 804, SELOS_BITMAP, 80_400),
            Err(ErroPagina::Stride)
        );
        assert_eq!(
            validar_bitmap(200, 100, 0, SELOS_BITMAP, 0),
            Err(ErroPagina::Stride)
        );
    }

    #[test]
    fn tamanho_precisa_casar_com_stride_vezes_altura() {
        // um byte a menos, um a mais
        assert_eq!(
            validar_bitmap(200, 100, 800, SELOS_BITMAP, 79_999),
            Err(ErroPagina::Tamanho)
        );
        assert_eq!(
            validar_bitmap(200, 100, 800, SELOS_BITMAP, 80_001),
            Err(ErroPagina::Tamanho)
        );
    }

    #[test]
    fn teto_de_bytes_e_inclusivo() {
        // 8192x8192 ARGB32 = exatamente 256 MiB
        assert_eq!(
            validar_bitmap(8192, 8192, 8192 * 4, SELOS_BITMAP, 268_435_456),
            Ok(())
        );
        assert_eq!(
            validar_bitmap(8192, 8193, 8192 * 4, SELOS_BITMAP, 268_467_456),
            Err(ErroPagina::Tamanho)
        );
    }

    #[test]
    fn selos_ausentes_ou_incompletos_sao_recusados() {
        assert_eq!(
            validar_bitmap(200, 100, 800, 0, 80_000),
            Err(ErroPagina::Selos)
        );
        assert_eq!(
            validar_bitmap(200, 100, 800, SELOS_BITMAP & !libc::F_SEAL_WRITE, 80_000),
            Err(ErroPagina::Selos)
        );
    }

    #[test]
    fn texto_memfd_valida_tamanho_e_selos() {
        assert_eq!(validar_texto_memfd(32, SELOS_BITMAP, 32), Ok(()));
        assert_eq!(
            validar_texto_memfd(0, SELOS_BITMAP, 0),
            Err(ErroTexto::Tamanho)
        );
        assert_eq!(
            validar_texto_memfd(32, SELOS_BITMAP, 31),
            Err(ErroTexto::Tamanho)
        );
        assert_eq!(
            validar_texto_memfd(
                MAX_TEXTO_SELECIONADO_BYTES + 1,
                SELOS_BITMAP,
                u64::from(MAX_TEXTO_SELECIONADO_BYTES) + 1
            ),
            Err(ErroTexto::Tamanho)
        );
        assert_eq!(validar_texto_memfd(32, 0, 32), Err(ErroTexto::Selos));
    }

    #[test]
    fn higieniza_controle_ansi_e_bidi_do_texto_copiado() {
        let entrada = "Olá\x1b[31m mundo\0\u{202E}!\nLinha\t2";
        assert_eq!(
            higienizar_texto_copiado(entrada.as_bytes()),
            Ok("Olá[31m mundo!\nLinha\t2".to_string())
        );
        assert_eq!(
            higienizar_texto_copiado(&[0xff, 0xfe]),
            Err(ErroTexto::Utf8)
        );
    }
}
