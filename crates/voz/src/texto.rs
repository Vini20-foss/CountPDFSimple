//! Preparo do texto na GUI: tira o que o protocolo recusa e corta em trechos que cabem num
//! pedido, preferindo fim de frase.

use crate::protocolo::MAX_TEXTO;

/// Troca caracteres de controle (menos quebra de linha) por espaço e junta espaços repetidos.
/// O resultado sempre passa em [`crate::protocolo::texto_aceitavel`], se não for vazio.
pub fn limpar(texto: &str) -> String {
    let mut saida = String::with_capacity(texto.len());
    let mut espaco = false;
    for c in texto.chars() {
        let c = if c == '\n' {
            '\n'
        } else if c.is_control() || c.is_whitespace() {
            ' '
        } else {
            c
        };
        if c == ' ' {
            if !espaco && !saida.is_empty() {
                saida.push(' ');
            }
            espaco = true;
        } else {
            if c == '\n' && saida.ends_with(' ') {
                saida.pop();
            }
            saida.push(c);
            espaco = c == '\n';
        }
    }
    while saida.ends_with([' ', '\n']) {
        saida.pop();
    }
    saida
}

/// Corta `texto` (já limpo) em trechos de até `max` bytes. Corta depois de `.`, `!`, `?`, `;`,
/// `。`, `！`, `？`, `।` ou quebra de linha; sem isso, depois de espaço; sem isso, onde couber
/// (sempre em fronteira de caractere). Trechos só de espaço são descartados.
pub fn trechos(texto: &str, max: usize) -> Vec<String> {
    let max = max.clamp(4, MAX_TEXTO);
    let mut saida = Vec::new();
    let mut resto = texto;
    while !resto.is_empty() {
        if resto.len() <= max {
            empurrar(&mut saida, resto);
            break;
        }
        let mut limite = max;
        while !resto.is_char_boundary(limite) {
            limite -= 1;
        }
        let janela = &resto[..limite];
        let corte = ultimo_fim_de_frase(janela)
            .or_else(|| janela.rfind(' ').map(|i| i + 1))
            .filter(|&i| i > 0)
            .unwrap_or(limite);
        empurrar(&mut saida, &resto[..corte]);
        resto = &resto[corte..];
    }
    saida
}

/// Frases de `texto` (já limpo): corta depois de cada fim de frase; frase maior que `max`
/// é dividida como em [`trechos`].
pub fn frases(texto: &str, max: usize) -> Vec<String> {
    let mut saida = Vec::new();
    let mut inicio = 0;
    for (i, c) in texto.char_indices() {
        if eh_fim_de_frase(c) {
            let fim = i + c.len_utf8();
            saida.extend(trechos(&texto[inicio..fim], max));
            inicio = fim;
        }
    }
    saida.extend(trechos(&texto[inicio..], max));
    saida
}

fn eh_fim_de_frase(c: char) -> bool {
    matches!(c, '.' | '!' | '?' | ';' | '\n' | '。' | '！' | '？' | '।')
}

fn ultimo_fim_de_frase(janela: &str) -> Option<usize> {
    janela
        .char_indices()
        .rev()
        .find(|(_, c)| eh_fim_de_frase(*c))
        .map(|(i, c)| i + c.len_utf8())
}

fn empurrar(saida: &mut Vec<String>, trecho: &str) {
    let t = trecho.trim();
    if !t.is_empty() {
        saida.push(t.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocolo::texto_aceitavel;

    #[test]
    fn limpar_tira_controles_e_espacos_repetidos() {
        assert_eq!(limpar("  a\u{0}b\t\tc\r\n\n d  "), "a b c\n\nd");
        assert_eq!(limpar("\u{1b}[31mvermelho"), "[31mvermelho");
        assert_eq!(limpar(" \n\t "), "");
    }

    #[test]
    fn trechos_respeitam_o_tamanho_e_preferem_fim_de_frase() {
        let t = "Primeira frase. Segunda frase bem maior que a primeira! Terceira?";
        let v = trechos(t, 40);
        assert_eq!(
            v,
            [
                "Primeira frase.",
                "Segunda frase bem maior que a primeira!",
                "Terceira?"
            ]
        );
        for x in &v {
            assert!(x.len() <= 40);
        }
    }

    #[test]
    fn trechos_sem_pontuacao_cortam_no_espaco_ou_no_caractere() {
        let v = trechos("aaaa bbbb cccc", 9);
        assert_eq!(v, ["aaaa", "bbbb cccc"]);
        // sem espaço: corta em fronteira de caractere (cirílico tem 2 bytes)
        let v = trechos(&"ж".repeat(10), 5);
        assert!(v.iter().all(|x| x.len() <= 5 && !x.is_empty()));
        assert_eq!(v.concat(), "ж".repeat(10));
    }

    #[test]
    fn frases_separam_cada_fim_e_respeitam_o_maximo() {
        assert_eq!(frases("Um. Dois! Três", 100), ["Um.", "Dois!", "Três"]);
        assert_eq!(frases("你好。世界。", 100), ["你好。", "世界。"]);
        let longa = format!("{}.", "palavra ".repeat(50));
        assert!(frases(&longa, 64).iter().all(|f| f.len() <= 64));
    }

    #[test]
    fn texto_qualquer_vira_trechos_aceitos_pelo_protocolo() {
        let mut x: u32 = 12345;
        let mut entrada = String::new();
        for _ in 0..20_000 {
            x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
            entrada.push(char::from_u32((x >> 8) % 0x3100).unwrap_or('?'));
        }
        for t in trechos(&limpar(&entrada), MAX_TEXTO) {
            texto_aceitavel(&t).unwrap();
        }
    }
}
