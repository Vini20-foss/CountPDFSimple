//! Textos do aviso de conteúdo ativo (JavaScript, anexos, vídeo/áudio).
//!
//! O leitor nunca executa, abre, salva nem reproduz nada disso. O aviso diz isso com educação e
//! **não** sugere abrir o conteúdo em outro programa: um anexo `.cmd` ou um vídeo feito para
//! explorar um tocador são exatamente o que um PDF malicioso quer que a pessoa abra fora daqui.

use crate::idioma::t;

/// `(faixa, explicação)`: a frase curta da faixa e o texto do "Saiba mais". `None` se não há
/// nada a avisar.
pub fn avisos(javascript: bool, anexos: bool, midia: bool) -> Option<(String, String)> {
    if !(javascript || anexos || midia) {
        return None;
    }
    // Frases inteiras para cada caso: juntar pedaços ("x e y") não funciona em outras línguas.
    let base = match (anexos, midia) {
        (true, true) => Some(t(
            "Este documento contém arquivos anexados e vídeo ou áudio. Por segurança, esse \
             recurso não está disponível no momento.",
        )),
        (true, false) => Some(t(
            "Este documento contém arquivos anexados. Por segurança, esse recurso não está \
             disponível no momento.",
        )),
        (false, true) => Some(t(
            "Este documento contém vídeo ou áudio. Por segurança, esse recurso não está \
             disponível no momento.",
        )),
        (false, false) => None,
    };
    let faixa = match base {
        None => t("O JavaScript deste documento foi desativado, por segurança.").to_string(),
        Some(b) if javascript => format!("{b} {}", t("O JavaScript também foi desativado.")),
        Some(b) => b.to_string(),
    };

    let mut detalhe = String::from(t(
        "Pedimos desculpas pelo incômodo. Para proteger você e o seu computador, o \
         CountPDFSimple não abre, não salva e não reproduz conteúdo embutido em documentos PDF \
         no momento.",
    ));
    detalhe.push('\n');
    if anexos {
        detalhe.push_str("\n• ");
        detalhe.push_str(t(
            "Arquivos anexados podem esconder programas ou scripts (por exemplo .exe, .cmd, \
             .vbs ou .ps1) com nome de documento.",
        ));
    }
    if midia {
        detalhe.push_str("\n• ");
        detalhe.push_str(t(
            "Vídeo e áudio embutidos são um caminho conhecido para explorar falhas de \
             tocadores de mídia.",
        ));
    }
    if javascript {
        detalhe.push_str("\n• ");
        detalhe.push_str(t(
            "O JavaScript do documento nunca é executado por este leitor.",
        ));
    }
    detalhe.push_str("\n\n");
    detalhe.push_str(t(
        "O texto e as imagens das páginas continuam disponíveis normalmente. Se você não \
         tem certeza da origem deste arquivo, recomendamos não abri-lo em outros programas.",
    ));
    Some((faixa, detalhe))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sem_conteudo_ativo_nao_ha_aviso() {
        assert!(avisos(false, false, false).is_none());
    }

    #[test]
    fn cada_combinacao_diz_o_que_foi_achado_e_so_isso() {
        for js in [false, true] {
            for anexos in [false, true] {
                for midia in [false, true] {
                    let Some((faixa, detalhe)) = avisos(js, anexos, midia) else {
                        assert!(!(js || anexos || midia));
                        continue;
                    };
                    assert_eq!(faixa.contains("anexados"), anexos, "{faixa}");
                    assert_eq!(faixa.contains("vídeo"), midia, "{faixa}");
                    assert_eq!(faixa.contains("JavaScript"), js, "{faixa}");
                    assert_eq!(detalhe.contains(".cmd"), anexos);
                    assert_eq!(detalhe.contains("tocadores"), midia);
                    assert!(detalhe.starts_with("Pedimos desculpas"));
                }
            }
        }
    }

    #[test]
    fn nunca_sugere_abrir_em_outro_programa() {
        let (faixa, detalhe) = avisos(true, true, true).unwrap();
        let tudo = format!("{faixa} {detalhe}").to_lowercase();
        for tentacao in [
            "salve o",
            "salvar como",
            "abra em",
            "abra com",
            "extraia",
            "baixe",
        ] {
            assert!(!tudo.contains(tentacao), "{tentacao}");
        }
        assert!(tudo.contains("recomendamos não abri-lo em outros programas"));
    }
}
