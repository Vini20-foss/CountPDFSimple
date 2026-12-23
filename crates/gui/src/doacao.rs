//! Doação por Pix: em Sobre e, uma vez, na primeira abertura.
//!
//! Pix estático, sem valor fixo (quem doa escolhe o valor no app do banco), com chave
//! aleatória: o código não revela e-mail, telefone nem CPF. O QR Code é uma imagem PNG embutida
//! no executável (`dados/doacao/pix-doacao.png`, refeita por `scripts/doacao/gerar-pix.py`); o
//! leitor continua sem rede: quem paga é o app do banco de quem doa.
//!
//! A abertura automática pode ser desligada com `CPS_SEM_DOACAO=1` (scripts de captura de tela,
//! que começam sempre com preferências limpas).

use gtk4 as gtk;
use libadwaita as adw;

use adw::prelude::*;

use crate::idioma;

/// Chave Pix aleatória de quem recebe as doações.
pub const CHAVE: &str = "964c1623-a8cf-42b2-b596-fbd99cf09ec9";

/// O mesmo código do QR, para "Pix copia e cola" (BR Code, campo 63 = CRC-16).
pub const PIX: &str = "00020126580014br.gov.bcb.pix0136964c1623-a8cf-42b2-b596-fbd99cf09ec9\
                       5204000053039865802BR5923Vinchn Valentim Delgado6009Sao Paulo\
                       62070503***6304B21F";

const QR_PNG: &[u8] = include_bytes!("../../../dados/doacao/pix-doacao.png");

/// Lado do QR na tela, em pixels lógicos (o PNG tem o dobro, para telas de escala 2).
const LADO_QR: i32 = 228;

/// Mensagem, QR Code, chave e os botões de copiar.
pub fn bloco() -> gtk::Box {
    let caixa = gtk::Box::new(gtk::Orientation::Vertical, 10);
    caixa.set_halign(gtk::Align::Center);

    let titulo = gtk::Label::new(Some(idioma::t("Doe qualquer valor para nos ajudar")));
    titulo.add_css_class("title-2");
    titulo.set_wrap(true);
    titulo.set_justify(gtk::Justification::Center);
    caixa.append(&titulo);

    let explica = gtk::Label::new(Some(idioma::t(
        "Pix: aponte a câmera do app do seu banco para o código ou use a chave aleatória abaixo.",
    )));
    explica.set_wrap(true);
    explica.set_justify(gtk::Justification::Center);
    explica.set_max_width_chars(44);
    caixa.append(&explica);

    let bytes = gtk::glib::Bytes::from_static(QR_PNG);
    if let Ok(textura) = gtk::gdk::Texture::from_bytes(&bytes) {
        let imagem = gtk::Picture::for_paintable(&textura);
        imagem.set_size_request(LADO_QR, LADO_QR);
        imagem.set_content_fit(gtk::ContentFit::Contain);
        imagem.set_can_shrink(true);
        imagem.set_halign(gtk::Align::Center);
        imagem.set_alternative_text(Some(idioma::t("QR Code do Pix para doação")));
        caixa.append(&imagem);
    }

    let rotulo = gtk::Label::new(Some(idioma::t("Chave Pix (aleatória)")));
    rotulo.add_css_class("dim-label");
    caixa.append(&rotulo);
    let chave = gtk::Label::new(Some(CHAVE));
    chave.set_selectable(true);
    // selecionável com o mouse, mas sem foco ao abrir (o GTK selecionaria o texto todo)
    chave.set_focusable(false);
    chave.add_css_class("monospace");
    chave.set_wrap(true);
    chave.set_wrap_mode(gtk::pango::WrapMode::Char);
    caixa.append(&chave);

    let aviso = gtk::Label::new(None);
    aviso.add_css_class("dim-label");
    let botoes = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    botoes.set_halign(gtk::Align::Center);
    for (texto, valor, feito) in [
        (idioma::t("Copiar chave"), CHAVE, idioma::t("chave copiada")),
        (
            idioma::t("Copiar Pix copia e cola"),
            PIX,
            idioma::t("código Pix copiado"),
        ),
    ] {
        let b = gtk::Button::with_label(texto);
        b.add_css_class("pill");
        let aviso = aviso.clone();
        b.connect_clicked(move |b| {
            b.clipboard().set_text(valor);
            aviso.set_text(feito);
        });
        botoes.append(&b);
    }
    caixa.append(&botoes);
    caixa.append(&aviso);
    caixa
}

fn dialogo(titulo: &str, conteudo: &gtk::Widget) -> adw::Dialog {
    let rolagem = gtk::ScrolledWindow::new();
    rolagem.set_hscrollbar_policy(gtk::PolicyType::Never);
    rolagem.set_propagate_natural_height(true);
    rolagem.set_child(Some(conteudo));
    let vista = adw::ToolbarView::new();
    vista.add_top_bar(&adw::HeaderBar::new());
    vista.set_content(Some(&rolagem));
    let d = adw::Dialog::new();
    d.set_title(titulo);
    d.set_content_width(440);
    d.set_child(Some(&vista));
    d
}

fn margens(w: &impl IsA<gtk::Widget>) {
    w.set_margin_top(6);
    w.set_margin_bottom(24);
    w.set_margin_start(24);
    w.set_margin_end(24);
}

/// Primeira abertura: só o pedido de doação.
pub fn mostrar(pai: &impl IsA<gtk::Widget>) {
    let b = bloco();
    margens(&b);
    dialogo("CountPDFSimple", b.upcast_ref()).present(Some(pai));
}

/// "Sobre": nome, versão, o que o leitor é, a doação e o acesso à licença e aos créditos.
pub fn sobre(
    pai: &impl IsA<gtk::Widget>,
    id_app: &str,
    descricao: &str,
    licenca_e_creditos: impl Fn() + 'static,
) {
    let caixa = gtk::Box::new(gtk::Orientation::Vertical, 8);
    margens(&caixa);
    // Sem o ícone instalado no tema (rodando de target/), nada em vez do ícone de "ausente".
    let tem_icone = gtk::gdk::Display::default()
        .is_some_and(|d| gtk::IconTheme::for_display(&d).has_icon(id_app));
    if tem_icone {
        let icone = gtk::Image::from_icon_name(id_app);
        icone.set_pixel_size(96);
        caixa.append(&icone);
    }
    let nome = gtk::Label::new(Some("CountPDFSimple"));
    nome.add_css_class("title-1");
    caixa.append(&nome);
    let versao = gtk::Label::new(Some(&idioma::tf(
        "Versão {}",
        &[&env!("CARGO_PKG_VERSION")],
    )));
    versao.add_css_class("dim-label");
    caixa.append(&versao);
    let texto = gtk::Label::new(Some(descricao));
    texto.set_wrap(true);
    texto.set_justify(gtk::Justification::Center);
    texto.set_max_width_chars(44);
    caixa.append(&texto);
    let mais = gtk::Button::with_label(idioma::t("Licença e créditos"));
    mais.set_halign(gtk::Align::Center);
    mais.add_css_class("flat");
    caixa.append(&mais);
    let sep = gtk::Separator::new(gtk::Orientation::Horizontal);
    sep.set_margin_top(8);
    sep.set_margin_bottom(8);
    caixa.append(&sep);
    caixa.append(&bloco());
    let d = dialogo(idioma::t("Sobre"), caixa.upcast_ref());
    let fraco = d.downgrade();
    mais.connect_clicked(move |_| {
        if let Some(d) = fraco.upgrade() {
            d.close();
        }
        licenca_e_creditos();
    });
    d.present(Some(pai));
}

/// Mostrar o pedido na abertura: ainda não visto e não desligado por `CPS_SEM_DOACAO=1`.
pub fn mostrar_na_abertura(ja_vista: bool, sem_doacao: Option<&str>) -> bool {
    !ja_vista && sem_doacao != Some("1")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crc16(texto: &str) -> String {
        let mut c: u16 = 0xFFFF;
        for b in texto.bytes() {
            c ^= (b as u16) << 8;
            for _ in 0..8 {
                c = if c & 0x8000 != 0 {
                    (c << 1) ^ 0x1021
                } else {
                    c << 1
                };
            }
        }
        format!("{c:04X}")
    }

    /// Lê os campos `tag(2) tamanho(2) valor` do BR Code.
    fn campos(s: &str) -> Vec<(&str, &str)> {
        let mut v = Vec::new();
        let mut i = 0;
        while i < s.len() {
            let tag = &s[i..i + 2];
            let n: usize = s[i + 2..i + 4].parse().unwrap();
            v.push((tag, &s[i + 4..i + 4 + n]));
            i += 4 + n;
        }
        v
    }

    #[test]
    fn codigo_pix_valido() {
        let (corpo, crc) = PIX.split_at(PIX.len() - 4);
        assert_eq!(crc16(corpo), crc, "CRC do BR Code");
        let c = campos(PIX);
        let get = |t: &str| c.iter().find(|(k, _)| *k == t).map(|(_, v)| *v);
        assert_eq!(get("00"), Some("01"));
        assert_eq!(get("53"), Some("986"), "real");
        assert_eq!(get("54"), None, "sem valor fixo: quem doa escolhe");
        assert_eq!(
            get("01"),
            None,
            "estático (sem ponto de iniciação dinâmico)"
        );
        let conta = campos(get("26").unwrap());
        assert_eq!(
            conta,
            [("00", "br.gov.bcb.pix"), ("01", CHAVE)],
            "só a chave aleatória"
        );
        assert!(!PIX.contains('@'), "nenhum e-mail no código");
    }

    #[test]
    fn png_embutido_e_um_png() {
        assert_eq!(&QR_PNG[..8], b"\x89PNG\r\n\x1a\n");
        // largura e altura do IHDR: 456 = (49 módulos + 2×4 de borda) × 8
        let w = u32::from_be_bytes(QR_PNG[16..20].try_into().unwrap());
        let h = u32::from_be_bytes(QR_PNG[20..24].try_into().unwrap());
        assert_eq!((w, h), (456, 456));
        assert_eq!(w as i32, LADO_QR * 2);
    }

    #[test]
    fn abertura_so_uma_vez_e_desligavel() {
        assert!(mostrar_na_abertura(false, None));
        assert!(mostrar_na_abertura(false, Some("0")));
        assert!(!mostrar_na_abertura(true, None));
        assert!(!mostrar_na_abertura(false, Some("1")));
    }
}
