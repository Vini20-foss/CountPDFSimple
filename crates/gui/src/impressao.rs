//! Impressão. Mesmo modelo de segurança da tela: a GUI nunca interpreta o PDF. Uma sessão de
//! impressão sobe **outro** renderizador confinado com o mesmo arquivo (só o handle/descritor), pede
//! cada página inteira em resolução de impressão e só desenha os bitmaps já validados e copiados.
//!
//! O renderizador da impressão vive numa thread própria (o [`Trabalhador`]): a interface nunca
//! espera por ele, a não ser dentro do diálogo de impressão do sistema, que pede as páginas de
//! forma síncrona. Fechar a pré-visualização solta a thread, que encerra o renderizador.
//! Cores: sempre as originais do documento (o tema e o ajuste de visão valem só para a tela).
//!
//! Limites contra PDF hostil (R-57): a pré-visualização mostra no máximo
//! [`MAX_PAGINAS_PREVIA`] páginas, cada uma com no máximo [`ALTURA_MAX_PREVIA`] pixels de altura;
//! um renderizador que morre é trocado por outro (até [`MAX_REINICIOS`] vezes), para que uma
//! página ruim não deixe as outras em branco.

use std::cell::{Cell, RefCell};
use std::fs::File;
use std::io::{Seek, SeekFrom};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

use gtk4 as gtk;
use libadwaita as adw;

use adw::prelude::*;
use protocolo::{MAX_BITMAP_BYTES, MAX_ESCALA, MAX_LADO_PX, Pedido, Resposta};

use crate::idioma::{t, tf};
use crate::plataforma;
use crate::senha_guardada::SenhaGuardada;

/// Uma página em resolução de impressão pode levar alguns segundos num documento pesado.
const PRAZO: Duration = Duration::from_secs(60);
/// Teto de resolução: acima disso o ganho no papel é pequeno e o custo em memória é grande.
const MAX_DPI: f64 = 300.0;
/// Largura das páginas na pré-visualização (pixels lógicos).
const LARGURA_PREVIA: f64 = 420.0;
/// Altura máxima de uma página na pré-visualização: uma página estreita e alta não vira um
/// bitmap de 420 × 16 384 (27 MB) na janela.
const ALTURA_MAX_PREVIA: f64 = 1200.0;
/// Páginas mostradas na pré-visualização; todas são impressas. Com a altura máxima, no pior
/// caso ~60 MB na janela, por maior que seja o documento.
pub const MAX_PAGINAS_PREVIA: u32 = 30;
/// Renderizadores novos que uma sessão pode subir depois que um morre.
const MAX_REINICIOS: u32 = 3;

/// Bitmap validado e copiado (BGRA pré-multiplicado).
pub struct Bitmap {
    pub dados: Vec<u8>,
    pub largura: u32,
    pub altura: u32,
    pub stride: u32,
}

/// Falha de um pedido; `morto` diz se o renderizador precisa ser trocado.
struct Falha {
    texto: String,
    morto: bool,
}

impl Falha {
    fn viva(texto: String) -> Self {
        Falha {
            texto,
            morto: false,
        }
    }
    fn morta(texto: String) -> Self {
        Falha { texto, morto: true }
    }
}

pub struct Sessao {
    conexao: plataforma::Conexao,
    filho: RefCell<plataforma::Processo>,
    pub paginas: u32,
    proximo_id: Cell<u32>,
}

impl Drop for Sessao {
    fn drop(&mut self) {
        // `Encerrar` não tem resposta; encerrar o processo basta (no Windows o job fecha junto).
        let mut filho = self.filho.borrow_mut();
        let _ = filho.kill();
        let _ = filho.wait();
    }
}

impl Sessao {
    pub fn abrir(
        bin: &std::path::Path,
        arquivo: &File,
        senha: Option<&protocolo::Senha>,
    ) -> Result<Sessao, String> {
        let (conexao, mut filho) = plataforma::iniciar_renderizador(bin, PRAZO)?;
        let pedido = Pedido::Abrir {
            senha: senha.cloned(),
        };
        let aberto = conexao.trocar(1, &pedido, Some(arquivo));
        drop(pedido);
        match aberto {
            Ok((Resposta::Aberto { paginas, .. }, _)) => Ok(Sessao {
                conexao,
                filho: RefCell::new(filho),
                paginas,
                proximo_id: Cell::new(1),
            }),
            outro => {
                let _ = filho.kill();
                let _ = filho.wait();
                Err(match outro {
                    Ok((Resposta::Erro { codigo }, _)) if codigo == protocolo::ERRO_SENHA => {
                        t("senha incorreta").to_string()
                    }
                    Ok((Resposta::Erro { codigo }, _))
                        if codigo == protocolo::ERRO_SENHA_NAO_SUPORTADA =>
                    {
                        t("senha com caracteres não suportados").to_string()
                    }
                    Ok((Resposta::Erro { codigo }, _)) => {
                        format!("documento recusado (código {codigo})")
                    }
                    Ok(_) => "resposta inesperada ao abrir para impressão".into(),
                    Err(e) => e,
                })
            }
        }
    }

    fn novo_id(&self) -> u32 {
        let id = self.proximo_id.get().wrapping_add(1);
        self.proximo_id.set(id);
        id
    }

    fn trocar(&self, pedido: &Pedido) -> Result<(Resposta, Option<plataforma::Anexo>), Falha> {
        // Erro de transporte (prazo vencido, processo morto, mensagem inválida): este
        // renderizador não serve mais.
        self.conexao
            .trocar(self.novo_id(), pedido, None)
            .map_err(Falha::morta)
    }

    /// Tamanho da página em pontos (1/72 pol.).
    pub fn tamanho_pt(&self, pagina: u32) -> Result<(f64, f64), String> {
        self.tamanho_ou_falha(pagina).map_err(|f| f.texto)
    }

    /// Página inteira na escala pedida (cores originais).
    pub fn renderizar(&self, pagina: u32, escala: f64) -> Result<Bitmap, String> {
        self.renderizar_ou_falha(pagina, escala)
            .map_err(|f| f.texto)
    }

    fn tamanho_ou_falha(&self, pagina: u32) -> Result<(f64, f64), Falha> {
        // Escala 4: o renderizador arredonda para pixels; assim o erro fica em 1/4 de ponto.
        // Página com mais de 4096 pt (1,44 m) passa do teto de pixels nessa escala: pergunta de
        // novo em escala 1 (o PDF limita a página a 14 400 pt, abaixo do teto de 16 384 px).
        for fino in [4.0, 1.0] {
            match self.trocar(&Pedido::Tamanho {
                pagina,
                escala: fino,
            })? {
                (
                    Resposta::Tamanho {
                        largura, altura, ..
                    },
                    _,
                ) if largura > 0 && altura > 0 => {
                    return Ok((f64::from(largura) / fino, f64::from(altura) / fino));
                }
                (Resposta::Erro { .. }, _) if fino > 1.0 => continue,
                (Resposta::Erro { codigo }, _) => {
                    return Err(Falha::viva(format!("página {pagina}: código {codigo}")));
                }
                _ => return Err(Falha::morta(format!("página {pagina}: tamanho inválido"))),
            }
        }
        Err(Falha::viva(format!("página {pagina}: tamanho inválido")))
    }

    fn renderizar_ou_falha(&self, pagina: u32, escala: f64) -> Result<Bitmap, Falha> {
        match self.trocar(&Pedido::Renderizar { pagina, escala })? {
            (
                Resposta::Pagina {
                    largura,
                    altura,
                    stride,
                    ..
                },
                Some(anexo),
            ) => {
                let (dados, _) =
                    plataforma::ler_bitmap(anexo, largura, altura, stride).map_err(Falha::morta)?;
                Ok(Bitmap {
                    dados,
                    largura,
                    altura,
                    stride,
                })
            }
            (Resposta::Erro { codigo }, _) => {
                Err(Falha::viva(format!("página {pagina}: código {codigo}")))
            }
            _ => Err(Falha::morta(format!(
                "página {pagina}: resposta sem bitmap"
            ))),
        }
    }
}

/// Escala da pré-visualização: 420 px de largura, sem passar de `ALTURA_MAX_PREVIA` de altura
/// nem dos tetos do protocolo (puro, testável).
pub fn escala_previa(pw: f64, ph: f64) -> Option<f64> {
    if !(pw > 0.0 && ph > 0.0 && pw.is_finite() && ph.is_finite()) {
        return None;
    }
    let escala = (LARGURA_PREVIA / pw)
        .min(ALTURA_MAX_PREVIA / ph)
        .min(MAX_ESCALA);
    (escala > 0.0).then_some(escala)
}

/// Escala de renderização para encaixar uma página de `pw`×`ph` pontos numa área de `aw`×`ah`
/// pontos a `dpi`, sem passar dos tetos do protocolo (puro, testável). Devolve (escala do
/// bitmap, fator de encaixe em pontos).
pub fn escala_para(pw: f64, ph: f64, aw: f64, ah: f64, dpi: f64) -> Option<(f64, f64)> {
    if !(pw > 0.0 && ph > 0.0 && aw > 0.0 && ah > 0.0 && dpi > 0.0) {
        return None;
    }
    let encaixe = (aw / pw).min(ah / ph);
    let mut escala = encaixe * dpi.min(MAX_DPI) / 72.0;
    // Tetos: escala por pedido, lado máximo e bytes máximos do bitmap.
    let lado = f64::from(MAX_LADO_PX);
    escala = escala.min(MAX_ESCALA).min(lado / pw).min(lado / ph);
    let bytes_por_escala2 = pw * ph * 4.0;
    escala = escala.min((MAX_BITMAP_BYTES as f64 / bytes_por_escala2).sqrt() * 0.99);
    (escala > 0.0).then_some((escala, encaixe))
}

/// Página pronta para o papel: bitmap, tamanho em pontos e fator de encaixe.
struct Folha {
    bitmap: Bitmap,
    pw: f64,
    ph: f64,
    encaixe: f64,
}

enum Trabalho {
    Previa {
        pagina: u32,
        resposta: async_channel::Sender<Result<Bitmap, String>>,
    },
    Tamanho {
        pagina: u32,
        resposta: mpsc::Sender<Result<(f64, f64), String>>,
    },
    Folha {
        pagina: u32,
        area: (f64, f64, f64),
        resposta: mpsc::Sender<Result<Folha, String>>,
    },
}

/// Dono do renderizador da impressão, numa thread própria. A sessão é criada e solta nela.
struct Trabalhador {
    bin: PathBuf,
    arquivo: File,
    /// Senha digitada para esta impressão (o documento aberto não guarda cópia); espera cifrada no
    /// Windows e é zerada quando a sessão de impressão fecha.
    senha: Option<SenhaGuardada>,
    sessao: Option<Sessao>,
    reinicios: u32,
}

impl Trabalhador {
    fn sessao(&mut self) -> Result<&Sessao, String> {
        if self.sessao.is_none() {
            if self.reinicios >= MAX_REINICIOS {
                return Err("o renderizador falhou várias vezes".into());
            }
            self.reinicios += 1;
            // O handle duplicado para o renderizador divide a posição de leitura com este: o
            // anterior a deixou no fim, e o próximo leria um arquivo vazio.
            (&self.arquivo)
                .seek(SeekFrom::Start(0))
                .map_err(|e| format!("voltar ao início do PDF: {e}"))?;
            let senha = match &self.senha {
                Some(s) => Some(s.abrir().ok_or("o Windows não devolveu a senha guardada")?),
                None => None,
            };
            self.sessao = Some(Sessao::abrir(&self.bin, &self.arquivo, senha.as_ref())?);
        }
        Ok(self.sessao.as_ref().expect("sessão aberta"))
    }

    /// Executa `f` na sessão; se o renderizador morreu, ele é descartado e o próximo pedido
    /// sobe outro.
    fn com_sessao<T>(&mut self, f: impl FnOnce(&Sessao) -> Result<T, Falha>) -> Result<T, String> {
        let resultado = f(self.sessao()?);
        match resultado {
            Ok(v) => Ok(v),
            Err(falha) => {
                if falha.morto {
                    self.sessao = None;
                }
                Err(falha.texto)
            }
        }
    }

    fn atender(&mut self, trabalho: Trabalho) {
        match trabalho {
            Trabalho::Previa { pagina, resposta } => {
                let r = self.com_sessao(|s| {
                    let (pw, ph) = s.tamanho_ou_falha(pagina)?;
                    let escala = escala_previa(pw, ph)
                        .ok_or_else(|| Falha::viva(format!("página {pagina}: tamanho inválido")))?;
                    s.renderizar_ou_falha(pagina, escala)
                });
                let _ = resposta.send_blocking(r);
            }
            Trabalho::Tamanho { pagina, resposta } => {
                let _ = resposta.send(self.com_sessao(|s| s.tamanho_ou_falha(pagina)));
            }
            Trabalho::Folha {
                pagina,
                area: (aw, ah, dpi),
                resposta,
            } => {
                let r = self.com_sessao(|s| {
                    let (pw, ph) = s.tamanho_ou_falha(pagina)?;
                    let (escala, encaixe) = escala_para(pw, ph, aw, ah, dpi).ok_or_else(|| {
                        Falha::viva(format!("página {pagina}: área de impressão inválida"))
                    })?;
                    let bitmap = s.renderizar_ou_falha(pagina, escala)?;
                    Ok(Folha {
                        bitmap,
                        pw,
                        ph,
                        encaixe,
                    })
                });
                let _ = resposta.send(r);
            }
        }
    }
}

/// Ponta da interface: soltar o último `Servico` encerra a thread e o renderizador.
#[derive(Clone)]
struct Servico {
    pedidos: mpsc::Sender<Trabalho>,
    paginas: u32,
}

impl Servico {
    /// Sobe a thread e o primeiro renderizador; devolve quando o documento abriu (ou não).
    async fn iniciar(
        bin: PathBuf,
        arquivo: File,
        senha: Option<protocolo::Senha>,
    ) -> Result<Servico, String> {
        let senha = senha.map(SenhaGuardada::nova);
        let (pedidos, fila) = mpsc::channel::<Trabalho>();
        let (pronto, aberto) = async_channel::bounded(1);
        std::thread::Builder::new()
            .name("impressao".into())
            .spawn(move || {
                let mut trabalhador = Trabalhador {
                    bin,
                    arquivo,
                    senha,
                    sessao: None,
                    reinicios: 0,
                };
                let paginas = trabalhador.sessao().map(|s| s.paginas);
                let ok = paginas.is_ok();
                let _ = pronto.send_blocking(paginas);
                if !ok {
                    return;
                }
                while let Ok(trabalho) = fila.recv() {
                    trabalhador.atender(trabalho);
                }
                // A interface soltou o serviço: `Drop` da sessão encerra o renderizador.
            })
            .map_err(|e| format!("thread da impressão: {e}"))?;
        let paginas = aberto
            .recv()
            .await
            .map_err(|_| "a thread da impressão terminou sem responder".to_string())??;
        Ok(Servico { pedidos, paginas })
    }

    async fn previa(&self, pagina: u32) -> Result<Bitmap, String> {
        let (resposta, chegada) = async_channel::bounded(1);
        self.pedidos
            .send(Trabalho::Previa { pagina, resposta })
            .map_err(|_| "a impressão foi encerrada".to_string())?;
        chegada
            .recv()
            .await
            .map_err(|_| "a impressão foi encerrada".to_string())?
    }

    /// Para o diálogo do sistema, que pede as páginas de forma síncrona.
    fn tamanho_esperando(&self, pagina: u32) -> Result<(f64, f64), String> {
        let (resposta, chegada) = mpsc::channel();
        self.pedidos
            .send(Trabalho::Tamanho { pagina, resposta })
            .map_err(|_| "a impressão foi encerrada".to_string())?;
        esperar(&chegada)
    }

    fn folha_esperando(&self, pagina: u32, area: (f64, f64, f64)) -> Result<Folha, String> {
        let (resposta, chegada) = mpsc::channel();
        self.pedidos
            .send(Trabalho::Folha {
                pagina,
                area,
                resposta,
            })
            .map_err(|_| "a impressão foi encerrada".to_string())?;
        esperar(&chegada)
    }
}

/// Espera síncrona com teto: o trabalhador já tem prazo por pedido, mas uma troca de
/// renderizador soma o início de outro.
fn esperar<T>(chegada: &mpsc::Receiver<Result<T, String>>) -> Result<T, String> {
    chegada.recv_timeout(PRAZO * 2).map_err(|_| {
        format!(
            "o renderizador não respondeu em {} s",
            (PRAZO * 2).as_secs()
        )
    })?
}

thread_local! {
    /// Uma impressão por vez (preparando, na pré-visualização ou no diálogo do sistema).
    static EM_ANDAMENTO: Cell<bool> = const { Cell::new(false) };
}

/// Libera a próxima impressão quando sai de escopo, em qualquer caminho.
struct Vez;

impl Vez {
    fn pegar() -> Option<Vez> {
        (!EM_ANDAMENTO.with(|c| c.replace(true))).then_some(Vez)
    }
}

impl Drop for Vez {
    fn drop(&mut self) {
        EM_ANDAMENTO.with(|c| c.set(false));
    }
}

/// Pré-visualização (cores originais) e, se o usuário confirmar, o diálogo de impressão do
/// sistema. `status` recebe o resultado. A janela não espera o renderizador subir.
pub fn imprimir(
    janela: &adw::ApplicationWindow,
    status: &gtk::Label,
    bin: PathBuf,
    arquivo: File,
    senha: Option<protocolo::Senha>,
    titulo: &str,
) {
    let Some(vez) = Vez::pegar() else {
        status.set_text(t("A impressão anterior ainda está aberta."));
        return;
    };
    status.set_text(t("Preparando a impressão…"));
    let janela = janela.clone();
    let status = status.clone();
    let titulo = titulo.to_string();
    gtk::glib::spawn_future_local(async move {
        match Servico::iniciar(bin, arquivo, senha).await {
            Ok(servico) => {
                status.set_text("");
                mostrar_previa(&janela, &status, servico, &titulo, vez);
            }
            Err(e) => {
                status.set_text(&tf("Não foi possível preparar a impressão: {}", &[&e]));
            }
        }
    });
}

fn mostrar_previa(
    janela: &adw::ApplicationWindow,
    status: &gtk::Label,
    servico: Servico,
    titulo: &str,
    vez: Vez,
) {
    let paginas = servico.paginas;
    // O serviço fica só aqui; nenhum fecho guarda o diálogo nem o serviço com referência forte,
    // então fechar a pré-visualização solta tudo e encerra o renderizador.
    let vaga: Rc<RefCell<Option<Servico>>> = Rc::new(RefCell::new(Some(servico)));
    let vez: Rc<RefCell<Option<Vez>>> = Rc::new(RefCell::new(Some(vez)));

    let lista = gtk::Box::new(gtk::Orientation::Vertical, 18);
    lista.set_margin_top(18);
    lista.set_margin_bottom(18);
    lista.set_halign(gtk::Align::Center);
    let rolagem = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .child(&lista)
        .build();
    let mut texto = tf(
        "{} página(s), com as cores originais do documento. Impressora, papel e \
         orientação você escolhe no próximo passo; cada página é ajustada à área imprimível.",
        &[&paginas],
    );
    if paginas > MAX_PAGINAS_PREVIA {
        texto.push(' ');
        texto.push_str(&tf(
            "A prévia mostra as primeiras {} páginas; todas serão impressas.",
            &[&MAX_PAGINAS_PREVIA],
        ));
    }
    let explicacao = gtk::Label::new(Some(&texto));
    explicacao.set_wrap(true);
    explicacao.set_margin_start(12);
    explicacao.set_margin_end(12);
    explicacao.set_margin_top(6);
    explicacao.set_margin_bottom(6);
    explicacao.add_css_class("dim-label");

    let cancelar = gtk::Button::with_label(t("Cancelar"));
    let confirmar = gtk::Button::with_label(t("Imprimir…"));
    confirmar.add_css_class("suggested-action");
    let botoes = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    botoes.set_halign(gtk::Align::End);
    botoes.set_margin_top(8);
    botoes.set_margin_bottom(12);
    botoes.set_margin_end(12);
    botoes.append(&cancelar);
    botoes.append(&confirmar);

    let rodape = gtk::Box::new(gtk::Orientation::Vertical, 0);
    rodape.append(&explicacao);
    rodape.append(&botoes);

    let corpo = adw::ToolbarView::new();
    corpo.add_top_bar(&adw::HeaderBar::new());
    corpo.set_content(Some(&rolagem));
    corpo.add_bottom_bar(&rodape);

    let dialogo = adw::Dialog::builder()
        .title(tf("Pré-visualização — {}", &[&titulo]))
        .content_width(560)
        .content_height(760)
        .child(&corpo)
        .build();

    // Fechar por qualquer caminho (Cancelar, X, Esc) solta o serviço e libera a vez.
    {
        let vaga = vaga.clone();
        let vez = vez.clone();
        dialogo.connect_closed(move |_| {
            vaga.borrow_mut().take();
            vez.borrow_mut().take();
        });
    }

    // Páginas uma a uma, sem bloquear a interface; para quando o diálogo fecha.
    {
        let vaga = Rc::downgrade(&vaga);
        let lista = lista.downgrade();
        gtk::glib::spawn_future_local(async move {
            for n in 0..paginas.min(MAX_PAGINAS_PREVIA) {
                let Some(servico) = vaga.upgrade().and_then(|v| v.borrow().clone()) else {
                    return;
                };
                let resultado = servico.previa(n).await;
                drop(servico);
                let Some(lista) = lista.upgrade() else {
                    return;
                };
                let rotulo = gtk::Label::new(Some(&tf("Página {} de {}", &[&(n + 1), &paginas])));
                rotulo.add_css_class("dim-label");
                lista.append(&rotulo);
                match resultado {
                    Ok(b) => {
                        let textura = gtk::gdk::MemoryTexture::new(
                            b.largura as i32,
                            b.altura as i32,
                            gtk::gdk::MemoryFormat::B8g8r8a8Premultiplied,
                            &gtk::glib::Bytes::from_owned(b.dados),
                            b.stride as usize,
                        );
                        let imagem = gtk::Picture::for_paintable(&textura);
                        imagem.set_can_shrink(false);
                        imagem.add_css_class("card");
                        lista.append(&imagem);
                    }
                    Err(e) => lista.append(&gtk::Label::new(Some(&tf("sem prévia: {}", &[&e])))),
                }
            }
        });
    }

    let d = dialogo.downgrade();
    cancelar.connect_clicked(move |_| {
        if let Some(d) = d.upgrade() {
            d.close();
        }
    });
    let d = dialogo.downgrade();
    let janela_imp = janela.downgrade();
    let status_imp = status.downgrade();
    let titulo = titulo.to_string();
    confirmar.connect_clicked(move |_| {
        // Pega o serviço e a vez antes de fechar (o `closed` soltaria os dois).
        let servico = vaga.borrow_mut().take();
        let vez_impressao = vez.borrow_mut().take();
        if let Some(d) = d.upgrade() {
            d.close();
        }
        let (Some(servico), Some(janela), Some(status)) =
            (servico, janela_imp.upgrade(), status_imp.upgrade())
        else {
            return;
        };
        let resultado = executar(&janela, &servico, &titulo);
        status.set_text(&resultado);
        drop(vez_impressao);
    });
    dialogo.present(Some(janela));
}

/// Diálogo de impressão do sistema; desenha cada página pedida. Devolve o texto para o status.
fn executar(janela: &adw::ApplicationWindow, servico: &Servico, titulo: &str) -> String {
    let operacao = gtk::PrintOperation::new();
    operacao.set_n_pages(servico.paginas as i32);
    operacao.set_job_name(titulo);
    operacao.set_unit(gtk::Unit::Points);
    operacao.set_use_full_page(false);
    // Orientação inicial pela primeira página; o usuário pode trocar no diálogo.
    if let Ok((pw, ph)) = servico.tamanho_esperando(0) {
        let configuracao = gtk::PageSetup::new();
        configuracao.set_orientation(if pw > ph {
            gtk::PageOrientation::Landscape
        } else {
            gtk::PageOrientation::Portrait
        });
        operacao.set_default_page_setup(Some(&configuracao));
    }
    let falhas: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    // O fecho do `draw-page` usa o serviço por esta vaga, esvaziada logo depois: o renderizador
    // não fica preso a uma operação que o GTK ainda esteja segurando.
    let no_desenho: Rc<RefCell<Option<Servico>>> = Rc::new(RefCell::new(Some(servico.clone())));
    {
        let no_desenho = no_desenho.clone();
        let falhas = falhas.clone();
        operacao.connect_draw_page(move |_, contexto, n| {
            let Some(servico) = no_desenho.borrow().clone() else {
                return;
            };
            if let Err(e) = desenhar(&servico, contexto, n.max(0) as u32) {
                falhas.borrow_mut().push(e);
            }
        });
    }
    let resultado = operacao.run(gtk::PrintOperationAction::PrintDialog, Some(janela));
    no_desenho.borrow_mut().take();
    match resultado {
        Ok(gtk::PrintOperationResult::Apply) => {
            let falhas = falhas.borrow();
            if falhas.is_empty() {
                tf("Enviado para impressão: {} página(s).", &[&servico.paginas])
            } else {
                tf(
                    "Impressão enviada com {} página(s) em branco: {}",
                    &[&falhas.len(), &falhas[0]],
                )
            }
        }
        Ok(gtk::PrintOperationResult::Cancel) => t("Impressão cancelada.").into(),
        Ok(_) => t("Impressão em andamento.").into(),
        Err(e) => tf("Não foi possível imprimir: {}", &[&e]),
    }
}

fn desenhar(servico: &Servico, contexto: &gtk::PrintContext, pagina: u32) -> Result<(), String> {
    let (aw, ah) = (contexto.width(), contexto.height());
    let Folha {
        bitmap: b,
        pw,
        ph,
        encaixe,
    } = servico.folha_esperando(pagina, (aw, ah, contexto.dpi_x()))?;
    let superficie = gtk::cairo::ImageSurface::create_for_data(
        b.dados,
        gtk::cairo::Format::ARgb32,
        b.largura as i32,
        b.altura as i32,
        b.stride as i32,
    )
    .map_err(|e| format!("página {pagina}: {e}"))?;
    let cr = contexto.cairo_context();
    let (lw, lh) = (pw * encaixe, ph * encaixe);
    cr.save().map_err(|e| e.to_string())?;
    cr.translate((aw - lw) / 2.0, (ah - lh) / 2.0);
    cr.scale(lw / f64::from(b.largura), lh / f64::from(b.altura));
    cr.set_source_surface(&superficie, 0.0, 0.0)
        .map_err(|e| e.to_string())?;
    cr.paint().map_err(|e| e.to_string())?;
    cr.restore().map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a4_numa_folha_a4_sai_a_300_dpi_sem_distorcer() {
        let (pw, ph) = (595.0, 842.0);
        let (escala, encaixe) = escala_para(pw, ph, 595.0, 842.0, 600.0).unwrap();
        assert!((encaixe - 1.0).abs() < 1e-9);
        assert!((escala - 300.0 / 72.0).abs() < 1e-9, "teto de 300 dpi");
    }

    #[test]
    fn pagina_grande_encolhe_para_caber_e_respeita_os_tetos() {
        // Pôster A0 numa folha A4.
        let (escala, encaixe) = escala_para(2384.0, 3370.0, 595.0, 842.0, 300.0).unwrap();
        assert!(encaixe < 0.26);
        let (w, h) = (2384.0 * escala, 3370.0 * escala);
        assert!(w <= f64::from(MAX_LADO_PX) && h <= f64::from(MAX_LADO_PX));
        assert!(w * h * 4.0 <= MAX_BITMAP_BYTES as f64);
        // Página gigante pedindo 300 dpi: os tetos mandam.
        let (escala, _) = escala_para(14_400.0, 14_400.0, 14_400.0, 14_400.0, 300.0).unwrap();
        assert!(14_400.0 * escala <= f64::from(MAX_LADO_PX));
        assert!((14_400.0 * escala).powi(2) * 4.0 <= MAX_BITMAP_BYTES as f64);
    }

    #[test]
    fn pagina_minuscula_nao_passa_da_escala_do_protocolo() {
        // Página de 3 × 3 pt numa folha A4: o encaixe pediria escala ~780.
        let (escala, _) = escala_para(3.0, 3.0, 595.0, 842.0, 300.0).unwrap();
        assert!(escala <= MAX_ESCALA);
        assert!(escala_previa(3.0, 3.0).unwrap() <= MAX_ESCALA);
    }

    #[test]
    fn previa_tem_altura_e_bytes_limitados() {
        // Página estreita e alta (20 × 780 pt): antes virava 420 × 16 380 px (27 MB).
        let e = escala_previa(20.0, 780.0).unwrap();
        assert!((780.0 * e).ceil() <= ALTURA_MAX_PREVIA);
        assert!((20.0 * e).ceil() <= LARGURA_PREVIA);
        // A4 continua com 420 px de largura.
        let e = escala_previa(595.0, 842.0).unwrap();
        assert!((595.0 * e - LARGURA_PREVIA).abs() < 1e-9);
        // Pior caso de toda a prévia.
        let pior = LARGURA_PREVIA * ALTURA_MAX_PREVIA * 4.0 * f64::from(MAX_PAGINAS_PREVIA);
        assert!(pior <= 64.0 * 1024.0 * 1024.0, "{pior} bytes");
        assert!(escala_previa(0.0, 10.0).is_none());
        assert!(escala_previa(f64::INFINITY, 10.0).is_none());
    }

    #[test]
    fn entradas_invalidas_nao_geram_escala() {
        assert!(escala_para(0.0, 842.0, 595.0, 842.0, 300.0).is_none());
        assert!(escala_para(595.0, 842.0, 0.0, 842.0, 300.0).is_none());
        assert!(escala_para(f64::NAN, 842.0, 595.0, 842.0, 300.0).is_none());
        assert!(escala_para(595.0, 842.0, 595.0, 842.0, -1.0).is_none());
    }

    #[test]
    fn uma_impressao_por_vez() {
        let primeira = Vez::pegar().expect("livre");
        assert!(Vez::pegar().is_none(), "segunda impressão recusada");
        drop(primeira);
        assert!(Vez::pegar().is_some(), "liberada ao soltar");
    }
}
