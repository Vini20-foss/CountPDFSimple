//! Temas da interface: automático (segue o sistema), claro, escuro, leitura e neon.
//!
//! No Windows a base é o estilo "Fluent" (Windows 11) sobre a libadwaita; no Linux o claro e o
//! escuro são os da própria libadwaita (o Fluent só com `CPS_TEMA=fluent`, para pré-visualizar),
//! e leitura/neon usam a mesma base com as paletas deles. As páginas acompanham o tema pela GUI
//! (`cores.rs`): escuro escurece a página, leitura a deixa em tom de papel, neon a deixa como é.
//!
//! Segurança: o CSS é embutido no executável (`include_str!`) e montado só a partir de constantes;
//! nada é lido do disco nem do ambiente além do interruptor acima. Uma pasta de tema gravável
//! seria um caminho para malware sem privilégio mudar a interface (windows-plano.md, medida 4).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;

use crate::cores::Pagina;

const BASE: &str = include_str!("fluent.css");
const NEON: &str = include_str!("neon.css");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tema {
    #[default]
    Automatico,
    Claro,
    Escuro,
    Leitura,
    Neon,
}

impl Tema {
    pub const TODOS: [Tema; 5] = [
        Tema::Automatico,
        Tema::Claro,
        Tema::Escuro,
        Tema::Leitura,
        Tema::Neon,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Tema::Automatico => "automatico",
            Tema::Claro => "claro",
            Tema::Escuro => "escuro",
            Tema::Leitura => "leitura",
            Tema::Neon => "neon",
        }
    }

    pub fn de_id(id: &str) -> Option<Tema> {
        Tema::TODOS.into_iter().find(|t| t.id() == id)
    }

    pub fn nome(self) -> &'static str {
        match self {
            Tema::Automatico => crate::idioma::t("Automático (do sistema)"),
            Tema::Claro => crate::idioma::t("Claro"),
            Tema::Escuro => crate::idioma::t("Escuro"),
            Tema::Leitura => crate::idioma::t("Leitura confortável"),
            Tema::Neon => crate::idioma::t("Neon"),
        }
    }

    /// Esquema de cor pedido à libadwaita.
    fn esquema(self) -> adw::ColorScheme {
        match self {
            Tema::Automatico => adw::ColorScheme::Default,
            Tema::Claro | Tema::Leitura => adw::ColorScheme::ForceLight,
            Tema::Escuro | Tema::Neon => adw::ColorScheme::ForceDark,
        }
    }

    /// O que o tema faz com a página, sabendo se o sistema está escuro (para o automático).
    pub fn pagina(self, sistema_escuro: bool) -> Pagina {
        match self {
            Tema::Automatico if sistema_escuro => Pagina::Escura,
            Tema::Escuro => Pagina::Escura,
            Tema::Leitura => Pagina::Leitura,
            Tema::Automatico | Tema::Claro | Tema::Neon => Pagina::Original,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Paleta {
    /// Fundo da janela e da barra superior (Mica sem transparência).
    pub fundo: &'static str,
    /// Área do documento, atrás da página.
    pub documento: &'static str,
    /// Camada elevada (caixa de texto com foco).
    pub camada: &'static str,
    pub controle: &'static str,
    pub controle_hover: &'static str,
    pub controle_press: &'static str,
    pub sutil_hover: &'static str,
    pub sutil_press: &'static str,
    pub borda: &'static str,
    pub borda_forte: &'static str,
    pub texto: &'static str,
    pub texto_sec: &'static str,
    /// Menus, dicas e cartões flutuantes.
    pub flutuante: &'static str,
    pub sombra: &'static str,
    /// Destaque próprio (fundo, texto sobre ele); `None` = o do sistema.
    pub destaque: Option<(&'static str, &'static str)>,
}

pub const CLARO: Paleta = Paleta {
    fundo: "#f3f3f3",
    documento: "#e9e9e9",
    camada: "#ffffff",
    controle: "rgba(255,255,255,0.70)",
    controle_hover: "rgba(249,249,249,0.50)",
    controle_press: "rgba(249,249,249,0.30)",
    sutil_hover: "rgba(0,0,0,0.037)",
    sutil_press: "rgba(0,0,0,0.024)",
    borda: "rgba(0,0,0,0.058)",
    borda_forte: "rgba(0,0,0,0.162)",
    texto: "rgba(0,0,0,0.896)",
    texto_sec: "rgba(0,0,0,0.606)",
    flutuante: "#f9f9f9",
    sombra: "rgba(0,0,0,0.14)",
    destaque: None,
};

pub const ESCURO: Paleta = Paleta {
    fundo: "#202020",
    documento: "#1a1a1a",
    camada: "#2b2b2b",
    controle: "rgba(255,255,255,0.061)",
    controle_hover: "rgba(255,255,255,0.084)",
    controle_press: "rgba(255,255,255,0.033)",
    sutil_hover: "rgba(255,255,255,0.061)",
    sutil_press: "rgba(255,255,255,0.042)",
    borda: "rgba(255,255,255,0.070)",
    borda_forte: "rgba(255,255,255,0.093)",
    texto: "#ffffff",
    texto_sec: "rgba(255,255,255,0.786)",
    flutuante: "#2c2c2c",
    sombra: "rgba(0,0,0,0.26)",
    destaque: None,
};

/// Leitura: papel quente, tinta marrom, contraste moderado e pouco azul (o mesmo papel e a
/// mesma tinta que a página recebe em `cores.rs`).
pub const LEITURA: Paleta = Paleta {
    fundo: "#efe6d0",
    documento: "#e6dcc3",
    camada: "#f8f1e0",
    controle: "rgba(255,250,238,0.70)",
    controle_hover: "rgba(255,250,238,0.50)",
    controle_press: "rgba(255,250,238,0.30)",
    sutil_hover: "rgba(70,50,30,0.06)",
    sutil_press: "rgba(70,50,30,0.04)",
    borda: "rgba(70,50,30,0.10)",
    borda_forte: "rgba(70,50,30,0.22)",
    texto: "rgba(59,47,35,0.95)",
    texto_sec: "rgba(59,47,35,0.70)",
    flutuante: "#f6eedb",
    sombra: "rgba(70,50,30,0.14)",
    destaque: Some(("#9a5b2e", "#fff8ec")),
};

/// Neon: fundo quase preto para as cores vivas brilharem; o resto vem de `neon.css`.
pub const NEON_PALETA: Paleta = Paleta {
    fundo: "#0b0b14",
    documento: "#06060c",
    camada: "#15152a",
    controle: "rgba(255,255,255,0.06)",
    controle_hover: "rgba(255,255,255,0.11)",
    controle_press: "rgba(255,255,255,0.04)",
    sutil_hover: "rgba(122,92,255,0.22)",
    sutil_press: "rgba(122,92,255,0.14)",
    borda: "rgba(0,229,255,0.35)",
    borda_forte: "rgba(255,43,214,0.55)",
    texto: "#f4f4ff",
    texto_sec: "rgba(225,225,255,0.82)",
    flutuante: "#12122a",
    sombra: "rgba(255,43,214,0.35)",
    destaque: Some(("#ff2bd6", "#0b0b14")),
};

/// O Fluent é a base no Windows (e no Linux com `CPS_TEMA=fluent`).
pub fn fluent() -> bool {
    cfg!(windows) || std::env::var_os("CPS_TEMA").is_some_and(|v| v == "fluent")
}

/// Monta o CSS completo de uma paleta (puro, testável). `variaveis`: GTK ≥ 4.16 com libadwaita
/// ≥ 1.6, que pintam o fundo por variáveis CSS; antes disso valem os `@define-color`.
pub fn css(p: &Paleta, variaveis: bool, extra: &str) -> String {
    let mut cores = vec![
        ("fl_fundo", p.fundo),
        ("fl_documento", p.documento),
        ("fl_camada", p.camada),
        ("fl_controle", p.controle),
        ("fl_controle_hover", p.controle_hover),
        ("fl_controle_press", p.controle_press),
        ("fl_sutil_hover", p.sutil_hover),
        ("fl_sutil_press", p.sutil_press),
        ("fl_borda", p.borda),
        ("fl_borda_forte", p.borda_forte),
        ("fl_texto", p.texto),
        ("fl_texto_sec", p.texto_sec),
        ("fl_flutuante", p.flutuante),
        ("fl_sombra", p.sombra),
        // Cores da libadwaita 1.5 (antes das variáveis CSS).
        ("window_bg_color", p.fundo),
        ("window_fg_color", p.texto),
        ("headerbar_bg_color", p.fundo),
        ("headerbar_fg_color", p.texto),
        ("sidebar_bg_color", p.fundo),
        ("view_bg_color", p.documento),
        ("view_fg_color", p.texto),
        ("popover_bg_color", p.flutuante),
        ("popover_fg_color", p.texto),
        ("card_bg_color", p.camada),
        ("dialog_bg_color", p.flutuante),
        ("dialog_fg_color", p.texto),
    ];
    if let Some((fundo, texto)) = p.destaque {
        cores.extend([
            ("accent_bg_color", fundo),
            ("accent_fg_color", texto),
            ("accent_color", fundo),
        ]);
    }
    let mut s = String::new();
    for (nome, valor) in cores {
        s.push_str(&format!("@define-color {nome} {valor};\n"));
    }
    if variaveis {
        s.push_str(&format!(
            ":root {{ --window-bg-color: {f}; --window-fg-color: {t}; --headerbar-bg-color: {f}; \
             --headerbar-fg-color: {t}; --sidebar-bg-color: {f}; --view-bg-color: {d}; \
             --view-fg-color: {t}; --popover-bg-color: {fl}; --popover-fg-color: {t}; \
             --card-bg-color: {c}; --dialog-bg-color: {fl}; --dialog-fg-color: {t};",
            f = p.fundo,
            t = p.texto,
            d = p.documento,
            fl = p.flutuante,
            c = p.camada,
        ));
        if let Some((fundo, texto)) = p.destaque {
            s.push_str(&format!(
                " --accent-bg-color: {fundo}; --accent-fg-color: {texto}; --accent-color: {fundo};"
            ));
        }
        s.push_str(" }\n");
    }
    s.push_str(BASE);
    s.push_str(extra);
    s
}

/// CSS de um tema, ou `None` quando a libadwaita pura basta (claro/escuro fora do Fluent).
pub fn css_do_tema(tema: Tema, sistema_escuro: bool, variaveis: bool) -> Option<String> {
    match tema {
        Tema::Leitura => Some(css(&LEITURA, variaveis, "")),
        Tema::Neon => Some(css(&NEON_PALETA, variaveis, NEON)),
        _ if !fluent() => None,
        Tema::Claro => Some(css(&CLARO, variaveis, "")),
        Tema::Escuro => Some(css(&ESCURO, variaveis, "")),
        Tema::Automatico => Some(css(
            if sistema_escuro { &ESCURO } else { &CLARO },
            variaveis,
            "",
        )),
    }
}

/// Tema em uso na janela. `ao_mudar` é chamado quando a página precisa ser recolorida
/// (troca de tema, ou o sistema mudou de claro para escuro com o tema automático).
pub struct Aparencia {
    provedor: gtk::CssProvider,
    variaveis: bool,
    tema: Cell<Tema>,
    ao_mudar: RefCell<Option<Box<dyn Fn()>>>,
}

impl Aparencia {
    pub fn tema(&self) -> Tema {
        self.tema.get()
    }

    /// O que a página deve receber agora.
    pub fn pagina(&self) -> Pagina {
        self.tema
            .get()
            .pagina(adw::StyleManager::default().is_dark())
    }

    pub fn ao_mudar(&self, f: impl Fn() + 'static) {
        *self.ao_mudar.borrow_mut() = Some(Box::new(f));
    }

    pub fn definir(&self, tema: Tema) {
        self.tema.set(tema);
        // O esquema muda o `is_dark`, que recarrega o CSS pelo sinal; recarrega aqui também
        // para o caso em que o esquema não muda (claro → leitura, escuro → neon).
        adw::StyleManager::default().set_color_scheme(tema.esquema());
        self.recarregar();
    }

    fn recarregar(&self) {
        let escuro = adw::StyleManager::default().is_dark();
        let texto = css_do_tema(self.tema.get(), escuro, self.variaveis).unwrap_or_default();
        self.provedor.load_from_string(&texto);
        if let Some(f) = self.ao_mudar.borrow().as_ref() {
            f();
        }
    }
}

/// Instala o tema no display e o mantém em sincronia com o modo claro/escuro do sistema.
pub fn aplicar(display: &gtk::gdk::Display, tema: Tema) -> Rc<Aparencia> {
    let aparencia = Rc::new(Aparencia {
        provedor: gtk::CssProvider::new(),
        variaveis: gtk::check_version(4, 16, 0).is_none(),
        tema: Cell::new(tema),
        ao_mudar: RefCell::new(None),
    });
    // Prioridade acima da do aplicativo base, abaixo da do usuário.
    gtk::style_context_add_provider_for_display(
        display,
        &aparencia.provedor,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
    );
    let fraca = Rc::downgrade(&aparencia);
    adw::StyleManager::default().connect_dark_notify(move |_| {
        if let Some(a) = fraca.upgrade() {
            a.recarregar();
        }
    });
    aparencia.definir(tema);
    aparencia
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_define_todas_as_cores_usadas_pelas_bases() {
        for (paleta, extra) in [
            (&CLARO, ""),
            (&ESCURO, ""),
            (&LEITURA, ""),
            (&NEON_PALETA, NEON),
        ] {
            let texto = css(paleta, true, extra);
            // Toda referência @fl_* da base e do extra precisa de um @define-color.
            for fonte in [BASE, extra] {
                for (i, _) in fonte.match_indices("@fl_") {
                    let nome: String = fonte[i + 1..]
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                        .collect();
                    assert!(
                        texto.contains(&format!("@define-color {nome} ")),
                        "cor sem definição: {nome}"
                    );
                }
            }
        }
    }

    #[test]
    fn variaveis_so_quando_pedidas() {
        assert!(css(&CLARO, true, "").contains("--window-bg-color"));
        assert!(!css(&CLARO, false, "").contains("--window-bg-color"));
    }

    #[test]
    fn destaque_proprio_so_em_leitura_e_neon() {
        assert!(!css(&CLARO, true, "").contains("--accent-bg-color"));
        assert!(css(&LEITURA, true, "").contains("--accent-bg-color: #9a5b2e"));
        assert!(css(&NEON_PALETA, false, NEON).contains("@define-color accent_bg_color #ff2bd6"));
    }

    #[test]
    fn base_nao_busca_nada_fora_do_executavel() {
        // Sem url(), @import ou -gtk-icontheme com caminho: o tema não lê arquivos.
        for fonte in [BASE, NEON] {
            for proibido in ["url(", "@import", "file:"] {
                assert!(!fonte.contains(proibido), "{proibido}");
            }
        }
    }

    #[test]
    fn botao_de_destaque_mantem_fundo_e_texto_de_destaque() {
        // A regra genérica `button` troca o fundo; sem uma regra própria o texto de destaque
        // (claro) fica sobre fundo claro e some.
        let inicio = BASE
            .find("button.suggested-action {")
            .expect("regra do botão de destaque");
        let regra = &BASE[inicio..inicio + BASE[inicio..].find('}').unwrap()];
        assert!(regra.contains("background: @accent_bg_color"), "{regra}");
        assert!(regra.contains("color: @accent_fg_color"), "{regra}");
    }

    #[test]
    fn cada_tema_diz_o_que_faz_com_a_pagina() {
        assert_eq!(Tema::Automatico.pagina(false), Pagina::Original);
        assert_eq!(Tema::Automatico.pagina(true), Pagina::Escura);
        assert_eq!(Tema::Claro.pagina(true), Pagina::Original);
        assert_eq!(Tema::Escuro.pagina(false), Pagina::Escura);
        assert_eq!(Tema::Leitura.pagina(true), Pagina::Leitura);
        assert_eq!(
            Tema::Neon.pagina(true),
            Pagina::Original,
            "neon não mexe no PDF"
        );
    }

    #[test]
    fn ids_de_tema_vao_e_voltam() {
        for t in Tema::TODOS {
            assert_eq!(Tema::de_id(t.id()), Some(t));
        }
        assert_eq!(Tema::de_id("x"), None);
    }

    #[test]
    fn leitura_e_neon_sempre_tem_css_proprio() {
        for escuro in [false, true] {
            assert!(css_do_tema(Tema::Leitura, escuro, true).is_some());
            assert!(
                css_do_tema(Tema::Neon, escuro, true)
                    .unwrap()
                    .contains("#00e5ff")
            );
        }
    }
}
