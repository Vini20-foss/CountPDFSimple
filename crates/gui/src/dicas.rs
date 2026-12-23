//! Dicas de uso ao passar o mouse, em duas camadas:
//!
//! 1. **Cartão** depois de `ATRASO` com o mouse **parado** sobre o controle: nome, atalho, o que
//!    ele faz e como usar. Em regiões grandes (área da página, miniaturas) o cartão aparece **uma
//!    vez por sessão**, para não atrapalhar a leitura.
//! 2. **Rótulo rápido** (tooltip do sistema: nome e atalho) só com as dicas **desligadas**. Com
//!    as duas ligadas, o tooltip ficava atrás do cartão no Windows (o backend Win32 não o esconde
//!    ao desligar `has_tooltip`), e o cartão já diz tudo o que ele diria.
//!
//! Segurança: todo texto é constante do próprio programa, exibido como texto puro (sem markup).
//! Nada vindo do PDF ou do renderizador passa por aqui. O cartão não recebe foco nem cliques
//! (`can_target = false`), então não intercepta o que o usuário faz.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use gtk::glib;
use gtk::prelude::*;
use gtk4 as gtk;

use crate::idioma::{n_, t};

/// Rastro de eventos das dicas no stderr, só com `CPS_DEPURAR_DICAS=1` (nomes de evento, id da
/// dica e coordenadas; nada do documento). Serve para diagnosticar backends (Win32, X11) no CI.
fn depurar(evento: &str, dica: &Dica, detalhe: std::fmt::Arguments<'_>) {
    thread_local! {
        static LIGADO: bool = std::env::var_os("CPS_DEPURAR_DICAS").is_some_and(|v| v == "1");
    }
    if LIGADO.with(|l| *l) {
        eprintln!("dicas: {evento} {} {detalhe}", dica.id);
    }
}

/// Mouse parado por este tempo mostra o cartão ("alguns segundos", sem ser lento).
pub const ATRASO: Duration = Duration::from_millis(1500);

/// O cartão some sozinho depois deste tempo, como as dicas do Windows.
pub const DURACAO: Duration = Duration::from_secs(10);

/// Texto de uma dica. Regras de redação (testadas abaixo): título curto, frases que começam com
/// verbo, sem repetir o óbvio do título, e o atalho só quando ele existe de verdade no app.
#[derive(Debug)]
pub struct Dica {
    /// Identificador estável (para "já mostrada nesta sessão").
    pub id: &'static str,
    pub titulo: &'static str,
    pub funcao: &'static str,
    pub como: &'static str,
    pub atalho: Option<&'static str>,
    /// Região grande: cartão só uma vez por sessão e sem rótulo rápido.
    pub regiao: bool,
}

impl Dica {
    /// Texto do rótulo rápido e da descrição acessível (leitores de tela).
    pub fn rotulo(&self) -> String {
        match self.atalho {
            Some(atalho) => format!("{} ({atalho})", t(self.titulo)),
            None => t(self.titulo).to_string(),
        }
    }
}

pub const ABRIR: Dica = Dica {
    id: "abrir",
    titulo: n_("Abrir PDF"),
    funcao: n_("Escolhe um arquivo PDF do computador para ler."),
    como: n_("Clique e selecione o arquivo na janela que aparecer."),
    atalho: Some("Ctrl+O"),
    regiao: false,
};
pub const ANTERIOR: Dica = Dica {
    id: "anterior",
    titulo: n_("Página anterior"),
    funcao: n_("Volta uma página no documento."),
    como: n_("Clique, ou use a seta para a esquerda do teclado."),
    atalho: Some("←"),
    regiao: false,
};
pub const PROXIMA: Dica = Dica {
    id: "proxima",
    titulo: n_("Próxima página"),
    funcao: n_("Avança uma página no documento."),
    como: n_("Clique, ou use a seta para a direita do teclado."),
    atalho: Some("→"),
    regiao: false,
};
pub const MODO_MAO: Dica = Dica {
    id: "modo_mao",
    titulo: n_("Modo mão"),
    funcao: n_("Alterna entre mover a página e selecionar texto."),
    como: n_(
        "Ligado, arraste para mover a página. Desligado, arraste sobre o texto para selecionar.",
    ),
    atalho: None,
    regiao: false,
};
pub const COPIAR: Dica = Dica {
    id: "copiar",
    titulo: n_("Copiar texto"),
    funcao: n_("Copia o texto selecionado para colar em outro programa."),
    como: n_("Arraste sobre o texto da página para selecioná-lo e clique aqui."),
    atalho: Some("Ctrl+C"),
    regiao: false,
};
pub const PAGINA: Dica = Dica {
    id: "pagina",
    titulo: n_("Ir para a página"),
    funcao: n_("Mostra a página atual e leva você a qualquer outra."),
    como: n_("Digite o número da página e pressione Enter. Home e End vão à primeira e à última."),
    atalho: None,
    regiao: false,
};
pub const ZOOM_MENOS: Dica = Dica {
    id: "zoom_menos",
    titulo: n_("Diminuir zoom"),
    funcao: n_("Afasta a página para ver mais conteúdo de uma vez."),
    como: n_("Clique, ou segure Ctrl e gire a roda do mouse para baixo."),
    atalho: Some("Ctrl+−"),
    regiao: false,
};
pub const ZOOM_MAIS: Dica = Dica {
    id: "zoom_mais",
    titulo: n_("Aumentar zoom"),
    funcao: n_("Aproxima a página para ler detalhes."),
    como: n_("Clique, ou segure Ctrl e gire a roda do mouse para cima."),
    atalho: Some("Ctrl++"),
    regiao: false,
};
pub const AJUSTAR: Dica = Dica {
    id: "ajustar",
    titulo: n_("Ajustar à largura"),
    funcao: n_("Faz a página ocupar toda a largura da janela."),
    como: n_("Clique uma vez. Para voltar ao tamanho real, use Ctrl+0."),
    atalho: None,
    regiao: false,
};
pub const PAINEL: Dica = Dica {
    id: "painel",
    titulo: n_("Painel lateral"),
    funcao: n_("Mostra as miniaturas das páginas e a busca no documento."),
    como: n_("Clique para abrir ou fechar. Ctrl+F abre o painel já na busca."),
    atalho: Some("Ctrl+B"),
    regiao: false,
};
pub const MENU: Dica = Dica {
    id: "menu",
    titulo: n_("Mais opções"),
    funcao: n_("Reúne a lista de atalhos, informações do programa e as dicas."),
    como: n_("Clique para abrir o menu e escolha uma opção."),
    atalho: None,
    regiao: false,
};
pub const BUSCA: Dica = Dica {
    id: "busca",
    titulo: n_("Buscar no documento"),
    funcao: n_("Encontra uma palavra em todas as páginas e destaca onde ela aparece."),
    como: n_(
        "Digite o termo; os resultados aparecem enquanto você digita. Clique em um para ir até ele.",
    ),
    atalho: Some("Ctrl+F"),
    regiao: false,
};
pub const AREA_PAGINA: Dica = Dica {
    id: "area_pagina",
    titulo: n_("Área de leitura"),
    funcao: n_("Mostra o documento aberto."),
    como: n_(
        "Role com a roda do mouse, use Ctrl+roda para zoom e arraste sobre o texto para selecionar.",
    ),
    atalho: None,
    regiao: true,
};
pub const MINIATURAS: Dica = Dica {
    id: "miniaturas",
    titulo: n_("Miniaturas"),
    funcao: n_(
        "Mostra cada página em tamanho pequeno; as que têm resultados da busca ficam marcadas.",
    ),
    como: n_("Clique em uma página para ir até ela."),
    atalho: None,
    regiao: true,
};

/// Todas as dicas (para os testes de redação).
#[cfg(test)]
pub const TODAS: &[&Dica] = &[
    &ABRIR,
    &ANTERIOR,
    &PROXIMA,
    &MODO_MAO,
    &COPIAR,
    &PAGINA,
    &ZOOM_MENOS,
    &ZOOM_MAIS,
    &AJUSTAR,
    &PAINEL,
    &MENU,
    &BUSCA,
    &AREA_PAGINA,
    &MINIATURAS,
];

/// Estado compartilhado: ligado/desligado e regiões já explicadas nesta sessão.
#[derive(Debug, Default)]
pub struct Dicas {
    ativas: Cell<bool>,
    /// Controles e seus rótulos rápidos, para ligar/desligar o tooltip junto com as dicas.
    rotulos: RefCell<Vec<(glib::WeakRef<gtk::Widget>, String)>>,
    regioes_vistas: RefCell<HashSet<&'static str>>,
}

impl Dicas {
    pub fn new(ativas: bool) -> Rc<Self> {
        Rc::new(Dicas {
            ativas: Cell::new(ativas),
            rotulos: RefCell::default(),
            regioes_vistas: RefCell::default(),
        })
    }

    pub fn ativas(&self) -> bool {
        self.ativas.get()
    }

    pub fn definir_ativas(&self, ativas: bool) {
        self.ativas.set(ativas);
        for (widget, rotulo) in self.rotulos.borrow().iter() {
            if let Some(w) = widget.upgrade() {
                aplicar_rotulo(&w, rotulo, ativas);
            }
        }
    }

    /// Decide se o cartão deve aparecer agora (puro, testável).
    pub fn deve_mostrar(&self, dica: &Dica) -> bool {
        self.ativas.get() && !(dica.regiao && self.regioes_vistas.borrow().contains(dica.id))
    }

    fn marcar_mostrada(&self, dica: &Dica) {
        if dica.regiao {
            self.regioes_vistas.borrow_mut().insert(dica.id);
        }
    }
}

/// Tooltip do sistema só quando as dicas estão desligadas (ver o topo do módulo).
fn aplicar_rotulo(widget: &gtk::Widget, rotulo: &str, dicas_ativas: bool) {
    widget.set_tooltip_text((!dicas_ativas).then_some(rotulo));
}

/// Liga a dica a um widget: rótulo rápido, descrição acessível e cartão após `ATRASO` parado.
///
/// O cartão vira **filho** de `widget`. Nunca anexe a um contêiner cujos filhos o app percorre ou
/// remove um a um (ex.: a `ListBox` das miniaturas): o filho extra quebra esses laços. Anexe ao
/// contêiner de fora (a rolagem em volta). Encontrado no teste visual: 2,7 milhões de avisos
/// "Tried to remove non-child" em segundos.
pub fn anexar(widget: &impl IsA<gtk::Widget>, dica: &'static Dica, dicas: &Rc<Dicas>) {
    let widget = widget.as_ref().clone();
    if !dica.regiao {
        let rotulo = dica.rotulo();
        aplicar_rotulo(&widget, &rotulo, dicas.ativas());
        dicas
            .rotulos
            .borrow_mut()
            .push((widget.downgrade(), rotulo));
    }
    widget.update_property(&[gtk::accessible::Property::Description(&format!(
        "{} {}",
        t(dica.funcao),
        t(dica.como)
    ))]);

    let cartao = montar_cartao(dica);
    cartao.set_parent(&widget);
    let c = cartao.clone();
    widget.connect_destroy(move |_| c.unparent());

    let temporizador: Rc<RefCell<Option<glib::SourceId>>> = Rc::default();
    let cancelar = {
        let temporizador = temporizador.clone();
        move || {
            if let Some(id) = temporizador.borrow_mut().take() {
                id.remove();
            }
        }
    };
    let reiniciar = {
        let temporizador = temporizador.clone();
        let cancelar = cancelar.clone();
        let cartao = cartao.clone();
        let dicas = dicas.clone();
        let widget = widget.clone();
        move |x: f64, y: f64| {
            cancelar();
            if cartao.is_visible() || !dicas.deve_mostrar(dica) {
                return;
            }
            let cartao = cartao.clone();
            let dicas = dicas.clone();
            let widget = widget.clone();
            let t = temporizador.clone();
            let id = glib::timeout_add_local_once(ATRASO, move || {
                t.borrow_mut().take();
                if !dicas.deve_mostrar(dica) || !widget.is_mapped() {
                    depurar(
                        "prazo-ignorado",
                        dica,
                        format_args!("mapeado={}", widget.is_mapped()),
                    );
                    return;
                }
                depurar("mostrar", dica, format_args!("x={x:.0} y={y:.0}"));
                dicas.marcar_mostrada(dica);
                // Regiões grandes: o cartão aponta para onde o mouse está, não para o meio, mas
                // com folga. Se nascesse sob o ponteiro, a janela do cartão geraria um "saiu" na
                // janela principal e ele se fecharia na hora (visto no X11).
                if dica.regiao {
                    let ponto = gtk::gdk::Rectangle::new(x as i32 - 1, y as i32 - 14, 2, 28);
                    cartao.set_pointing_to(Some(&ponto));
                }
                cartao.popup();
                let cartao = cartao.clone();
                glib::timeout_add_local_once(DURACAO, move || {
                    if cartao.is_visible() {
                        cartao.popdown();
                    }
                });
            });
            *temporizador.borrow_mut() = Some(id);
        }
    };
    let esconder = {
        let cancelar = cancelar.clone();
        let cartao = cartao.clone();
        move || {
            cancelar();
            if cartao.is_visible() {
                depurar("esconder", dica, format_args!(""));
                cartao.popdown();
            }
        }
    };

    let movimento = gtk::EventControllerMotion::new();
    let r = reiniciar.clone();
    // Regiões só contam com movimento real: o "enter" sintético de quando a janela abre já com o
    // ponteiro em cima gastaria a única exibição da sessão sem o usuário ter pedido nada.
    movimento.connect_enter(move |_, x, y| {
        depurar("entrou", dica, format_args!("x={x:.0} y={y:.0}"));
        if !dica.regiao {
            r(x, y);
        }
    });
    let r = reiniciar.clone();
    let cartao_mov = cartao.clone();
    let ultima = Rc::new(Cell::new((f64::NAN, f64::NAN)));
    movimento.connect_motion(move |_, x, y| {
        // Mouse andando: recomeça a contagem. Se o cartão já está aberto, um movimento maior que
        // alguns pixels o fecha, como no Windows.
        let (ux, uy) = ultima.replace((x, y));
        depurar("moveu", dica, format_args!("x={x:.0} y={y:.0}"));
        if cartao_mov.is_visible() {
            if (x - ux).abs() + (y - uy).abs() > 12.0 {
                depurar("fechar-por-movimento", dica, format_args!(""));
                cartao_mov.popdown();
            }
            return;
        }
        // Regiões: só deslocamento real conta. O Win32 manda "movimento" sem o mouse ter se
        // mexido quando a janela aparece sob o ponteiro, e isso gastava a única exibição da
        // sessão antes de o usuário fazer qualquer coisa (visto no CI com Windows 11).
        if dica.regiao && !deslocamento_real((ux, uy), (x, y)) {
            return;
        }
        r(x, y);
    });
    let e = esconder.clone();
    let w = widget.clone();
    let c = cartao.clone();
    movimento.connect_leave(move |_| {
        // O cartão é uma janela à parte: ao aparecer, alguns sistemas (X11) mandam um "saiu" à
        // janela principal sem o ponteiro ter se mexido. Só fecha se ele saiu de verdade.
        let dentro = ponteiro_dentro(&w);
        depurar(
            "saiu",
            dica,
            format_args!("cartao_visivel={} ponteiro_dentro={dentro}", c.is_visible()),
        );
        if c.is_visible() && dentro {
            return;
        }
        e()
    });
    widget.add_controller(movimento);

    // Clique, rolagem ou tecla: o usuário está agindo, a dica sai do caminho.
    let clique = gtk::GestureClick::new();
    clique.set_button(0);
    clique.set_propagation_phase(gtk::PropagationPhase::Capture);
    let e = esconder.clone();
    clique.connect_pressed(move |_, _, _, _| e());
    widget.add_controller(clique);

    let rolagem = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::BOTH_AXES);
    rolagem.set_propagation_phase(gtk::PropagationPhase::Capture);
    let e = esconder.clone();
    rolagem.connect_scroll(move |_, _, _| {
        e();
        glib::Propagation::Proceed
    });
    widget.add_controller(rolagem);
}

/// Houve deslocamento de verdade desde o último evento? A primeira posição (`NaN`) só é
/// registrada; repetições na mesma posição não contam.
fn deslocamento_real(anterior: (f64, f64), atual: (f64, f64)) -> bool {
    let (ax, ay) = anterior;
    let (x, y) = atual;
    ax.is_finite() && ay.is_finite() && (x - ax).abs() + (y - ay).abs() >= 2.0
}

/// O ponteiro está, de fato, sobre `widget`? (consulta a posição real, não o último evento)
fn ponteiro_dentro(widget: &gtk::Widget) -> bool {
    let Some(native) = widget.native() else {
        return false;
    };
    let Some(superficie) = native.surface() else {
        return false;
    };
    let Some(ponteiro) = widget.display().default_seat().and_then(|s| s.pointer()) else {
        return false;
    };
    let Some((sx, sy, _)) = superficie.device_position(&ponteiro) else {
        return false;
    };
    let (tx, ty) = native.surface_transform();
    let ponto = gtk::graphene::Point::new((sx - tx) as f32, (sy - ty) as f32);
    native
        .compute_point(widget, &ponto)
        .is_some_and(|p| widget.contains(f64::from(p.x()), f64::from(p.y())))
}

fn montar_cartao(dica: &Dica) -> gtk::Popover {
    let caixa = gtk::Box::new(gtk::Orientation::Vertical, 4);
    caixa.add_css_class("dica-cartao");

    let topo = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let titulo = rotulo_texto(t(dica.titulo), "dica-titulo");
    titulo.set_hexpand(true);
    topo.append(&titulo);
    if let Some(atalho) = dica.atalho {
        topo.append(&rotulo_texto(atalho, "dica-atalho"));
    }
    caixa.append(&topo);
    caixa.append(&rotulo_texto(t(dica.funcao), "dica-funcao"));
    caixa.append(&rotulo_texto(t(dica.como), "dica-como"));

    let cartao = gtk::Popover::new();
    cartao.add_css_class("dica");
    cartao.set_child(Some(&caixa));
    cartao.set_autohide(false);
    cartao.set_has_arrow(true);
    cartao.set_position(gtk::PositionType::Bottom);
    // Não toma foco nem cliques: aparece sob o mouse sem disparar "saiu do controle".
    cartao.set_can_focus(false);
    cartao.set_can_target(false);
    cartao
}

/// Rótulo de texto puro (sem markup), com quebra de linha e largura de leitura confortável.
fn rotulo_texto(texto: &str, classe: &str) -> gtk::Label {
    let rotulo = gtk::Label::new(Some(texto));
    rotulo.set_use_markup(false);
    rotulo.set_wrap(true);
    rotulo.set_max_width_chars(42);
    rotulo.set_xalign(0.0);
    rotulo.add_css_class(classe);
    rotulo
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn textos_seguem_as_regras_de_redacao() {
        let mut ids = HashSet::new();
        for d in TODAS {
            assert!(ids.insert(d.id), "id repetido: {}", d.id);
            assert!(
                !d.titulo.is_empty() && d.titulo.chars().count() <= 24,
                "{}",
                d.id
            );
            for frase in [d.funcao, d.como] {
                let n = frase.chars().count();
                assert!((10..=110).contains(&n), "{}: {n} caracteres", d.id);
                assert!(frase.ends_with('.'), "{}: frase sem ponto final", d.id);
                assert!(
                    frase.chars().next().is_some_and(char::is_uppercase),
                    "{}",
                    d.id
                );
            }
            // A função não repete o título (evita a dica óbvia).
            assert!(
                !d.funcao.to_lowercase().contains(&d.titulo.to_lowercase()),
                "{}: função repete o título",
                d.id
            );
            // Texto puro: nada que pareça markup.
            for texto in [d.titulo, d.funcao, d.como] {
                assert!(!texto.contains('<') && !texto.contains('&'), "{}", d.id);
            }
        }
    }

    #[test]
    fn regiao_aparece_uma_vez_por_sessao_e_controle_sempre() {
        let dicas = Dicas::new(true);
        assert!(dicas.deve_mostrar(&AREA_PAGINA));
        dicas.marcar_mostrada(&AREA_PAGINA);
        assert!(!dicas.deve_mostrar(&AREA_PAGINA));
        assert!(dicas.deve_mostrar(&MINIATURAS));

        assert!(dicas.deve_mostrar(&ZOOM_MAIS));
        dicas.marcar_mostrada(&ZOOM_MAIS);
        assert!(dicas.deve_mostrar(&ZOOM_MAIS));
    }

    #[test]
    fn desligadas_nao_mostram_nada() {
        let dicas = Dicas::new(false);
        assert!(TODAS.iter().all(|d| !dicas.deve_mostrar(d)));
        dicas.definir_ativas(true);
        assert!(dicas.deve_mostrar(&ABRIR));
    }

    #[test]
    fn so_deslocamento_real_conta_em_regioes() {
        assert!(
            !deslocamento_real((f64::NAN, f64::NAN), (10.0, 10.0)),
            "primeiro evento"
        );
        assert!(
            !deslocamento_real((10.0, 10.0), (10.0, 10.0)),
            "movimento sintético"
        );
        assert!(
            !deslocamento_real((10.0, 10.0), (11.0, 10.0)),
            "tremor de 1 px"
        );
        assert!(deslocamento_real((10.0, 10.0), (13.0, 12.0)));
    }

    #[test]
    fn rotulo_rapido_inclui_atalho_quando_existe() {
        assert_eq!(ABRIR.rotulo(), "Abrir PDF (Ctrl+O)");
        assert_eq!(AJUSTAR.rotulo(), "Ajustar à largura");
    }
}
