//! Cores das páginas na tela: modo da página (original, escura, leitura) e ajuste de visão
//! (daltonismo, alto contraste, tons de cinza).
//!
//! Aplicado pela GUI sobre a **cópia** do bitmap que ela já validou (nunca no renderizador, nunca
//! no PDF): o resultado depende só dos pixels e das escolhas do usuário, então é previsível e o
//! documento não tem como influenciar o filtro. A impressão usa os bitmaps sem filtro.
//!
//! Formato: BGRA com alfa pré-multiplicado (o `B8g8r8a8Premultiplied` das texturas).

/// O que o tema escolhido faz com a página.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pagina {
    Original,
    /// Fundo escuro e texto claro, com o matiz preservado (fotos e gráficos continuam
    /// reconhecíveis): inversão + giro de 180° no matiz, comprimida para não usar preto nem
    /// branco puros (menos brilho e menos halo no texto).
    Escura,
    /// Papel quente e tinta marrom, contraste um pouco menor e pouca luz azul.
    Leitura,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Visao {
    #[default]
    Nenhum,
    Protanopia,
    Deuteranopia,
    Tritanopia,
    AltoContraste,
    Cinza,
}

impl Visao {
    pub const TODAS: [Visao; 6] = [
        Visao::Nenhum,
        Visao::Protanopia,
        Visao::Deuteranopia,
        Visao::Tritanopia,
        Visao::AltoContraste,
        Visao::Cinza,
    ];

    /// Identificador estável (preferências e ações do menu).
    pub fn id(self) -> &'static str {
        match self {
            Visao::Nenhum => "nenhum",
            Visao::Protanopia => "protanopia",
            Visao::Deuteranopia => "deuteranopia",
            Visao::Tritanopia => "tritanopia",
            Visao::AltoContraste => "alto-contraste",
            Visao::Cinza => "cinza",
        }
    }

    pub fn de_id(id: &str) -> Option<Visao> {
        Visao::TODAS.into_iter().find(|v| v.id() == id)
    }

    pub fn nome(self) -> &'static str {
        match self {
            Visao::Nenhum => crate::idioma::t("Sem ajuste"),
            Visao::Protanopia => crate::idioma::t("Protanopia (vermelho)"),
            Visao::Deuteranopia => crate::idioma::t("Deuteranopia (verde)"),
            Visao::Tritanopia => crate::idioma::t("Tritanopia (azul/amarelo)"),
            Visao::AltoContraste => crate::idioma::t("Alto contraste"),
            Visao::Cinza => crate::idioma::t("Tons de cinza"),
        }
    }
}

// Escura: tons extremos (fundo e texto) depois da inversão.
const ESCURA_MIN: f32 = 24.0;
const ESCURA_MAX: f32 = 228.0;
// Leitura: tinta e papel (sRGB).
const TINTA: [f32; 3] = [59.0, 47.0, 35.0];
const PAPEL: [f32; 3] = [244.0, 236.0, 216.0];
/// Quanto da cor original sobrevive no modo leitura (destaques continuam visíveis).
const LEITURA_COR: f32 = 0.35;

/// Matrizes de simulação de dicromacia em RGB linear, severidade total
/// (Machado, Oliveira e Fernandes, 2009).
const SIM_PROTAN: [[f32; 3]; 3] = [
    [0.152_286, 1.052_583, -0.204_868],
    [0.114_503, 0.786_281, 0.099_216],
    [-0.003_882, -0.048_116, 1.051_998],
];
const SIM_DEUTAN: [[f32; 3]; 3] = [
    [0.367_322, 0.860_646, -0.227_968],
    [0.280_085, 0.672_501, 0.047_413],
    [-0.011_820, 0.042_940, 0.968_881],
];
const SIM_TRITAN: [[f32; 3]; 3] = [
    [1.255_528, -0.076_749, -0.178_779],
    [-0.078_411, 0.930_809, 0.147_602],
    [0.004_733, 0.691_367, 0.303_900],
];
/// Para onde vai a diferença que a pessoa não percebe (Fidaner et al.): vermelho/verde vira
/// variação de verde e azul; azul/amarelo vira variação de vermelho e verde.
const DESLOCA_VERM_VERDE: [[f32; 3]; 3] = [[0.0, 0.0, 0.0], [0.7, 1.0, 0.0], [0.7, 0.0, 1.0]];
const DESLOCA_AZUL: [[f32; 3]; 3] = [[1.0, 0.0, 0.7], [0.0, 1.0, 0.7], [0.0, 0.0, 0.0]];

/// Entradas do cache de cores (PDFs repetem poucas cores: fundo, texto e o antisserrilhado).
const CACHE: usize = 4096;

pub struct Filtro {
    pagina: Pagina,
    visao: Visao,
    para_linear: [f32; 256],
}

impl Filtro {
    pub fn novo(pagina: Pagina, visao: Visao) -> Filtro {
        let mut para_linear = [0.0; 256];
        for (i, v) in para_linear.iter_mut().enumerate() {
            let c = i as f32 / 255.0;
            *v = if c <= 0.040_45 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            };
        }
        Filtro {
            pagina,
            visao,
            para_linear,
        }
    }

    /// Não muda nada: o bitmap pode ir direto para a textura.
    pub fn identidade(&self) -> bool {
        self.pagina == Pagina::Original && self.visao == Visao::Nenhum
    }

    /// Aplica o filtro no lugar. `dados` tem `altura` linhas de `stride` bytes.
    pub fn aplicar(&self, dados: &mut [u8], largura: u32, altura: u32, stride: u32) {
        if self.identidade() {
            return;
        }
        let (largura, stride) = (largura as usize, stride as usize);
        let mut cache: Vec<(u32, [u8; 3])> = vec![(u32::MAX, [0; 3]); CACHE];
        for linha in dados.chunks_mut(stride).take(altura as usize) {
            for px in linha.as_chunks_mut::<4>().0.iter_mut().take(largura) {
                let a = px[3];
                if a == 0 {
                    continue;
                }
                // Sai do pré-multiplicado só quando há transparência (páginas são opacas).
                let (b, g, r) = if a == 255 {
                    (px[0], px[1], px[2])
                } else {
                    let d = |c: u8| {
                        ((u32::from(c) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8
                    };
                    (d(px[0]), d(px[1]), d(px[2]))
                };
                let chave = u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b);
                let indice = ((chave ^ (chave >> 12)) as usize) % CACHE;
                let [nr, ng, nb] = if cache[indice].0 == chave {
                    cache[indice].1
                } else {
                    let novo = self.cor(r, g, b);
                    cache[indice] = (chave, novo);
                    novo
                };
                if a == 255 {
                    px[0] = nb;
                    px[1] = ng;
                    px[2] = nr;
                } else {
                    let m = |c: u8| ((u32::from(c) * u32::from(a) + 127) / 255) as u8;
                    px[0] = m(nb);
                    px[1] = m(ng);
                    px[2] = m(nr);
                }
            }
        }
    }

    /// Uma cor sRGB pelo filtro inteiro: primeiro o modo da página, depois o ajuste de visão.
    pub fn cor(&self, r: u8, g: u8, b: u8) -> [u8; 3] {
        let mut c = [f32::from(r), f32::from(g), f32::from(b)];
        c = match self.pagina {
            Pagina::Original => c,
            Pagina::Escura => escura(c),
            Pagina::Leitura => leitura(c),
        };
        c = match self.visao {
            Visao::Nenhum => c,
            Visao::Protanopia => self.daltonizar(c, &SIM_PROTAN, &DESLOCA_VERM_VERDE),
            Visao::Deuteranopia => self.daltonizar(c, &SIM_DEUTAN, &DESLOCA_VERM_VERDE),
            Visao::Tritanopia => self.daltonizar(c, &SIM_TRITAN, &DESLOCA_AZUL),
            Visao::AltoContraste => {
                let v = ((luma(c) - 128.0) * 2.0 + 128.0).clamp(0.0, 255.0);
                [v; 3]
            }
            Visao::Cinza => [luma(c); 3],
        };
        c.map(|v| v.round().clamp(0.0, 255.0) as u8)
    }

    fn linear(&self, v: f32) -> f32 {
        self.para_linear[v.round().clamp(0.0, 255.0) as usize]
    }

    fn daltonizar(&self, c: [f32; 3], sim: &[[f32; 3]; 3], desloca: &[[f32; 3]; 3]) -> [f32; 3] {
        let lin = c.map(|v| self.linear(v));
        let simulada = multiplicar(sim, lin);
        let erro = [
            lin[0] - simulada[0],
            lin[1] - simulada[1],
            lin[2] - simulada[2],
        ];
        let ajuste = multiplicar(desloca, erro);
        [0, 1, 2].map(|i| para_srgb((lin[i] + ajuste[i]).clamp(0.0, 1.0)))
    }
}

fn multiplicar(m: &[[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|i| m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2])
}

fn para_srgb(l: f32) -> f32 {
    let c = if l <= 0.003_130_8 {
        l * 12.92
    } else {
        1.055 * l.powf(1.0 / 2.4) - 0.055
    };
    c * 255.0
}

/// Luma Rec. 709 sobre os valores sRGB (aproximação usual, boa para tons de cinza).
fn luma(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

fn escura(c: [f32; 3]) -> [f32; 3] {
    let inv = c.map(|v| 255.0 - v);
    // Matriz de `hue-rotate(180deg)` (Filter Effects, W3C): devolve o matiz original depois da
    // inversão. Cinzas ficam cinzas (cada linha soma 1).
    let m = [
        [-0.574, 1.430, 0.144],
        [0.426, 0.430, 0.144],
        [0.426, 1.430, -0.856],
    ];
    multiplicar(&m, inv)
        .map(|v| ESCURA_MIN + v.clamp(0.0, 255.0) * (ESCURA_MAX - ESCURA_MIN) / 255.0)
}

fn leitura(c: [f32; 3]) -> [f32; 3] {
    let l = luma(c);
    let t = l / 255.0;
    [0, 1, 2].map(|i| TINTA[i] + (PAPEL[i] - TINTA[i]) * t + (c[i] - l) * LEITURA_COR)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BRANCO: (u8, u8, u8) = (255, 255, 255);
    const PRETO: (u8, u8, u8) = (0, 0, 0);

    fn cor(f: &Filtro, (r, g, b): (u8, u8, u8)) -> [u8; 3] {
        f.cor(r, g, b)
    }

    #[test]
    fn original_sem_visao_nao_toca_nos_bytes() {
        let f = Filtro::novo(Pagina::Original, Visao::Nenhum);
        assert!(f.identidade());
        let mut dados = vec![10, 20, 30, 255, 1, 2, 3, 128];
        let antes = dados.clone();
        f.aplicar(&mut dados, 2, 1, 8);
        assert_eq!(dados, antes);
    }

    #[test]
    fn escura_troca_fundo_e_texto_sem_extremos_e_mantem_o_matiz() {
        let f = Filtro::novo(Pagina::Escura, Visao::Nenhum);
        let fundo = cor(&f, BRANCO);
        let texto = cor(&f, PRETO);
        assert_eq!(fundo, [24, 24, 24]);
        assert_eq!(texto, [228, 228, 228]);
        // Vermelho continua avermelhado (só mais claro), em vez de virar ciano.
        let [r, g, b] = cor(&f, (200, 30, 30));
        assert!(r > g + 40 && r > b + 40, "{r} {g} {b}");
    }

    #[test]
    fn leitura_vira_papel_quente_e_tinta_marrom() {
        let f = Filtro::novo(Pagina::Leitura, Visao::Nenhum);
        assert_eq!(cor(&f, BRANCO), [244, 236, 216]);
        assert_eq!(cor(&f, PRETO), [59, 47, 35]);
        // Pouco azul: o papel tem menos azul que vermelho.
        let [r, _, b] = cor(&f, BRANCO);
        assert!(b < r);
    }

    #[test]
    fn daltonismo_nao_altera_cinzas_nem_texto() {
        for v in [Visao::Protanopia, Visao::Deuteranopia, Visao::Tritanopia] {
            let f = Filtro::novo(Pagina::Original, v);
            for cinza in [0u8, 64, 128, 200, 255] {
                let [r, g, b] = cor(&f, (cinza, cinza, cinza));
                for canal in [r, g, b] {
                    assert!(canal.abs_diff(cinza) <= 3, "{v:?} {cinza}: {r} {g} {b}");
                }
            }
        }
    }

    /// Quanto duas cores ficam distintas para quem tem a deficiência (distância depois da
    /// simulação, em RGB linear).
    fn distancia_percebida(f: &Filtro, sim: &[[f32; 3]; 3], a: [u8; 3], b: [u8; 3]) -> f32 {
        let ver = |c: [u8; 3]| multiplicar(sim, c.map(|v| f.linear(f32::from(v))));
        let (x, y) = (ver(a), ver(b));
        (0..3).map(|i| (x[i] - y[i]).powi(2)).sum::<f32>().sqrt()
    }

    #[test]
    fn correcao_vermelho_verde_separa_o_que_a_pessoa_confundia() {
        // Vermelho e verde de gráfico, quase iguais para quem tem deuteranopia.
        let (verm, verde) = ([200, 60, 50], [80, 150, 60]);
        let neutro = Filtro::novo(Pagina::Original, Visao::Nenhum);
        let f = Filtro::novo(Pagina::Original, Visao::Deuteranopia);
        let antes = distancia_percebida(&neutro, &SIM_DEUTAN, verm, verde);
        let depois = distancia_percebida(
            &neutro,
            &SIM_DEUTAN,
            f.cor(verm[0], verm[1], verm[2]),
            f.cor(verde[0], verde[1], verde[2]),
        );
        assert!(depois > antes * 1.3, "antes {antes}, depois {depois}");
    }

    #[test]
    fn alto_contraste_empurra_para_os_extremos_e_cinza_tira_a_cor() {
        let f = Filtro::novo(Pagina::Original, Visao::AltoContraste);
        assert_eq!(cor(&f, (60, 60, 60)), [0, 0, 0]);
        assert_eq!(cor(&f, (200, 200, 200)), [255, 255, 255]);
        let c = Filtro::novo(Pagina::Original, Visao::Cinza);
        let [r, g, b] = cor(&c, (200, 30, 30));
        assert!(r == g && g == b);
        // Escura + alto contraste: texto branco em fundo preto.
        let e = Filtro::novo(Pagina::Escura, Visao::AltoContraste);
        assert_eq!(cor(&e, BRANCO), [0, 0, 0]);
        assert_eq!(cor(&e, PRETO), [255, 255, 255]);
    }

    #[test]
    fn aplicar_respeita_stride_bgra_e_transparencia() {
        let f = Filtro::novo(Pagina::Escura, Visao::Nenhum);
        // 1 pixel útil por linha + 4 bytes de sobra no stride, 2 linhas.
        let mut dados = vec![
            255, 255, 255, 255, 9, 9, 9, 9, // branco opaco + sobra
            0, 0, 0, 0, 7, 7, 7, 7, // transparente + sobra
        ];
        f.aplicar(&mut dados, 1, 2, 8);
        assert_eq!(&dados[0..4], &[24, 24, 24, 255]);
        assert_eq!(&dados[4..8], &[9, 9, 9, 9], "sobra do stride intocada");
        assert_eq!(&dados[8..12], &[0, 0, 0, 0], "transparente intocado");
        // Meio transparente: continua pré-multiplicado (nenhum canal acima do alfa).
        let mut meio = vec![128, 128, 128, 128];
        f.aplicar(&mut meio, 1, 1, 4);
        assert!(meio[..3].iter().all(|&c| c <= 128), "{meio:?}");
    }

    #[test]
    fn ids_de_visao_vao_e_voltam() {
        for v in Visao::TODAS {
            assert_eq!(Visao::de_id(v.id()), Some(v));
        }
        assert_eq!(Visao::de_id("outro"), None);
    }
}
