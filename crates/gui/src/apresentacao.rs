//! Modo apresentação: tela cheia, uma página por vez, avanço manual ou automático com tempo
//! ajustável.
//!
//! Mesmo modelo de segurança da tela e da impressão: a GUI nunca interpreta o PDF. A apresentação
//! sobe **outro** renderizador confinado (`impressao::Sessao`) com o mesmo arquivo, numa thread
//! própria, para a tela cheia nunca travar esperando uma página; só desenha bitmaps já validados e
//! copiados. As páginas saem com as cores originais do documento (é o que a plateia deve ver).
//!
//! A lógica de página e tempo fica em `Roteiro`, puro e testado; o resto é só interface.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use gtk4 as gtk;
use libadwaita as adw;

use adw::prelude::*;

use crate::idioma::{t, tf};
use crate::impressao::{self, Bitmap, Sessao};
use crate::preferencias::{self, Apresentacao};
use crate::senha_guardada::SenhaGuardada;

/// A barra de controles e o cursor somem depois disto sem mexer o mouse.
const OCULTAR_APOS: Duration = Duration::from_millis(2500);
/// Frequência do relógio da apresentação (contagem regressiva e avanço).
const PASSO_RELOGIO: Duration = Duration::from_millis(200);
/// Tamanho usado se o monitor não puder ser consultado.
const TELA_PADRAO: (f64, f64) = (1920.0, 1080.0);

// ---------------------------------------------------------------- lógica pura

/// Em que página a apresentação está e quando avançar. Não conhece relógio nem widgets: quem
/// chama passa o `agora`.
#[derive(Debug, Clone)]
pub struct Roteiro {
    total: u32,
    pagina: u32,
    automatico: bool,
    intervalo: Duration,
    repetir: bool,
    pausado: bool,
    /// A página atual já está na tela? A contagem só começa quando ela aparece, para nunca
    /// pular uma página que a plateia não viu (página pesada, renderizador lento).
    exibida: bool,
    /// Início do trecho de contagem em andamento (`None` se parada ou pausada).
    desde: Option<Instant>,
    /// Tempo já contado antes de uma pausa.
    gasto: Duration,
    /// Chegou ao fim sem repetir: o automático para na última página.
    terminou: bool,
}

impl Roteiro {
    pub fn novo(total: u32, inicial: u32, config: Apresentacao) -> Roteiro {
        let total = total.max(1);
        Roteiro {
            total,
            pagina: inicial.min(total - 1),
            automatico: config.automatico,
            intervalo: Duration::from_secs(u64::from(limitar_intervalo(config.intervalo_s))),
            repetir: config.repetir,
            pausado: false,
            exibida: false,
            desde: None,
            gasto: Duration::ZERO,
            terminou: false,
        }
    }

    pub fn pagina(&self) -> u32 {
        self.pagina
    }

    pub fn total(&self) -> u32 {
        self.total
    }

    pub fn automatico(&self) -> bool {
        self.automatico
    }

    pub fn pausado(&self) -> bool {
        self.pausado
    }

    pub fn terminou(&self) -> bool {
        self.terminou
    }

    pub fn intervalo_s(&self) -> u32 {
        self.intervalo.as_secs() as u32
    }

    fn zerar_contagem(&mut self) {
        self.exibida = false;
        self.desde = None;
        self.gasto = Duration::ZERO;
    }

    /// Vai para `p` (limitada ao documento). `true` se mudou de página.
    pub fn ir_para(&mut self, p: u32) -> bool {
        let p = p.min(self.total - 1);
        self.terminou = false;
        if p == self.pagina {
            return false;
        }
        self.pagina = p;
        self.zerar_contagem();
        true
    }

    /// A próxima página a mostrar depois desta, se houver (considera `repetir`).
    pub fn seguinte(&self) -> Option<u32> {
        if self.pagina + 1 < self.total {
            Some(self.pagina + 1)
        } else if self.repetir && self.total > 1 {
            Some(0)
        } else {
            None
        }
    }

    /// A página anterior, se houver (considera `repetir`).
    pub fn precedente(&self) -> Option<u32> {
        if self.pagina > 0 {
            Some(self.pagina - 1)
        } else if self.repetir && self.total > 1 {
            Some(self.total - 1)
        } else {
            None
        }
    }

    /// Avança. Na última página sem repetir, marca o fim e não muda nada.
    pub fn proxima(&mut self) -> bool {
        match self.seguinte() {
            Some(p) => self.ir_para(p),
            None => {
                self.terminou = true;
                self.desde = None;
                false
            }
        }
    }

    pub fn anterior(&mut self) -> bool {
        match self.precedente() {
            Some(p) => self.ir_para(p),
            None => false,
        }
    }

    /// A página atual apareceu na tela: a contagem começa agora (se não estiver pausada).
    pub fn pagina_exibida(&mut self, agora: Instant) {
        if !self.exibida {
            self.exibida = true;
            if !self.pausado {
                self.desde = Some(agora);
            }
        }
    }

    /// Pausa ou retoma. No modo manual, liga o avanço automático (e não pausa).
    pub fn alternar_pausa(&mut self, agora: Instant) {
        if !self.automatico {
            self.automatico = true;
            self.pausado = false;
            self.gasto = Duration::ZERO;
            self.desde = self.exibida.then_some(agora);
            return;
        }
        if self.pausado {
            self.pausado = false;
            if self.exibida {
                self.desde = Some(agora);
            }
        } else {
            self.pausado = true;
            if let Some(d) = self.desde.take() {
                self.gasto += agora.saturating_duration_since(d);
            }
        }
    }

    /// Soma `delta` segundos ao intervalo, dentro dos limites.
    pub fn ajustar_intervalo(&mut self, delta: i64) {
        let novo = i64::from(self.intervalo_s()).saturating_add(delta).clamp(
            i64::from(Apresentacao::MIN_INTERVALO_S),
            i64::from(Apresentacao::MAX_INTERVALO_S),
        );
        self.intervalo = Duration::from_secs(novo as u64);
    }

    fn decorrido(&self, agora: Instant) -> Duration {
        self.gasto
            + self
                .desde
                .map_or(Duration::ZERO, |d| agora.saturating_duration_since(d))
    }

    /// Quanto falta para avançar sozinho (`None` se manual, se a página ainda não apareceu ou se
    /// a apresentação terminou).
    pub fn restante(&self, agora: Instant) -> Option<Duration> {
        (self.automatico && self.exibida && !self.terminou)
            .then(|| self.intervalo.saturating_sub(self.decorrido(agora)))
    }

    pub fn deve_avancar(&self, agora: Instant) -> bool {
        self.automatico
            && self.exibida
            && !self.pausado
            && !self.terminou
            && self.decorrido(agora) >= self.intervalo
    }
}

fn limitar_intervalo(s: u32) -> u32 {
    s.clamp(Apresentacao::MIN_INTERVALO_S, Apresentacao::MAX_INTERVALO_S)
}

/// "1:05", "0:09", "1:00:00".
pub fn relogio(d: Duration) -> String {
    // Arredonda para cima: "0:01" até o último instante, nunca "0:00" antes de avançar.
    let s = d.as_millis().div_ceil(1000) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

// ---------------------------------------------------------------- renderizador em thread

enum Evento {
    Pronta,
    Falhou(String),
    Pagina(u32, Result<Bitmap, String>),
    /// Pedido descartado (o usuário já estava longe): a página pode ser pedida de novo.
    Descartada(u32),
}

/// Dono da `Sessao` (o renderizador confinado). Atende sempre primeiro o pedido mais recente;
/// pedidos que ficaram longe dele são descartados.
fn trabalhar(
    bin: PathBuf,
    arquivo: File,
    senha: Option<protocolo::Senha>,
    area: (f64, f64),
    pedidos: mpsc::Receiver<u32>,
    eventos: async_channel::Sender<Evento>,
) {
    let sessao = Sessao::abrir(&bin, &arquivo, senha.as_ref());
    // Aberta a sessão, a senha não é mais necessária aqui: zerada já.
    drop(senha);
    let sessao = match sessao {
        Ok(s) => s,
        Err(e) => {
            let _ = eventos.send_blocking(Evento::Falhou(e));
            return;
        }
    };
    drop(arquivo);
    if eventos.send_blocking(Evento::Pronta).is_err() {
        return;
    }
    while let Ok(primeiro) = pedidos.recv() {
        let mut fila = vec![primeiro];
        fila.extend(pedidos.try_iter());
        let foco = fila[fila.len() - 1];
        let mut ordem = vec![foco];
        for &p in fila.iter().rev() {
            if ordem.contains(&p) {
                continue;
            }
            if p.abs_diff(foco) <= 1 {
                ordem.push(p);
            } else if eventos.send_blocking(Evento::Descartada(p)).is_err() {
                return;
            }
        }
        for p in ordem {
            let r = sessao.tamanho_pt(p).and_then(|(pw, ph)| {
                let (escala, _) = impressao::escala_para(pw, ph, area.0, area.1, 72.0)
                    .ok_or_else(|| format!("página {p}: tamanho inválido"))?;
                sessao.renderizar(p, escala)
            });
            if eventos.send_blocking(Evento::Pagina(p, r)).is_err() {
                return;
            }
        }
    }
    // Canal de pedidos fechado: a janela da apresentação fechou. A `Sessao` cai aqui e leva o
    // renderizador junto.
}

// ---------------------------------------------------------------- interface

struct Palco {
    janela: gtk::Window,
    imagem: gtk::Picture,
    mensagem: gtk::Label,
    contador: gtk::Label,
    tempo: gtk::Label,
    pausa: gtk::Button,
    barra: gtk::Revealer,
    roteiro: RefCell<Roteiro>,
    texturas: RefCell<HashMap<u32, gtk::gdk::MemoryTexture>>,
    falhas: RefCell<HashSet<u32>>,
    pendentes: RefCell<HashSet<u32>>,
    /// None depois que a janela fecha: o canal cai, a thread sai e leva o renderizador.
    pedidos: RefCell<Option<mpsc::Sender<u32>>>,
    pronta: Cell<bool>,
    movido_em: Cell<Instant>,
    posicao: Cell<(f64, f64)>,
    cursor_oculto: Cell<bool>,
}

impl Palco {
    fn pedir(&self, p: u32) {
        if self.texturas.borrow().contains_key(&p)
            || self.falhas.borrow().contains(&p)
            || !self.pendentes.borrow_mut().insert(p)
        {
            return;
        }
        if let Some(tx) = self.pedidos.borrow().as_ref() {
            let _ = tx.send(p);
        }
    }

    /// Mostra a página atual (ou a mantém pedida) e prepara as vizinhas.
    fn mostrar(&self) {
        let (p, total, seguinte, precedente) = {
            let r = self.roteiro.borrow();
            (r.pagina(), r.total(), r.seguinte(), r.precedente())
        };
        self.contador
            .set_text(&crate::idioma::contador(p + 1, total));
        // Só a atual e as vizinhas ficam na memória (uma página em 4K tem ~33 MB).
        let manter: HashSet<u32> = [Some(p), seguinte, precedente]
            .into_iter()
            .flatten()
            .collect();
        self.texturas.borrow_mut().retain(|k, _| manter.contains(k));

        if !self.pronta.get() {
            return;
        }
        if let Some(t) = self.texturas.borrow().get(&p) {
            self.imagem.set_paintable(Some(t));
            self.mensagem.set_visible(false);
            self.roteiro.borrow_mut().pagina_exibida(Instant::now());
        } else if self.falhas.borrow().contains(&p) {
            self.imagem.set_paintable(None::<&gtk::gdk::Paintable>);
            self.mensagem
                .set_text(t("Não foi possível mostrar esta página."));
            self.mensagem.set_visible(true);
            // Conta o tempo assim mesmo: o automático não fica preso numa página com defeito.
            self.roteiro.borrow_mut().pagina_exibida(Instant::now());
        } else {
            // A anterior continua na tela até esta chegar (sem piscar em preto).
            self.pedir(p);
        }
        for v in [seguinte, precedente].into_iter().flatten() {
            self.pedir(v);
        }
        self.atualizar_tempo();
    }

    fn receber(&self, evento: Evento) {
        match evento {
            Evento::Pronta => {
                self.pronta.set(true);
                self.mensagem.set_visible(false);
                self.mostrar();
            }
            Evento::Falhou(motivo) => {
                self.mensagem.set_text(&tf(
                    "Não foi possível preparar a apresentação ({}). Pressione Esc para sair.",
                    &[&motivo],
                ));
                self.mensagem.set_visible(true);
            }
            Evento::Descartada(p) => {
                self.pendentes.borrow_mut().remove(&p);
            }
            Evento::Pagina(p, resultado) => {
                self.pendentes.borrow_mut().remove(&p);
                match resultado {
                    Ok(b) => {
                        let textura = gtk::gdk::MemoryTexture::new(
                            b.largura as i32,
                            b.altura as i32,
                            gtk::gdk::MemoryFormat::B8g8r8a8Premultiplied,
                            &gtk::glib::Bytes::from_owned(b.dados),
                            b.stride as usize,
                        );
                        self.texturas.borrow_mut().insert(p, textura);
                    }
                    Err(_) => {
                        self.falhas.borrow_mut().insert(p);
                    }
                }
                if p == self.roteiro.borrow().pagina() {
                    self.mostrar();
                }
            }
        }
    }

    fn atualizar_tempo(&self) {
        let r = self.roteiro.borrow();
        let texto = if r.terminou() {
            t("Fim da apresentação").to_string()
        } else if !r.automatico() {
            t("Avanço manual").to_string()
        } else if r.pausado() {
            tf("Pausado · {} s por página", &[&r.intervalo_s()])
        } else {
            let por_pagina = tf("{} s por página", &[&r.intervalo_s()]);
            match r.restante(Instant::now()) {
                Some(d) => format!("{} · {por_pagina}", relogio(d)),
                None => por_pagina,
            }
        };
        self.tempo.set_text(&texto);
        let (icone, dica) = if r.automatico() && !r.pausado() {
            ("media-playback-pause-symbolic", t("Pausar (P)"))
        } else {
            ("media-playback-start-symbolic", t("Avançar sozinho (P)"))
        };
        self.pausa.set_icon_name(icone);
        self.pausa.set_tooltip_text(Some(dica));
    }

    fn avancar(&self) {
        let mudou = self.roteiro.borrow_mut().proxima();
        if mudou {
            self.mostrar();
        } else {
            self.atualizar_tempo();
        }
    }

    fn voltar(&self) {
        if self.roteiro.borrow_mut().anterior() {
            self.mostrar();
        }
    }

    fn ir_para(&self, p: u32) {
        if self.roteiro.borrow_mut().ir_para(p) {
            self.mostrar();
        } else {
            self.atualizar_tempo();
        }
    }

    fn alternar_pausa(&self) {
        self.roteiro.borrow_mut().alternar_pausa(Instant::now());
        self.atualizar_tempo();
    }

    fn ajustar_intervalo(&self, delta: i64) {
        self.roteiro.borrow_mut().ajustar_intervalo(delta);
        self.mostrar_controles();
        self.atualizar_tempo();
    }

    fn mostrar_controles(&self) {
        self.movido_em.set(Instant::now());
        self.barra.set_reveal_child(true);
        if self.cursor_oculto.replace(false) {
            self.janela.set_cursor_from_name(Some("default"));
        }
    }

    fn passo_do_relogio(&self) {
        let agora = Instant::now();
        let avancar = self.roteiro.borrow().deve_avancar(agora);
        if avancar {
            self.avancar();
        } else {
            self.atualizar_tempo();
        }
        if agora.saturating_duration_since(self.movido_em.get()) > OCULTAR_APOS {
            self.barra.set_reveal_child(false);
            if !self.cursor_oculto.replace(true) {
                self.janela.set_cursor_from_name(Some("none"));
            }
        }
    }
}

/// Área do monitor da janela, em pixels físicos (para as páginas saírem nítidas).
fn area_do_monitor(janela: &adw::ApplicationWindow) -> (f64, f64) {
    let Some(superficie) = janela.surface() else {
        return TELA_PADRAO;
    };
    let Some(monitor) = WidgetExt::display(janela).monitor_at_surface(&superficie) else {
        return TELA_PADRAO;
    };
    let g = monitor.geometry();
    let fator = f64::from(monitor.scale_factor().max(1));
    let (w, h) = (f64::from(g.width()) * fator, f64::from(g.height()) * fator);
    if w >= 1.0 && h >= 1.0 {
        (w, h)
    } else {
        TELA_PADRAO
    }
}

fn estilo() {
    thread_local! {
        static APLICADO: Cell<bool> = const { Cell::new(false) };
    }
    if APLICADO.with(|a| a.replace(true)) {
        return;
    }
    let css = gtk::CssProvider::new();
    css.load_from_string(
        ".cps-apresentacao { background-color: #000; }\n\
         .cps-apresentacao-mensagem { color: #ddd; font-size: 1.3em; }\n\
         .cps-apresentacao-barra { background-color: alpha(#000, 0.72); color: #fff; \
           border-radius: 12px; padding: 6px 12px; margin: 18px; }\n\
         .cps-apresentacao-barra button { color: #fff; }",
    );
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

fn botao(icone: &str, dica: &str) -> gtk::Button {
    let b = gtk::Button::from_icon_name(icone);
    b.add_css_class("flat");
    b.set_tooltip_text(Some(dica));
    b.update_property(&[gtk::accessible::Property::Label(dica)]);
    b.set_focus_on_click(false);
    b
}

/// Diálogo de preparo (modo, tempo, repetir, de onde começar) e depois a tela cheia.
#[allow(clippy::too_many_arguments)]
pub fn preparar(
    janela: &adw::ApplicationWindow,
    status: &gtk::Label,
    bin: PathBuf,
    arquivo: File,
    senha: Option<protocolo::Senha>,
    titulo: &str,
    paginas: u32,
    pagina_atual: u32,
) {
    let config = preferencias::carregar().apresentacao;

    let automatico = adw::SwitchRow::builder()
        .title(t("Avançar sozinho"))
        .subtitle(t("Troca de página depois do tempo escolhido"))
        .active(config.automatico)
        .build();
    let ajuste = gtk::Adjustment::new(
        f64::from(limitar_intervalo(config.intervalo_s)),
        f64::from(Apresentacao::MIN_INTERVALO_S),
        f64::from(Apresentacao::MAX_INTERVALO_S),
        1.0,
        10.0,
        0.0,
    );
    let intervalo = adw::SpinRow::new(Some(&ajuste), 1.0, 0);
    intervalo.set_title(t("Tempo por página (segundos)"));
    intervalo.set_sensitive(config.automatico);
    automatico
        .bind_property("active", &intervalo, "sensitive")
        .sync_create()
        .build();
    let repetir = adw::SwitchRow::builder()
        .title(t("Recomeçar ao chegar ao fim"))
        .active(config.repetir)
        .build();

    let grupo = adw::PreferencesGroup::new();
    grupo.set_description(Some(t(
        "Durante a apresentação: → ou Espaço avança, ← volta, P pausa, + e − mudam o tempo, \
         Esc sai. As páginas aparecem com as cores originais do documento.",
    )));
    grupo.add(&automatico);
    grupo.add(&intervalo);
    grupo.add(&repetir);

    let do_inicio = gtk::Button::with_label(t("Começar do início"));
    do_inicio.add_css_class("suggested-action");
    let da_atual = gtk::Button::with_label(&tf("Começar da página {}", &[&(pagina_atual + 1)]));
    let botoes = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    botoes.set_halign(gtk::Align::End);
    botoes.append(&da_atual);
    botoes.append(&do_inicio);

    let corpo = gtk::Box::new(gtk::Orientation::Vertical, 18);
    corpo.set_margin_top(12);
    corpo.set_margin_bottom(18);
    corpo.set_margin_start(18);
    corpo.set_margin_end(18);
    corpo.append(&grupo);
    corpo.append(&botoes);

    let vista = adw::ToolbarView::new();
    vista.add_top_bar(&adw::HeaderBar::new());
    vista.set_content(Some(&corpo));

    let dialogo = adw::Dialog::builder()
        .title(t("Apresentar"))
        .content_width(480)
        .child(&vista)
        .build();

    // O arquivo só vai para uma das duas saídas; quem começar leva.
    let senha = senha.map(SenhaGuardada::nova);
    let pacote = Rc::new(RefCell::new(Some((bin, arquivo, senha))));
    // Fechar sem começar solta o arquivo e zera a senha na hora, sem depender de quando o GTK destrói o
    // diálogo.
    {
        let pacote = pacote.clone();
        dialogo.connect_closed(move |_| {
            pacote.borrow_mut().take();
        });
    }
    let comecar = {
        let janela = janela.clone();
        let status = status.clone();
        // Fraca: o botão que guarda este fecho é filho do diálogo, e uma forte prenderia os dois.
        let dialogo = dialogo.downgrade();
        let titulo = titulo.to_string();
        move |inicial: u32| {
            let Some((bin, arquivo, senha)) = pacote.borrow_mut().take() else {
                return;
            };
            let senha = match senha.map(|s| s.abrir()) {
                Some(None) => {
                    let motivo = "o Windows não devolveu a senha guardada";
                    status.set_text(&tf("Não foi possível apresentar: {}", &[&motivo]));
                    if let Some(dialogo) = dialogo.upgrade() {
                        dialogo.close();
                    }
                    return;
                }
                Some(aberta) => aberta,
                None => None,
            };
            let config = Apresentacao {
                automatico: automatico.is_active(),
                intervalo_s: limitar_intervalo(intervalo.value().round().clamp(1.0, 3600.0) as u32),
                repetir: repetir.is_active(),
            };
            let mut p = preferencias::carregar();
            p.apresentacao = config;
            if let Err(e) = preferencias::salvar(&p) {
                status.set_text(&tf("Não foi possível guardar a preferência: {}", &[&e]));
            }
            if let Some(dialogo) = dialogo.upgrade() {
                dialogo.close();
            }
            iniciar(
                &janela, bin, arquivo, senha, &titulo, paginas, inicial, config,
            );
        }
    };
    let c = comecar.clone();
    do_inicio.connect_clicked(move |_| c(0));
    da_atual.connect_clicked(move |_| comecar(pagina_atual));
    dialogo.set_default_widget(Some(&do_inicio));
    dialogo.present(Some(janela));
}

#[allow(clippy::too_many_arguments)]
fn iniciar(
    principal: &adw::ApplicationWindow,
    bin: PathBuf,
    arquivo: File,
    senha: Option<protocolo::Senha>,
    titulo: &str,
    paginas: u32,
    inicial: u32,
    config: Apresentacao,
) {
    estilo();
    let area = area_do_monitor(principal);

    let imagem = gtk::Picture::new();
    imagem.set_content_fit(gtk::ContentFit::Contain);
    imagem.set_can_shrink(true);
    imagem.set_hexpand(true);
    imagem.set_vexpand(true);

    let mensagem = gtk::Label::new(Some(t("Preparando a apresentação…")));
    mensagem.add_css_class("cps-apresentacao-mensagem");
    mensagem.set_wrap(true);
    mensagem.set_halign(gtk::Align::Center);
    mensagem.set_valign(gtk::Align::Center);

    let anterior = botao("go-previous-symbolic", t("Página anterior (←)"));
    let pausa = botao("media-playback-start-symbolic", t("Avançar sozinho (P)"));
    let proxima = botao("go-next-symbolic", t("Próxima página (→)"));
    let menos = botao("list-remove-symbolic", t("Menos tempo por página (−)"));
    let mais = botao("list-add-symbolic", t("Mais tempo por página (+)"));
    let sair = botao("window-close-symbolic", t("Sair da apresentação (Esc)"));
    let contador = gtk::Label::new(None);
    contador.set_width_chars(9);
    let tempo = gtk::Label::new(None);
    tempo.set_width_chars(24);

    let linha = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    linha.add_css_class("cps-apresentacao-barra");
    for w in [
        anterior.upcast_ref::<gtk::Widget>(),
        contador.upcast_ref(),
        proxima.upcast_ref(),
        pausa.upcast_ref(),
        menos.upcast_ref(),
        tempo.upcast_ref(),
        mais.upcast_ref(),
        sair.upcast_ref(),
    ] {
        linha.append(w);
    }
    let barra = gtk::Revealer::new();
    barra.set_transition_type(gtk::RevealerTransitionType::Crossfade);
    barra.set_halign(gtk::Align::Center);
    barra.set_valign(gtk::Align::End);
    barra.set_child(Some(&linha));
    barra.set_reveal_child(true);

    let palco_widget = gtk::Overlay::new();
    palco_widget.set_child(Some(&imagem));
    palco_widget.add_overlay(&mensagem);
    palco_widget.add_overlay(&barra);

    let janela = gtk::Window::builder()
        .title(tf("Apresentação — {}", &[&titulo]))
        .transient_for(principal)
        .child(&palco_widget)
        .build();
    janela.add_css_class("cps-apresentacao");

    let (tx_pedidos, rx_pedidos) = mpsc::channel();
    let (tx_eventos, rx_eventos) = async_channel::unbounded();
    std::thread::spawn(move || trabalhar(bin, arquivo, senha, area, rx_pedidos, tx_eventos));

    let palco = Rc::new(Palco {
        janela: janela.clone(),
        imagem: imagem.clone(),
        mensagem,
        contador,
        tempo,
        pausa: pausa.clone(),
        barra,
        roteiro: RefCell::new(Roteiro::novo(paginas, inicial, config)),
        texturas: RefCell::new(HashMap::new()),
        falhas: RefCell::new(HashSet::new()),
        pendentes: RefCell::new(HashSet::new()),
        pedidos: RefCell::new(Some(tx_pedidos)),
        pronta: Cell::new(false),
        movido_em: Cell::new(Instant::now()),
        posicao: Cell::new((f64::NAN, f64::NAN)),
        cursor_oculto: Cell::new(false),
    });
    palco.mostrar();

    // Respostas do renderizador, até a janela fechar.
    {
        let fraco = Rc::downgrade(&palco);
        gtk::glib::spawn_future_local(async move {
            while let Ok(evento) = rx_eventos.recv().await {
                let Some(palco) = fraco.upgrade() else {
                    break;
                };
                palco.receber(evento);
            }
        });
    }

    // Relógio: contagem regressiva, avanço automático e esconder os controles.
    {
        let fraco = Rc::downgrade(&palco);
        gtk::glib::timeout_add_local(PASSO_RELOGIO, move || match fraco.upgrade() {
            Some(palco) => {
                palco.passo_do_relogio();
                gtk::glib::ControlFlow::Continue
            }
            None => gtk::glib::ControlFlow::Break,
        });
    }

    let p = palco.clone();
    anterior.connect_clicked(move |_| p.voltar());
    let p = palco.clone();
    proxima.connect_clicked(move |_| p.avancar());
    let p = palco.clone();
    pausa.connect_clicked(move |_| p.alternar_pausa());
    let p = palco.clone();
    menos.connect_clicked(move |_| p.ajustar_intervalo(-1));
    let p = palco.clone();
    mais.connect_clicked(move |_| p.ajustar_intervalo(1));
    let j = janela.clone();
    sair.connect_clicked(move |_| j.close());

    let teclas = gtk::EventControllerKey::new();
    {
        let p = palco.clone();
        let j = janela.clone();
        teclas.connect_key_pressed(move |_, tecla, _, _| {
            use gtk::gdk::Key;
            match tecla {
                Key::Right
                | Key::Down
                | Key::space
                | Key::Page_Down
                | Key::Return
                | Key::KP_Enter
                | Key::n
                | Key::N => p.avancar(),
                Key::Left | Key::Up | Key::BackSpace | Key::Page_Up => p.voltar(),
                Key::Home => p.ir_para(0),
                Key::End => p.ir_para(u32::MAX),
                Key::p | Key::P => p.alternar_pausa(),
                Key::plus | Key::equal | Key::KP_Add => p.ajustar_intervalo(1),
                Key::minus | Key::KP_Subtract => p.ajustar_intervalo(-1),
                Key::Escape | Key::F5 | Key::q | Key::Q => j.close(),
                _ => return gtk::glib::Propagation::Proceed,
            }
            gtk::glib::Propagation::Stop
        });
    }
    janela.add_controller(teclas);

    // Clique na página: esquerdo avança, direito volta.
    let clique = gtk::GestureClick::new();
    clique.set_button(0);
    {
        let p = palco.clone();
        clique.connect_pressed(move |gesto, _, _, _| {
            if gesto.current_button() == gtk::gdk::BUTTON_SECONDARY {
                p.voltar();
            } else if gesto.current_button() == gtk::gdk::BUTTON_PRIMARY {
                p.avancar();
            }
        });
    }
    imagem.add_controller(clique);

    let rolagem = gtk::EventControllerScroll::new(
        gtk::EventControllerScrollFlags::VERTICAL | gtk::EventControllerScrollFlags::DISCRETE,
    );
    {
        let p = palco.clone();
        rolagem.connect_scroll(move |_, _, dy| {
            if dy > 0.0 {
                p.avancar();
            } else if dy < 0.0 {
                p.voltar();
            }
            gtk::glib::Propagation::Stop
        });
    }
    janela.add_controller(rolagem);

    // Mexer o mouse mostra os controles. O GTK repete o evento com a mesma posição (ao entrar
    // em tela cheia, por exemplo): só conta movimento de verdade.
    let movimento = gtk::EventControllerMotion::new();
    {
        let p = palco.clone();
        movimento.connect_motion(move |_, x, y| {
            let (ax, ay) = p.posicao.replace((x, y));
            if (ax - x).abs() > 2.0 || (ay - y).abs() > 2.0 || ax.is_nan() {
                p.mostrar_controles();
            }
        });
    }
    janela.add_controller(movimento);

    // A tela não apaga nem o computador dorme durante a apresentação.
    let aplicacao = principal.application();
    let inibicao = aplicacao.as_ref().map(|app| {
        app.inhibit(
            Some(&janela),
            gtk::ApplicationInhibitFlags::IDLE | gtk::ApplicationInhibitFlags::SUSPEND,
            Some(t("Apresentação em andamento")),
        )
    });
    {
        let palco = RefCell::new(Some(palco));
        janela.connect_close_request(move |_| {
            if let (Some(app), Some(cookie)) = (aplicacao.as_ref(), inibicao) {
                app.uninhibit(cookie);
            }
            // Fecha o canal de pedidos já (os botões ainda seguram o palco até a janela ser
            // desmontada): a thread sai e o renderizador cai junto.
            if let Some(p) = palco.borrow_mut().take() {
                p.pedidos.borrow_mut().take();
            }
            gtk::glib::Propagation::Proceed
        });
    }

    janela.fullscreen();
    janela.present();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(automatico: bool, intervalo_s: u32, repetir: bool) -> Apresentacao {
        Apresentacao {
            automatico,
            intervalo_s,
            repetir,
        }
    }

    #[test]
    fn navegacao_respeita_os_limites_sem_repetir() {
        let mut r = Roteiro::novo(3, 0, config(false, 10, false));
        assert!(!r.anterior());
        assert!(r.proxima() && r.proxima());
        assert_eq!(r.pagina(), 2);
        assert!(!r.proxima(), "última página: não passa");
        assert!(r.terminou());
        assert!(r.anterior());
        assert!(!r.terminou(), "voltar desfaz o fim");
        assert!(r.ir_para(u32::MAX));
        assert_eq!(r.pagina(), 2);
    }

    #[test]
    fn repetir_da_a_volta_nos_dois_sentidos() {
        let mut r = Roteiro::novo(3, 2, config(true, 5, true));
        assert_eq!(r.seguinte(), Some(0));
        assert!(r.proxima());
        assert_eq!(r.pagina(), 0);
        assert!(r.anterior());
        assert_eq!(r.pagina(), 2);
    }

    #[test]
    fn documento_de_uma_pagina_nao_fica_em_laco() {
        let mut r = Roteiro::novo(1, 0, config(true, 1, true));
        assert_eq!(r.seguinte(), None);
        assert!(!r.proxima());
        assert!(r.terminou());
        let agora = Instant::now();
        r.pagina_exibida(agora);
        assert!(!r.deve_avancar(agora + Duration::from_secs(60)));
    }

    #[test]
    fn entradas_absurdas_sao_limitadas() {
        let r = Roteiro::novo(0, 99, config(true, 0, false));
        assert_eq!((r.total(), r.pagina(), r.intervalo_s()), (1, 0, 1));
        let r = Roteiro::novo(5, 99, config(true, u32::MAX, false));
        assert_eq!((r.pagina(), r.intervalo_s()), (4, 3600));
        let mut r = Roteiro::novo(5, 0, config(true, 2, false));
        r.ajustar_intervalo(-100);
        assert_eq!(r.intervalo_s(), 1);
        r.ajustar_intervalo(i64::MAX);
        assert_eq!(r.intervalo_s(), 3600);
    }

    #[test]
    fn contagem_so_comeca_quando_a_pagina_aparece() {
        let t0 = Instant::now();
        let mut r = Roteiro::novo(5, 0, config(true, 10, false));
        // Página pesada: 30 s sem aparecer não pulam nada.
        assert!(!r.deve_avancar(t0 + Duration::from_secs(30)));
        assert_eq!(r.restante(t0), None);
        let t1 = t0 + Duration::from_secs(30);
        r.pagina_exibida(t1);
        assert!(!r.deve_avancar(t1 + Duration::from_secs(9)));
        assert!(r.deve_avancar(t1 + Duration::from_secs(10)));
        assert!(r.proxima());
        assert!(
            !r.deve_avancar(t1 + Duration::from_secs(100)),
            "nova página zera"
        );
    }

    #[test]
    fn pausa_guarda_o_tempo_que_faltava() {
        let t0 = Instant::now();
        let mut r = Roteiro::novo(5, 0, config(true, 10, false));
        r.pagina_exibida(t0);
        r.alternar_pausa(t0 + Duration::from_secs(4)); // pausa com 6 s restantes
        assert!(r.pausado());
        assert!(!r.deve_avancar(t0 + Duration::from_secs(500)));
        assert_eq!(
            r.restante(t0 + Duration::from_secs(500)),
            Some(Duration::from_secs(6))
        );
        let t2 = t0 + Duration::from_secs(500);
        r.alternar_pausa(t2); // retoma
        assert!(!r.deve_avancar(t2 + Duration::from_secs(5)));
        assert!(r.deve_avancar(t2 + Duration::from_secs(6)));
    }

    #[test]
    fn p_no_modo_manual_liga_o_automatico() {
        let t0 = Instant::now();
        let mut r = Roteiro::novo(5, 0, config(false, 3, false));
        r.pagina_exibida(t0);
        assert!(!r.deve_avancar(t0 + Duration::from_secs(60)));
        r.alternar_pausa(t0 + Duration::from_secs(60));
        assert!(r.automatico() && !r.pausado());
        assert!(r.deve_avancar(t0 + Duration::from_secs(63)));
    }

    #[test]
    fn automatico_para_na_ultima_pagina_sem_repetir() {
        let t0 = Instant::now();
        let mut r = Roteiro::novo(2, 1, config(true, 1, false));
        r.pagina_exibida(t0);
        assert!(r.deve_avancar(t0 + Duration::from_secs(1)));
        assert!(!r.proxima());
        assert!(r.terminou());
        assert!(!r.deve_avancar(t0 + Duration::from_secs(10)));
        assert_eq!(r.restante(t0 + Duration::from_secs(10)), None);
    }

    #[test]
    fn relogio_arredonda_para_cima_e_formata() {
        assert_eq!(relogio(Duration::from_millis(1)), "0:01");
        assert_eq!(relogio(Duration::from_millis(9_000)), "0:09");
        assert_eq!(relogio(Duration::from_millis(64_200)), "1:05");
        assert_eq!(relogio(Duration::from_secs(3600)), "1:00:00");
        assert_eq!(relogio(Duration::ZERO), "0:00");
    }
}
