//! Conversão de tamanho em pontos para pixels, com os tetos do protocolo.

use protocolo::{MAX_BITMAP_BYTES, MAX_LADO_PX};

#[derive(Debug, PartialEq, Eq)]
pub enum ErroGeometria {
    Invalida,
    LadoAcima { px: i64, py: i64 },
    BytesAcima { bytes: u64 },
}

pub fn dimensoes(
    largura_pt: f64,
    altura_pt: f64,
    escala: f64,
) -> Result<(i32, i32), ErroGeometria> {
    if !(largura_pt.is_finite() && altura_pt.is_finite() && escala.is_finite()) {
        return Err(ErroGeometria::Invalida);
    }
    if largura_pt <= 0.0 || altura_pt <= 0.0 || escala <= 0.0 {
        return Err(ErroGeometria::Invalida);
    }
    let px = (largura_pt * escala).ceil();
    let py = (altura_pt * escala).ceil();
    if px > f64::from(MAX_LADO_PX) || py > f64::from(MAX_LADO_PX) {
        return Err(ErroGeometria::LadoAcima {
            px: px as i64,
            py: py as i64,
        });
    }
    let bytes = px as u64 * py as u64 * 4;
    if bytes > MAX_BITMAP_BYTES {
        return Err(ErroGeometria::BytesAcima { bytes });
    }
    Ok((px as i32, py as i32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geometria_normal() {
        assert_eq!(dimensoes(612.0, 792.0, 1.0), Ok((612, 792)));
        assert_eq!(dimensoes(612.0, 792.0, 1.5), Ok((918, 1188)));
    }

    #[test]
    fn arredonda_para_cima() {
        assert_eq!(dimensoes(612.4, 792.1, 1.0), Ok((613, 793)));
    }

    #[test]
    fn rejeita_nao_finito_e_nao_positivo() {
        assert_eq!(
            dimensoes(f64::NAN, 792.0, 1.0),
            Err(ErroGeometria::Invalida)
        );
        assert_eq!(
            dimensoes(612.0, f64::INFINITY, 1.0),
            Err(ErroGeometria::Invalida)
        );
        assert_eq!(
            dimensoes(612.0, 792.0, f64::NAN),
            Err(ErroGeometria::Invalida)
        );
        assert_eq!(dimensoes(0.0, 792.0, 1.0), Err(ErroGeometria::Invalida));
        assert_eq!(dimensoes(612.0, -1.0, 1.0), Err(ErroGeometria::Invalida));
        assert_eq!(dimensoes(612.0, 792.0, 0.0), Err(ErroGeometria::Invalida));
    }

    #[test]
    fn limite_de_lado_e_inclusivo_nos_dois_eixos() {
        let max = f64::from(MAX_LADO_PX);
        assert_eq!(dimensoes(max, 1.0, 1.0), Ok((MAX_LADO_PX as i32, 1)));
        assert_eq!(dimensoes(1.0, max, 1.0), Ok((1, MAX_LADO_PX as i32)));
        // A largura dentro do teto não pode esconder a altura acima dele.
        assert!(matches!(
            dimensoes(1.0, max + 1.0, 1.0),
            Err(ErroGeometria::LadoAcima { .. })
        ));
        assert!(matches!(
            dimensoes(max + 1.0, 1.0, 1.0),
            Err(ErroGeometria::LadoAcima { .. })
        ));
    }

    #[test]
    fn limite_de_bytes_e_inclusivo() {
        // 8192x8192 ARGB32 = exatamente 256 MiB.
        assert_eq!(dimensoes(8192.0, 8192.0, 1.0), Ok((8192, 8192)));
        assert!(matches!(
            dimensoes(8192.0, 8192.0, 1.0001),
            Err(ErroGeometria::BytesAcima { .. })
        ));
    }
}
