//! Tema visual "Fluent" (Windows 11) sobre a libadwaita.
//!
//! Ligado por padrão no Windows. No Linux só com `CPS_TEMA=fluent`, para pré-visualizar e testar.
//! Uma paleta por modo (claro/escuro), com os valores públicos dos tokens de cor do Windows 11
//! (fundo Mica sólido, preenchimentos semitransparentes dos controles, bordas e sombras). O
//! destaque não é fixado: é o da libadwaita, que segue o do sistema.
//!
//! Segurança: o CSS é embutido no executável (`include_str!`) e montado só a partir de constantes;
//! nada é lido do disco nem do ambiente além do interruptor acima. Uma pasta de tema gravável
//! seria um caminho para malware sem privilégio mudar a interface (windows-plano.md, medida 4).

use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;

const BASE: &str = include_str!("fluent.css");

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
};

/// O tema Fluent está ligado nesta execução?
pub fn ligado() -> bool {
    cfg!(windows) || std::env::var_os("CPS_TEMA").is_some_and(|v| v == "fluent")
}

/// Monta o CSS completo de um modo (puro, testável). `variaveis`: GTK ≥ 4.16 com libadwaita
/// ≥ 1.6, que pintam o fundo por variáveis CSS; antes disso valem os `@define-color`.
pub fn css(p: &Paleta, variaveis: bool) -> String {
    let mut s = String::new();
    for (nome, valor) in [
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
        ("headerbar_bg_color", p.fundo),
        ("sidebar_bg_color", p.fundo),
        ("view_bg_color", p.documento),
        ("popover_bg_color", p.flutuante),
        ("card_bg_color", p.camada),
    ] {
        s.push_str(&format!("@define-color {nome} {valor};\n"));
    }
    if variaveis {
        s.push_str(&format!(
            ":root {{ --window-bg-color: {f}; --headerbar-bg-color: {f}; --sidebar-bg-color: {f}; \
             --view-bg-color: {d}; --popover-bg-color: {fl}; --card-bg-color: {c}; }}\n",
            f = p.fundo,
            d = p.documento,
            fl = p.flutuante,
            c = p.camada,
        ));
    }
    s.push_str(BASE);
    s
}

/// Aplica o tema ao display e o mantém em sincronia com o modo claro/escuro do sistema.
pub fn aplicar(display: &gtk::gdk::Display) {
    if !ligado() {
        return;
    }
    let variaveis = gtk::check_version(4, 16, 0).is_none();
    let provedor = Rc::new(gtk::CssProvider::new());
    // Prioridade acima da do aplicativo base, abaixo da do usuário.
    gtk::style_context_add_provider_for_display(
        display,
        provedor.as_ref(),
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
    );
    let estilo = adw::StyleManager::default();
    let atualizar = {
        let provedor = provedor.clone();
        move |estilo: &adw::StyleManager| {
            let paleta = if estilo.is_dark() { &ESCURO } else { &CLARO };
            provedor.load_from_string(&css(paleta, variaveis));
        }
    };
    atualizar(&estilo);
    estilo.connect_dark_notify(atualizar);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_define_todas_as_cores_usadas_pela_base() {
        for paleta in [&CLARO, &ESCURO] {
            let texto = css(paleta, true);
            // Toda referência @fl_* da base precisa de um @define-color correspondente.
            for (i, _) in BASE.match_indices("@fl_") {
                let nome: String = BASE[i + 1..]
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

    #[test]
    fn variaveis_so_quando_pedidas() {
        assert!(css(&CLARO, true).contains("--window-bg-color"));
        assert!(!css(&CLARO, false).contains("--window-bg-color"));
    }

    #[test]
    fn base_nao_busca_nada_fora_do_executavel() {
        // Sem url(), @import ou -gtk-icontheme com caminho: o tema não lê arquivos.
        for proibido in ["url(", "@import", "file:"] {
            assert!(!BASE.contains(proibido), "{proibido}");
        }
    }
}
