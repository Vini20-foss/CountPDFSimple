//! Idioma da interface.
//!
//! O texto de origem, no código, é o português do Brasil: cada frase visível passa por [`t`]
//! (ou [`tf`], com valores `{}`), e as tabelas estáticas marcam as suas com [`n_`] e traduzem na
//! hora de mostrar. As traduções ficam em `crates/gui/traducoes/<código>.txt`, embutidas no
//! executável (nada é lido do disco: um arquivo de tradução trocado por outro programa não
//! muda o que o leitor mostra). Formato, um bloco por frase:
//!
//! ```text
//! pt: Abrir PDF
//! tr: Open PDF
//! ```
//!
//! `\n` é quebra de linha. O teste `catalogos_completos` lê o código-fonte e exige que toda frase
//! marcada exista em todos os catálogos, com o mesmo número de `{}`, e que nenhum catálogo tenha
//! frase que o código não usa mais.
//!
//! Escolha: a preferência do usuário (menu Aparência → Idioma); se for "automático", o primeiro
//! idioma da lista de idiomas do Windows (ou `LC_ALL`/`LC_MESSAGES`/`LANG` no Linux) que tiver
//! tradução; se nenhum tiver, inglês. Frase sem tradução num catálogo cai para o inglês e, por
//! último, para o original.

use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Idioma {
    PtBr,
    En,
    Es,
    ZhHans,
    Ru,
    Ko,
    Ja,
    Ar,
    Hi,
}

impl Idioma {
    pub const TODOS: [Idioma; 9] = [
        Idioma::PtBr,
        Idioma::En,
        Idioma::Es,
        Idioma::ZhHans,
        Idioma::Ru,
        Idioma::Ko,
        Idioma::Ja,
        Idioma::Ar,
        Idioma::Hi,
    ];

    /// Código guardado nas preferências (BCP 47).
    pub fn id(self) -> &'static str {
        match self {
            Idioma::PtBr => "pt-BR",
            Idioma::En => "en",
            Idioma::Es => "es",
            Idioma::ZhHans => "zh-Hans",
            Idioma::Ru => "ru",
            Idioma::Ko => "ko",
            Idioma::Ja => "ja",
            Idioma::Ar => "ar",
            Idioma::Hi => "hi",
        }
    }

    pub fn de_id(id: &str) -> Option<Idioma> {
        Idioma::TODOS.into_iter().find(|i| i.id() == id)
    }

    /// Nome no próprio idioma, para a lista de escolha (quem não lê a língua atual acha a sua).
    pub fn nome_nativo(self) -> &'static str {
        match self {
            Idioma::PtBr => "Português (Brasil)",
            Idioma::En => "English",
            Idioma::Es => "Español",
            Idioma::ZhHans => "简体中文",
            Idioma::Ru => "Русский",
            Idioma::Ko => "한국어",
            Idioma::Ja => "日本語",
            Idioma::Ar => "العربية",
            Idioma::Hi => "हिन्दी",
        }
    }

    /// Fontes da interface no Windows, na ordem em que o GTK deve tentar. O Pango do Windows não
    /// acha sozinho uma fonte de devanágari (o hindi saía em quadradinhos), e a Segoe UI puxa
    /// ideogramas de uma fonte japonesa por vínculo do próprio Windows, que não tem os
    /// simplificados: no chinês, "页" e "这" saíam com outro desenho. Nos idiomas com
    /// ideogramas a fonte do idioma vem antes da Segoe UI. Todas vêm no Windows 10 e 11, e o menu
    /// de idiomas mostra os nomes de todos, então a lista traz todas (EP-CPS-52).
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn fontes_windows(self) -> &'static str {
        match self {
            Idioma::ZhHans => {
                "Microsoft YaHei UI, Segoe UI, Yu Gothic UI, Malgun Gothic, Nirmala UI"
            }
            Idioma::Ja => "Yu Gothic UI, Segoe UI, Microsoft YaHei UI, Malgun Gothic, Nirmala UI",
            Idioma::Ko => "Malgun Gothic, Segoe UI, Microsoft YaHei UI, Yu Gothic UI, Nirmala UI",
            _ => "Segoe UI, Nirmala UI, Microsoft YaHei UI, Yu Gothic UI, Malgun Gothic",
        }
    }

    /// Valor de `LANG` para o GTK, o GLib e o libadwaita usarem as traduções deles (e a direção
    /// da direita para a esquerda no árabe).
    pub fn lang_posix(self) -> &'static str {
        match self {
            Idioma::PtBr => "pt_BR.UTF-8",
            Idioma::En => "en_US.UTF-8",
            Idioma::Es => "es.UTF-8",
            Idioma::ZhHans => "zh_CN.UTF-8",
            Idioma::Ru => "ru.UTF-8",
            Idioma::Ko => "ko.UTF-8",
            Idioma::Ja => "ja.UTF-8",
            Idioma::Ar => "ar.UTF-8",
            Idioma::Hi => "hi.UTF-8",
        }
    }

    /// Catálogo embutido; o português é a origem e não tem catálogo.
    fn catalogo(self) -> Option<&'static str> {
        Some(match self {
            Idioma::PtBr => return None,
            Idioma::En => include_str!("../traducoes/en.txt"),
            Idioma::Es => include_str!("../traducoes/es.txt"),
            Idioma::ZhHans => include_str!("../traducoes/zh-Hans.txt"),
            Idioma::Ru => include_str!("../traducoes/ru.txt"),
            Idioma::Ko => include_str!("../traducoes/ko.txt"),
            Idioma::Ja => include_str!("../traducoes/ja.txt"),
            Idioma::Ar => include_str!("../traducoes/ar.txt"),
            Idioma::Hi => include_str!("../traducoes/hi.txt"),
        })
    }
}

/// Primeiro idioma com tradução para uma lista de preferências do sistema (`pt-BR`, `zh-CN`,
/// `ru_RU.UTF-8`...). `None` = nenhum: o chamador usa inglês.
pub fn casar(preferidos: &[String]) -> Option<Idioma> {
    preferidos.iter().find_map(|bruto| {
        let s = bruto
            .split(['.', '@'])
            .next()
            .unwrap_or("")
            .replace('_', "-")
            .to_ascii_lowercase();
        let mut partes = s.split('-');
        let lingua = partes.next().unwrap_or("");
        let resto: Vec<&str> = partes.collect();
        match lingua {
            // O português de Portugal lê bem o do Brasil; melhor que inglês.
            "pt" => Some(Idioma::PtBr),
            "en" => Some(Idioma::En),
            "es" => Some(Idioma::Es),
            // Só o simplificado: Taiwan, Hong Kong e Macau usam o tradicional e caem no
            // próximo da lista (ou inglês), em vez de receber a escrita errada.
            "zh" => {
                let tradicional = resto
                    .iter()
                    .any(|p| matches!(*p, "hant" | "tw" | "hk" | "mo"));
                (!tradicional).then_some(Idioma::ZhHans)
            }
            "ru" => Some(Idioma::Ru),
            "ko" => Some(Idioma::Ko),
            "ja" => Some(Idioma::Ja),
            "ar" => Some(Idioma::Ar),
            "hi" => Some(Idioma::Hi),
            _ => None,
        }
    })
}

/// Idiomas preferidos do usuário, na ordem do sistema.
#[cfg(windows)]
pub fn do_sistema() -> Vec<String> {
    use windows_sys::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
    let mut quantos = 0u32;
    let mut tamanho = 0u32;
    // SAFETY: primeira chamada só pede o tamanho (buffer nulo); a segunda escreve no máximo
    // `tamanho` u16 no vetor alocado com esse tamanho.
    unsafe {
        if GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut quantos,
            std::ptr::null_mut(),
            &mut tamanho,
        ) == 0
            || tamanho == 0
            || tamanho > 4096
        {
            return Vec::new();
        }
        let mut buf = vec![0u16; tamanho as usize];
        if GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut quantos,
            buf.as_mut_ptr(),
            &mut tamanho,
        ) == 0
        {
            return Vec::new();
        }
        buf.split(|&c| c == 0)
            .filter(|s| !s.is_empty())
            .map(String::from_utf16_lossy)
            .collect()
    }
}

#[cfg(not(windows))]
pub fn do_sistema() -> Vec<String> {
    // LANGUAGE (lista separada por ":") primeiro, como o gettext.
    let mut v = Vec::new();
    for var in ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(s) = std::env::var(var) {
            v.extend(
                s.split(':')
                    .filter(|p| !p.is_empty() && *p != "C" && *p != "POSIX")
                    .map(String::from),
            );
        }
    }
    v
}

/// Idioma efetivo: a escolha do usuário ou, em "automático", o do sistema; senão inglês.
pub fn resolver(escolha: Option<Idioma>) -> Idioma {
    escolha
        .or_else(|| casar(&do_sistema()))
        .unwrap_or(Idioma::En)
}

/// Lê um catálogo. Linhas `pt:`/`tr:` em par; `#` é comentário; o resto é ignorado.
pub fn ler_catalogo(texto: &str) -> HashMap<String, String> {
    let mut mapa = HashMap::new();
    let mut origem: Option<String> = None;
    for linha in texto.lines() {
        if let Some(o) = linha.strip_prefix("pt: ") {
            origem = Some(desescapar(o));
        } else if let Some(t) = linha.strip_prefix("tr: ")
            && let Some(o) = origem.take()
        {
            mapa.insert(o, desescapar(t));
        }
    }
    mapa
}

fn desescapar(s: &str) -> String {
    s.replace("\\n", "\n")
}

struct Ativo {
    idioma: Idioma,
    frases: HashMap<String, &'static str>,
    reserva: HashMap<String, &'static str>,
}

static ATIVO: OnceLock<Ativo> = OnceLock::new();

fn carregar(i: Idioma) -> HashMap<String, &'static str> {
    i.catalogo()
        .map(ler_catalogo)
        .unwrap_or_default()
        .into_iter()
        // Uma vez por execução, para devolver `&'static str` sem copiar a cada frase.
        .map(|(k, v)| (k, &*Box::leak(v.into_boxed_str())))
        .collect()
}

/// Define o idioma da sessão (uma vez, no começo do `main`, antes de criar a janela).
pub fn ativar(i: Idioma) {
    let _ = ATIVO.set(Ativo {
        idioma: i,
        frases: carregar(i),
        reserva: if i == Idioma::En {
            HashMap::new()
        } else {
            carregar(Idioma::En)
        },
    });
}

/// Marca uma frase de tabela estática para tradução (traduzir com [`t`] na hora de mostrar).
pub const fn n_(s: &'static str) -> &'static str {
    s
}

/// Tradução de uma frase do código.
pub fn t(s: &'static str) -> &'static str {
    let Some(a) = ATIVO.get() else { return s };
    if a.idioma == Idioma::PtBr {
        return s;
    }
    a.frases
        .get(s)
        .or_else(|| a.reserva.get(s))
        .copied()
        .unwrap_or(s)
}

/// Uma frase num idioma que não é o ativo (o aviso de troca de idioma sai no idioma novo).
pub fn traduzir_em(i: Idioma, s: &'static str) -> String {
    let frases = i.catalogo().map(ler_catalogo).unwrap_or_default();
    if let Some(f) = frases.get(s) {
        return f.clone();
    }
    if i != Idioma::PtBr
        && let Some(f) = Idioma::En
            .catalogo()
            .map(ler_catalogo)
            .and_then(|c| c.get(s).cloned())
    {
        return f;
    }
    s.to_string()
}

/// Tradução com valores: cada `{}` da frase traduzida recebe o próximo valor, na ordem.
pub fn tf(s: &'static str, valores: &[&dyn std::fmt::Display]) -> String {
    preencher(t(s), valores)
}

pub fn preencher(modelo: &str, valores: &[&dyn std::fmt::Display]) -> String {
    let mut saida = String::with_capacity(modelo.len() + 16);
    let mut resto = modelo;
    let mut i = 0;
    while let Some(p) = resto.find("{}") {
        saida.push_str(&resto[..p]);
        if let Some(v) = valores.get(i) {
            saida.push_str(&v.to_string());
        }
        i += 1;
        resto = &resto[p + 2..];
    }
    saida.push_str(resto);
    saida
}

/// "atual / total" para contadores. Só números e "/" não têm direção própria para o algoritmo
/// bidi: num parágrafo da direita para a esquerda (árabe) "1 / 4" apareceria como "4 / 1". O
/// isolamento LTR (U+2066 … U+2069) mantém a ordem em qualquer idioma e não muda nada no
/// português.
pub fn contador(atual: impl std::fmt::Display, total: impl std::fmt::Display) -> String {
    format!("\u{2066}{atual} / {total}\u{2069}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn contador_fica_isolado_da_esquerda_para_a_direita() {
        let c = contador(1, 4);
        assert_eq!(c, "\u{2066}1 / 4\u{2069}");
        // Isolado de verdade: abre e fecha, e o miolo é o texto de sempre.
        assert!(c.starts_with('\u{2066}') && c.ends_with('\u{2069}'));
        assert_eq!(c.trim_matches(['\u{2066}', '\u{2069}']), "1 / 4");
    }

    #[test]
    fn casa_idiomas_do_sistema() {
        let v = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(casar(&v(&["pt-BR", "en-US"])), Some(Idioma::PtBr));
        assert_eq!(casar(&v(&["pt-PT"])), Some(Idioma::PtBr));
        assert_eq!(casar(&v(&["zh-CN"])), Some(Idioma::ZhHans));
        assert_eq!(casar(&v(&["zh-Hans-SG"])), Some(Idioma::ZhHans));
        assert_eq!(casar(&v(&["zh-TW", "ja-JP"])), Some(Idioma::Ja));
        assert_eq!(casar(&v(&["zh-Hant-HK"])), None);
        assert_eq!(casar(&v(&["ru_RU.UTF-8"])), Some(Idioma::Ru));
        assert_eq!(casar(&v(&["ko_KR@euro"])), Some(Idioma::Ko));
        assert_eq!(casar(&v(&["fi-FI", "ar-EG"])), Some(Idioma::Ar));
        assert_eq!(casar(&v(&["fi-FI", "sv-SE"])), None);
        assert_eq!(casar(&[]), None);
    }

    #[test]
    fn sem_idioma_conhecido_usa_ingles() {
        assert_eq!(Some(Idioma::Hi).or(casar(&["xx".into()])), Some(Idioma::Hi));
        assert_eq!(
            casar(&["fi".into()]).unwrap_or(Idioma::En),
            Idioma::En,
            "regra do mantenedor: sem tradução, inglês"
        );
    }

    #[test]
    fn ids_vao_e_voltam() {
        for i in Idioma::TODOS {
            assert_eq!(Idioma::de_id(i.id()), Some(i));
        }
        assert_eq!(Idioma::de_id("klingon"), None);
    }

    #[test]
    fn preenche_valores_na_ordem() {
        assert_eq!(preencher("Página {} de {}", &[&3, &10]), "Página 3 de 10");
        assert_eq!(
            preencher("第 {} 页，共 {} 页", &[&3, &10]),
            "第 3 页，共 10 页"
        );
        assert_eq!(preencher("sem valor {}", &[]), "sem valor ");
        assert_eq!(preencher("nada", &[&1]), "nada");
    }

    #[test]
    fn le_catalogo_com_quebra_e_comentario() {
        let c = ler_catalogo("# x\npt: Olá\\nmundo\ntr: Hello\\nworld\n\npt: só origem\n");
        assert_eq!(
            c.get("Olá\nmundo").map(String::as_str),
            Some("Hello\nworld")
        );
        assert_eq!(c.len(), 1);
    }

    /// Lê os literais marcados (`t("…")`, `tf("…"`, `n_("…")`) de um arquivo-fonte, com
    /// continuação de linha (`\` + quebra) e os escapes que o código usa.
    fn marcados(fonte: &str) -> Vec<String> {
        let mut achados = Vec::new();
        for marca in ["t(", "tf(", "n_("] {
            let mut resto = fonte;
            while let Some(p) = resto.find(marca) {
                let antes = resto[..p].chars().last();
                resto = &resto[p + marca.len()..];
                // `t(` dentro de outro nome (`set_text(`, `print(`) não conta.
                if antes.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                    continue;
                }
                // O literal pode vir na linha seguinte (`t(\n    "…"`); sem literal, não é frase.
                let Some(depois) = resto.trim_start().strip_prefix('"') else {
                    continue;
                };
                resto = depois;
                let mut s = String::new();
                let mut cs = resto.chars();
                while let Some(c) = cs.next() {
                    match c {
                        '"' => break,
                        '\\' => match cs.next() {
                            Some('n') => s.push('\n'),
                            Some('"') => s.push('"'),
                            Some('\\') => s.push('\\'),
                            Some('\n') => {
                                // Continuação: pula o recuo da linha seguinte.
                                let resto_linha: String = cs.clone().collect();
                                let pulo = resto_linha.len() - resto_linha.trim_start().len();
                                for _ in 0..resto_linha[..pulo].chars().count() {
                                    cs.next();
                                }
                            }
                            Some('\r') => {}
                            Some(o) => {
                                s.push('\\');
                                s.push(o);
                            }
                            None => {}
                        },
                        o => s.push(o),
                    }
                }
                achados.push(s);
            }
        }
        achados
    }

    fn frases_do_codigo() -> BTreeSet<String> {
        let pasta = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut todas = BTreeSet::new();
        for e in std::fs::read_dir(pasta).unwrap() {
            let p = e.unwrap().path();
            if p.extension().is_some_and(|x| x == "rs")
                && p.file_name().is_some_and(|n| n != "idioma.rs")
            {
                let fonte = std::fs::read_to_string(&p).unwrap();
                // Só até o módulo de testes do arquivo (um item solto com `#[cfg(test)]` não
                // corta: o que vem depois dele é código de verdade e precisa de tradução).
                let fonte = fonte.split("#[cfg(test)]\nmod ").next().unwrap();
                todas.extend(marcados(fonte));
            }
        }
        todas
    }

    #[test]
    fn leitor_de_marcas_entende_continuacao() {
        let f = "x(t(\"Uma \\\n        frase\"));\nprint(\"não\");\ntf(\n    \"Pág. {} \\\"x\\\"\", &[&1]);\nn_(\"Claro\"); t(x)";
        assert_eq!(marcados(f), ["Uma frase", "Pág. {} \"x\"", "Claro"]);
    }

    /// Manutenção: `cargo test -p gui exportar_frases -- --ignored --nocapture` imprime todas as
    /// frases marcadas no formato do catálogo (tradução em branco), para começar um idioma novo.
    #[test]
    #[ignore]
    fn exportar_frases() {
        for f in frases_do_codigo() {
            let e = f.replace('\n', "\\n");
            println!("pt: {e}\ntr: \n");
        }
    }

    #[test]
    fn catalogos_completos() {
        let codigo = frases_do_codigo();
        assert!(
            codigo.len() > 100,
            "poucas frases marcadas: {}",
            codigo.len()
        );
        let mut problemas = Vec::new();
        for i in Idioma::TODOS {
            let Some(texto) = i.catalogo() else { continue };
            let cat = ler_catalogo(texto);
            for f in &codigo {
                match cat.get(f) {
                    None => problemas.push(format!("{}: falta {f:?}", i.id())),
                    Some(tr) if tr.matches("{}").count() != f.matches("{}").count() => {
                        problemas.push(format!("{}: número de {{}} difere em {f:?}", i.id()))
                    }
                    Some(tr) if tr.trim().is_empty() => {
                        problemas.push(format!("{}: tradução vazia de {f:?}", i.id()))
                    }
                    _ => {}
                }
            }
            for k in cat.keys() {
                if !codigo.contains(k) {
                    problemas.push(format!("{}: sobra {k:?}", i.id()));
                }
            }
        }
        assert!(
            problemas.is_empty(),
            "{} problema(s):\n{}",
            problemas.len(),
            problemas.join("\n")
        );
    }
}
