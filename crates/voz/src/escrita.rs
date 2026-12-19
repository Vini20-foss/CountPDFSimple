//! Idioma de cada trecho pela escrita Unicode (plano, seção 3.5).
//!
//! Escritas próprias decidem sozinhas: cirílico → russo, árabe → árabe, devanágari → hindi,
//! hangul → coreano, kana → japonês. Ideogramas sem kana são chinês, a menos que a interface
//! esteja em japonês. Escrita latina não separa português, inglês e espanhol: vale o idioma
//! latino padrão (o da interface, ou o escolhido em "Idioma da leitura").

use crate::protocolo::Idioma;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Escrita {
    Latina,
    Cirilica,
    Arabe,
    Devanagari,
    Hangul,
    Kana,
    Han,
}

fn escrita(c: char) -> Option<Escrita> {
    let u = c as u32;
    Some(match u {
        0x41..=0x5A | 0x61..=0x7A | 0xC0..=0x24F | 0x1E00..=0x1EFF => Escrita::Latina,
        0x400..=0x52F | 0x1C80..=0x1C8F | 0x2DE0..=0x2DFF | 0xA640..=0xA69F => Escrita::Cirilica,
        0x600..=0x6FF | 0x750..=0x77F | 0x8A0..=0x8FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF => {
            Escrita::Arabe
        }
        0x900..=0x97F | 0xA8E0..=0xA8FF => Escrita::Devanagari,
        0x1100..=0x11FF | 0x3130..=0x318F | 0xA960..=0xA97F | 0xAC00..=0xD7AF => Escrita::Hangul,
        0x3040..=0x30FF | 0x31F0..=0x31FF | 0xFF66..=0xFF9F => Escrita::Kana,
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x2FA1F => Escrita::Han,
        _ => return None,
    })
}

/// Idioma do trecho. `latino` é o padrão para escrita latina (ou sem letras); `interface_ja`
/// faz ideogramas sem kana serem lidos em japonês.
pub fn idioma_do_trecho(texto: &str, latino: Idioma, interface_ja: bool) -> Idioma {
    let mut contagem = [0usize; 7];
    for c in texto.chars() {
        if let Some(e) = escrita(c) {
            contagem[e as usize] += 1;
        }
    }
    let [latina, cirilica, arabe, devanagari, hangul, kana, han] = contagem;
    // Japonês mistura kana e ideogramas: qualquer kana decide.
    if kana > 0 && kana + han >= latina {
        return Idioma::Ja;
    }
    let candidatos = [
        (cirilica, Idioma::Ru),
        (arabe, Idioma::Ar),
        (devanagari, Idioma::Hi),
        (hangul, Idioma::Ko),
        (han, if interface_ja { Idioma::Ja } else { Idioma::Zh }),
    ];
    let (n, idioma) = candidatos
        .into_iter()
        .max_by_key(|(n, _)| *n)
        .unwrap_or((0, latino));
    if n > 0 && n >= latina { idioma } else { latino }
}

/// Idioma latino padrão a partir do código da interface (BCP 47): pt, en ou es; outro → pt.
pub fn latino_da_interface(codigo: &str) -> Idioma {
    let base = codigo.split(['-', '_']).next().unwrap_or("");
    match base {
        "en" => Idioma::En,
        "es" => Idioma::Es,
        _ => Idioma::Pt,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cada_escrita_vai_para_o_seu_idioma() {
        let casos = [
            ("Olá, mundo", Idioma::Pt),
            ("Привет, мир", Idioma::Ru),
            ("مرحبا بالعالم", Idioma::Ar),
            ("नमस्ते दुनिया", Idioma::Hi),
            ("안녕하세요", Idioma::Ko),
            ("こんにちは世界", Idioma::Ja),
            ("你好世界", Idioma::Zh),
        ];
        for (t, esperado) in casos {
            assert_eq!(idioma_do_trecho(t, Idioma::Pt, false), esperado, "{t}");
        }
    }

    #[test]
    fn latino_e_sem_letras_usam_o_padrao() {
        assert_eq!(
            idioma_do_trecho("Hello world", Idioma::En, false),
            Idioma::En
        );
        assert_eq!(idioma_do_trecho("Hola", Idioma::Es, false), Idioma::Es);
        assert_eq!(idioma_do_trecho("123 — 456", Idioma::Pt, false), Idioma::Pt);
    }

    #[test]
    fn maioria_decide_quando_mistura() {
        assert_eq!(
            idioma_do_trecho("Texto em português com uma palavra мир", Idioma::Pt, false),
            Idioma::Pt
        );
        assert_eq!(
            idioma_do_trecho("Это длинный русский текст с word", Idioma::Pt, false),
            Idioma::Ru
        );
    }

    #[test]
    fn ideogramas_sem_kana_seguem_a_interface_japonesa() {
        assert_eq!(idioma_do_trecho("日本語", Idioma::Pt, true), Idioma::Ja);
        assert_eq!(idioma_do_trecho("日本語", Idioma::Pt, false), Idioma::Zh);
    }

    #[test]
    fn interface_define_o_latino() {
        assert_eq!(latino_da_interface("en"), Idioma::En);
        assert_eq!(latino_da_interface("es"), Idioma::Es);
        assert_eq!(latino_da_interface("pt-BR"), Idioma::Pt);
        assert_eq!(latino_da_interface("ru"), Idioma::Pt);
    }
}
