//! `GtkFixed` que desenha os filhos alinhados à grade de pixels físicos.
//!
//! Os tiles da página são renderizados em pixels físicos (zoom × escala do monitor) e exibidos
//! com escala `1/escala`, para que cada texel cubra exatamente um pixel físico. Isso só vale se
//! a origem da página também cair num pixel físico inteiro, o que em escala fracionária quase
//! nunca acontece: a página centralizada em x lógico 470 com escala 1,25 começa em 587,5 px, e
//! cada passo de rolagem de 1 px lógico anda 1,25 px. Medido no sway (escala 1,25):
//! - renderizador `cairo`/`gl` com filtro linear: meio pixel vira borrão em todo o texto;
//! - `ngl`: cada tile arredonda a origem para um lado, deixando costuras de 1 px entre tiles.
//!
//! Na hora do desenho (quando a posição final já é conhecida) este widget mede onde sua origem
//! cai no buffer da superfície e desloca o conteúdo pela fração que falta até o pixel físico
//! mais próximo (no máximo ½ pixel físico, imperceptível). O widget de fora continua com a
//! mesma geometria lógica, de modo que seleção, achados e rolagem não mudam.
//!
//! A posição só muda quando um ancestral se move (rolagem, redimensionar a janela); como o GTK
//! reaproveita o nó de renderização de um widget que não foi invalidado, quem rola a vista
//! deve chamar `queue_draw` (ver `Tela::atualizar_visivel`).

use gtk4 as gtk;

use gtk::subclass::prelude::*;
use gtk::{glib, graphene, prelude::*};

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct FixedAlinhado;

    #[glib::object_subclass]
    impl ObjectSubclass for FixedAlinhado {
        const NAME: &'static str = "CpsFixedAlinhado";
        type Type = super::FixedAlinhado;
        type ParentType = gtk::Fixed;
    }

    impl ObjectImpl for FixedAlinhado {}

    impl WidgetImpl for FixedAlinhado {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let (dx, dy) = self.obj().fracao_ate_pixel();
            if dx == 0.0 && dy == 0.0 {
                self.parent_snapshot(snapshot);
                return;
            }
            snapshot.save();
            snapshot.translate(&graphene::Point::new(dx, dy));
            self.parent_snapshot(snapshot);
            snapshot.restore();
        }
    }

    impl FixedImpl for FixedAlinhado {}
}

glib::wrapper! {
    pub struct FixedAlinhado(ObjectSubclass<imp::FixedAlinhado>)
        @extends gtk::Fixed, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for FixedAlinhado {
    fn default() -> Self {
        glib::Object::new()
    }
}

impl FixedAlinhado {
    /// Deslocamento, em px lógicos, que leva a origem deste widget ao pixel físico mais próximo.
    fn fracao_ate_pixel(&self) -> (f32, f32) {
        let Some(nativo) = self.native() else {
            return (0.0, 0.0);
        };
        let Some(superficie) = nativo.surface() else {
            return (0.0, 0.0);
        };
        let escala = superficie.scale();
        if !escala.is_finite() || escala <= 0.0 {
            return (0.0, 0.0);
        }
        let Some(p) = self.compute_point(&nativo, &graphene::Point::new(0.0, 0.0)) else {
            return (0.0, 0.0);
        };
        // Coordenadas do nativo → superfície (sombras/bordas da decoração no lado do cliente).
        let (sx, sy) = nativo.surface_transform();
        Self::correcao(f64::from(p.x()) + sx, f64::from(p.y()) + sy, escala)
    }

    /// Para uma origem `(x, y)` em px lógicos da superfície com `escala` px físicos por lógico,
    /// devolve o deslocamento lógico até o pixel físico mais próximo.
    pub fn correcao(x: f64, y: f64, escala: f64) -> (f32, f32) {
        let ajuste = |v: f64| {
            let fisico = v * escala;
            ((fisico.round() - fisico) / escala) as f32
        };
        (ajuste(x), ajuste(y))
    }
}

#[cfg(test)]
mod tests {
    use super::FixedAlinhado;

    #[test]
    fn origem_fracionaria_vai_ao_pixel_fisico_mais_proximo() {
        // 470 lógicos × 1,25 = 587,5 físicos: arredonda para 588 → +0,5 físico = +0,4 lógico.
        let (dx, dy) = FixedAlinhado::correcao(470.0, 72.0, 1.25);
        assert!((dx - 0.4).abs() < 1e-6, "dx = {dx}");
        assert_eq!(dy, 0.0); // 72 × 1,25 = 90, já inteiro
        // 471 × 1,25 = 588,75 → 589: +0,25 físico = +0,2 lógico.
        let (dx, _) = FixedAlinhado::correcao(471.0, 0.0, 1.25);
        assert!((dx - 0.2).abs() < 1e-6, "dx = {dx}");
    }

    #[test]
    fn escala_inteira_e_origem_inteira_nao_deslocam() {
        for escala in [1.0, 2.0, 3.0] {
            assert_eq!(FixedAlinhado::correcao(470.0, 133.0, escala), (0.0, 0.0));
        }
    }

    #[test]
    fn correcao_nunca_passa_de_meio_pixel_fisico() {
        for escala in [1.0, 1.25, 1.5, 1.75, 2.0, 2.25] {
            for i in 0..2000 {
                let v = f64::from(i) * 0.37;
                let (dx, _) = FixedAlinhado::correcao(v, 0.0, escala);
                assert!(f64::from(dx.abs()) * escala <= 0.5 + 1e-6);
                let fisico = (v + f64::from(dx)) * escala;
                assert!(
                    (fisico - fisico.round()).abs() < 1e-3,
                    "v={v} escala={escala}"
                );
            }
        }
    }
}
