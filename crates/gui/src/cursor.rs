//! Cursores de mão do modo mão (arrastar a página).
//!
//! O GTK pede os cursores `grab` e `grabbing` ao tema de cursores. No Linux o tema do sistema
//! tem os dois. No Windows não há tema de cursores no pacote, e o Windows não tem cursor de mão
//! de arrastar (o `IDC_HAND` é a mão de link, com o dedo apontando): o GTK caía num cursor
//! genérico e o modo mão não parecia mão (EP-CPS-61). Lá os dois cursores são desenhados aqui,
//! com cairo, e entregues ao GTK como textura; o nome fica de reserva.

use gtk4 as gtk;

use gtk::prelude::*;

/// Cursor da página, conforme o que o arrasto faz.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cursor {
    /// Seleção de texto.
    Texto,
    /// Modo mão, parado: mão aberta.
    Mao,
    /// Arrastando a página: mão fechada.
    MaoFechada,
}

impl Cursor {
    fn nome(self) -> &'static str {
        match self {
            Cursor::Texto => "text",
            Cursor::Mao => "grab",
            Cursor::MaoFechada => "grabbing",
        }
    }
}

/// Põe o cursor no widget.
pub fn aplicar(widget: &impl IsA<gtk::Widget>, cursor: Cursor) {
    #[cfg(windows)]
    if cursor != Cursor::Texto {
        let desenhado = DESENHADOS.with(|d| d.get(cursor));
        if let Some(c) = desenhado {
            widget.set_cursor(Some(&c));
            return;
        }
    }
    widget.set_cursor_from_name(Some(cursor.nome()));
}

/// Lado do cursor, em pixels: o tamanho padrão dos cursores do Windows a 100%.
#[cfg_attr(not(windows), allow(dead_code))]
const LADO: i32 = 32;

#[cfg(windows)]
thread_local! {
    static DESENHADOS: Desenhados = Desenhados::default();
}

/// Os cursores desenhados, criados no primeiro uso (precisam do display aberto).
#[cfg(windows)]
#[derive(Default)]
struct Desenhados {
    aberta: std::cell::OnceCell<Option<gtk::gdk::Cursor>>,
    fechada: std::cell::OnceCell<Option<gtk::gdk::Cursor>>,
}

#[cfg(windows)]
impl Desenhados {
    fn get(&self, cursor: Cursor) -> Option<gtk::gdk::Cursor> {
        let (celula, fechada) = match cursor {
            Cursor::MaoFechada => (&self.fechada, true),
            _ => (&self.aberta, false),
        };
        celula
            .get_or_init(|| {
                let textura = textura(fechada)?;
                let reserva = gtk::gdk::Cursor::from_name(cursor.nome(), None);
                let (hx, hy) = ponto_ativo();
                Some(gtk::gdk::Cursor::from_texture(
                    &textura,
                    hx,
                    hy,
                    reserva.as_ref(),
                ))
            })
            .clone()
    }
}

/// O centro da palma: é ele que "segura" a página.
#[cfg_attr(not(windows), allow(dead_code))]
fn ponto_ativo() -> (i32, i32) {
    (16, 18)
}

/// Desenha a mão (aberta ou fechada) e devolve os pixels BGRA pré-multiplicados, `LADO`×`LADO`.
#[cfg_attr(not(windows), allow(dead_code))]
fn pixels(fechada: bool) -> Option<Vec<u8>> {
    use gtk::cairo;
    let mut sup = cairo::ImageSurface::create(cairo::Format::ARgb32, LADO, LADO).ok()?;
    {
        let cr = cairo::Context::new(&sup).ok()?;
        cr.set_line_cap(cairo::LineCap::Round);
        // Dedos e polegar: traços grossos de ponta redonda (x, y de cima, y de baixo).
        let dedos: [(f64, f64, f64); 4] = if fechada {
            [
                (10.5, 13.0, 18.0),
                (14.5, 11.5, 18.0),
                (18.5, 11.5, 18.0),
                (22.5, 13.0, 18.0),
            ]
        } else {
            [
                (10.5, 7.0, 18.0),
                (14.5, 4.5, 18.0),
                (18.5, 5.0, 18.0),
                (22.5, 8.0, 18.0),
            ]
        };
        let polegar: ((f64, f64), (f64, f64)) = if fechada {
            ((9.5, 21.0), (7.0, 17.5))
        } else {
            ((9.0, 22.0), (4.5, 15.5))
        };
        let forma = |cr: &cairo::Context, extra: f64| -> Result<(), cairo::Error> {
            cr.set_line_width(3.6 + extra);
            for (x, topo, base) in dedos {
                cr.move_to(x, topo);
                cr.line_to(x, base);
                cr.stroke()?;
            }
            let ((x0, y0), (x1, y1)) = polegar;
            cr.move_to(x0, y0);
            cr.line_to(x1, y1);
            cr.stroke()?;
            // Palma.
            cr.set_line_width(1.0 + extra);
            let (px, py, pl, pa, r) = (8.5, 15.0, 16.0, 13.0, 4.0);
            cr.new_sub_path();
            cr.arc(px + pl - r, py + r, r, -std::f64::consts::FRAC_PI_2, 0.0);
            cr.arc(
                px + pl - r,
                py + pa - r,
                r,
                0.0,
                std::f64::consts::FRAC_PI_2,
            );
            cr.arc(
                px + r,
                py + pa - r,
                r,
                std::f64::consts::FRAC_PI_2,
                std::f64::consts::PI,
            );
            cr.arc(
                px + r,
                py + r,
                r,
                std::f64::consts::PI,
                1.5 * std::f64::consts::PI,
            );
            cr.close_path();
            cr.fill_preserve()?;
            cr.stroke()?;
            Ok(())
        };
        // Contorno preto (a forma toda engrossada), depois o miolo branco por cima: um contorno só,
        // sem riscos entre os dedos e a palma, legível em fundo claro e escuro.
        cr.set_source_rgb(0.0, 0.0, 0.0);
        forma(&cr, 2.4).ok()?;
        cr.set_source_rgb(1.0, 1.0, 1.0);
        forma(&cr, 0.0).ok()?;
        // Separação entre os dedos, para a mão não parecer uma luva.
        cr.set_source_rgb(0.0, 0.0, 0.0);
        cr.set_line_width(0.9);
        for (x, topo, _) in &dedos[1..] {
            let x = x - 2.0;
            cr.move_to(x, topo + 2.0);
            cr.line_to(x, 16.5);
            cr.stroke().ok()?;
        }
    }
    sup.flush();
    let passo = sup.stride() as usize;
    let dados = sup.data().ok()?;
    let largura = LADO as usize * 4;
    let mut saida = Vec::with_capacity(largura * LADO as usize);
    for linha in dados.chunks(passo).take(LADO as usize) {
        saida.extend_from_slice(&linha[..largura]);
    }
    Some(saida)
}

#[cfg(windows)]
fn textura(fechada: bool) -> Option<gtk::gdk::Texture> {
    let bytes = gtk::glib::Bytes::from_owned(pixels(fechada)?);
    // cairo ARGB32 em little-endian = B, G, R, A na memória, pré-multiplicado.
    Some(
        gtk::gdk::MemoryTexture::new(
            LADO,
            LADO,
            gtk::gdk::MemoryFormat::B8g8r8a8Premultiplied,
            &bytes,
            (LADO * 4) as usize,
        )
        .upcast(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alfa(p: &[u8], x: i32, y: i32) -> u8 {
        p[(y * LADO + x) as usize * 4 + 3]
    }

    fn branco(p: &[u8], x: i32, y: i32) -> bool {
        let i = (y * LADO + x) as usize * 4;
        p[i + 3] == 255 && p[i] > 200 && p[i + 1] > 200 && p[i + 2] > 200
    }

    #[test]
    fn as_duas_maos_tem_contorno_miolo_e_cantos_vazios() {
        for fechada in [false, true] {
            let p = pixels(fechada).expect("desenho");
            assert_eq!(p.len(), (LADO * LADO * 4) as usize);
            // O ponto ativo cai no miolo branco da palma.
            let (hx, hy) = ponto_ativo();
            assert!(branco(&p, hx, hy), "palma branca (fechada={fechada})");
            // Fora da mão é transparente: o cursor não vira um quadrado.
            for (x, y) in [(0, 0), (LADO - 1, 0), (LADO - 1, LADO - 1), (0, LADO - 1)] {
                assert_eq!(alfa(&p, x, y), 0, "canto ({x},{y}) transparente");
            }
            // Tem contorno escuro (legível em página branca).
            let escuros = p
                .chunks(4)
                .filter(|c| c[3] == 255 && c[0] < 60 && c[1] < 60 && c[2] < 60)
                .count();
            assert!(escuros > 25, "contorno: {escuros} pixels");
        }
    }

    #[test]
    fn aberta_tem_dedos_mais_altos_que_fechada() {
        let topo = |p: &[u8]| (0..LADO).find(|&y| (0..LADO).any(|x| alfa(p, x, y) > 0));
        let aberta = topo(&pixels(false).unwrap()).unwrap();
        let fechada = topo(&pixels(true).unwrap()).unwrap();
        assert!(aberta + 4 < fechada, "aberta {aberta}, fechada {fechada}");
    }

    #[test]
    #[ignore = "só para ver o desenho: CPS_CURSOR_RAW=pasta"]
    fn despejar() {
        let pasta = std::env::var("CPS_CURSOR_RAW").unwrap();
        for f in [false, true] {
            std::fs::write(format!("{pasta}/mao-{f}.raw"), pixels(f).unwrap()).unwrap();
        }
    }
}
