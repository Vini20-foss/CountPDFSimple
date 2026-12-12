//! `cps` — interface GTK4 + libadwaita do CountPDFSimple.
//!
//! A interface nunca interpreta o PDF: lança `cps-render`, entrega **só o descritor** e valida
//! bitmaps e textos recebidos por `memfd` selado antes de exibir ou copiar.

mod alinhado;
mod dicas;
mod tema;
mod validacao;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io;
use std::os::fd::{AsFd, AsRawFd, FromRawFd, IntoRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use gtk4 as gtk;
use libadwaita as adw;

use adw::prelude::*;
use protocolo::{CABECALHO_LEN, MAX_MENSAGEM, Pedido, Resposta, RetanguloPt};

const TIMEOUT: Duration = Duration::from_secs(10);
const MAX_PDF: u64 = 512 * 1024 * 1024;
const MAX_SLOTS: usize = 2_000;
const MAX_PAINEL: usize = 2_000;
const LARGURA_MINIATURA: u32 = 150;
const CACHE_BYTES: usize = 192 * 1024 * 1024;
const TILE: u32 = 512;
/// App id: casa com o nome do `.desktop` e do ícone instalados.
const ID_APP: &str = "org.countpdfsimple.CPS";
const TILE_MARGEM: u32 = 256;
const MAX_TILES_PENDENTES: usize = 32;
const ESPACO_ENTRE_PAGINAS: i32 = 18;
const PASSO_SETA: f64 = 90.0;

enum Comando {
    Tamanho {
        id: u32,
        pagina: u32,
        escala: f64,
    },
    Tile {
        id: u32,
        pagina: u32,
        escala: f64,
        x: u32,
        y: u32,
        largura: u32,
        altura: u32,
    },
    Miniatura {
        id: u32,
        pagina: u32,
        largura: u32,
    },
    SelecionarTexto {
        id: u32,
        pagina: u32,
        x1_pt: f64,
        y1_pt: f64,
        x2_pt: f64,
        y2_pt: f64,
    },
    BuscarPagina {
        geracao_busca: u32,
        id: u32,
        pagina: u32,
        termo: String,
    },
    Encerrar,
}

struct Resultado {
    id: u32,
    geracao_busca: Option<u32>,
    resposta: Result<(Resposta, Option<OwnedFd>), String>,
}

struct Documento {
    paginas: u32,
    pagina: u32,
    escala: f64,
    javascript: bool,
    anexos: u32,
    bytes: u64,
    comandos: Sender<Comando>,
    ultima_busca: Arc<AtomicU32>,
    filho: Child,
}

impl Drop for Documento {
    fn drop(&mut self) {
        let _ = self.comandos.send(Comando::Encerrar);
        let _ = self.filho.kill();
        let _ = self.filho.wait();
    }
}

type ChaveTile = (u32, u32, u32, u32); // página, escala (milésimos), tx, ty

struct ItemCache {
    chave: ChaveTile,
    textura: gtk::gdk::MemoryTexture,
    bytes: usize,
}

#[derive(Default)]
struct Cache {
    itens: VecDeque<ItemCache>,
    bytes: usize,
}

impl Cache {
    fn obter(&mut self, chave: ChaveTile) -> Option<gtk::gdk::MemoryTexture> {
        let pos = self.itens.iter().position(|i| i.chave == chave)?;
        let item = self.itens.remove(pos)?;
        let textura = item.textura.clone();
        self.itens.push_back(item);
        Some(textura)
    }

    fn inserir(&mut self, chave: ChaveTile, textura: gtk::gdk::MemoryTexture, bytes: usize) {
        if self.itens.iter().any(|i| i.chave == chave) {
            return;
        }
        self.itens.push_back(ItemCache {
            chave,
            textura,
            bytes,
        });
        self.bytes += bytes;
        while self.bytes > CACHE_BYTES && self.itens.len() > 1 {
            if let Some(velho) = self.itens.pop_front() {
                self.bytes = self.bytes.saturating_sub(velho.bytes);
            }
        }
    }

    fn limpar(&mut self) {
        self.itens.clear();
        self.bytes = 0;
    }
}

struct Slot {
    caixa: gtk::Box,
    sobreposicao: gtk::Overlay,
    canvas: alinhado::FixedAlinhado,
    camada: gtk::DrawingArea,
    selecao_caixa: gtk::Box,
    tamanho: Cell<(u32, u32)>,
    escala_desenho: Rc<Cell<f64>>,
    selecao_pt: Rc<Cell<Option<RetanguloPt>>>,
    achados_pt: Rc<RefCell<Vec<RetanguloPt>>>,
    tiles: RefCell<HashMap<(u32, u32), gtk::Picture>>,
    pedidos: RefCell<HashSet<(u32, u32)>>,
    /// Escala de renderização (zoom × escala do monitor, em milésimos) dos tiles exibidos.
    /// Os tiles vivem em pixels do **dispositivo**; se a escala do monitor muda (janela
    /// arrastada para outro monitor, escala fracionária alterada), os tiles antigos são
    /// descartados e pedidos de novo, em vez de esticados (o que borrava o texto).
    escala_tiles: Cell<u32>,
}

impl Slot {
    fn nova() -> Rc<Slot> {
        let canvas = alinhado::FixedAlinhado::default();
        canvas.set_halign(gtk::Align::Center);

        let camada = gtk::DrawingArea::new();
        camada.set_can_target(false);
        camada.set_halign(gtk::Align::Fill);
        camada.set_valign(gtk::Align::Fill);

        // Seleção viva = widget pequeno (posicionado por margens). Mover a seleção não
        // invalida a página inteira, o que eliminava o tremor ao arrastar.
        let selecao_caixa = gtk::Box::new(gtk::Orientation::Vertical, 0);
        selecao_caixa.set_can_target(false);
        selecao_caixa.set_halign(gtk::Align::Start);
        selecao_caixa.set_valign(gtk::Align::Start);
        selecao_caixa.add_css_class("selecao-texto");
        selecao_caixa.set_visible(false);

        let escala_desenho = Rc::new(Cell::new(1.0f64));
        let selecao_pt: Rc<Cell<Option<RetanguloPt>>> = Rc::new(Cell::new(None));
        let achados_pt: Rc<RefCell<Vec<RetanguloPt>>> = Rc::new(RefCell::new(Vec::new()));

        {
            let escala = escala_desenho.clone();
            let achados = achados_pt.clone();
            camada.set_draw_func(move |_, cr, _, _| {
                let e = escala.get();
                // Destaque âmbar das ocorrências da busca textual na página.
                for r in achados.borrow().iter() {
                    let x = r.x1 * e;
                    let y = r.y1 * e;
                    let w = (r.x2 - r.x1).max(2.0) * e;
                    let h = (r.y2 - r.y1).max(2.0) * e;
                    cr.set_source_rgba(0.96, 0.76, 0.07, 0.36);
                    cr.rectangle(x, y, w, h);
                    let _ = cr.fill_preserve();
                    cr.set_source_rgba(0.85, 0.58, 0.0, 0.90);
                    cr.set_line_width(1.5);
                    let _ = cr.stroke();
                }
            });
        }

        let sobreposicao = gtk::Overlay::new();
        sobreposicao.set_halign(gtk::Align::Center);
        sobreposicao.set_focusable(false);
        sobreposicao.set_child(Some(&canvas));
        sobreposicao.add_overlay(&camada);
        sobreposicao.add_overlay(&selecao_caixa);
        sobreposicao.set_cursor_from_name(Some("text"));

        let caixa = gtk::Box::new(gtk::Orientation::Vertical, 0);
        caixa.append(&sobreposicao);
        Rc::new(Slot {
            caixa,
            sobreposicao,
            canvas,
            camada,
            selecao_caixa,
            tamanho: Cell::new((0, 0)),
            escala_desenho,
            selecao_pt,
            achados_pt,
            tiles: RefCell::new(HashMap::new()),
            pedidos: RefCell::new(HashSet::new()),
            escala_tiles: Cell::new(0),
        })
    }

    fn altura(&self, escala: f64) -> f64 {
        let (_, altura) = self.tamanho.get();
        if altura > 0 {
            f64::from(altura)
        } else {
            792.0 * escala
        }
    }

    fn dimensionar(&self, largura: i32, altura: i32, escala: f64) {
        self.escala_desenho.set(escala);
        self.canvas.set_size_request(largura, altura);
        self.camada.set_content_width(largura);
        self.camada.set_content_height(altura);
        self.camada.queue_draw();
    }

    /// Atualiza a seleção e invalida **apenas** a faixa afetada (união do retângulo antigo com o
    /// novo), em vez de repintar a página inteira a cada movimento do mouse.
    fn marcar_selecao(&self, novo: Option<RetanguloPt>) {
        self.selecao_pt.set(novo);
        let e = self.escala_desenho.get().max(0.01);
        match novo {
            None => self.selecao_caixa.set_visible(false),
            Some(r) => {
                let x = (r.x1.min(r.x2) * e).floor().max(0.0) as i32;
                let y = (r.y1.min(r.y2) * e).floor().max(0.0) as i32;
                let w = ((r.x1.max(r.x2) - r.x1.min(r.x2)) * e).ceil().max(2.0) as i32;
                let h = ((r.y1.max(r.y2) - r.y1.min(r.y2)) * e).ceil().max(2.0) as i32;
                self.selecao_caixa.set_margin_start(x);
                self.selecao_caixa.set_margin_top(y);
                self.selecao_caixa.set_size_request(w, h);
                self.selecao_caixa.set_visible(true);
            }
        }
    }

    fn limpar(&self) {
        self.descartar_tiles();
        self.tamanho.set((0, 0));
        self.dimensionar(0, 0, self.escala_desenho.get());
    }

    /// Remove os tiles exibidos sem mexer no tamanho da página.
    fn descartar_tiles(&self) {
        while let Some(filho) = self.canvas.first_child() {
            self.canvas.remove(&filho);
        }
        self.tiles.borrow_mut().clear();
        self.pedidos.borrow_mut().clear();
        self.escala_tiles.set(0);
    }

    /// Exibe um tile renderizado em pixels do dispositivo. `fator` = escala do monitor usada
    /// no pedido: o tile ocupa `TILE / fator` pixels lógicos, de modo que cada texel cai
    /// exatamente sobre um pixel físico (sem reamostragem — é isso que mantém o texto nítido
    /// em HiDPI e em escala fracionária no Wayland).
    fn mostrar(&self, tx: u32, ty: u32, fator: f64, textura: &gtk::gdk::MemoryTexture) {
        let chave = (tx, ty);
        let mut tiles = self.tiles.borrow_mut();
        if let Some(imagem) = tiles.get(&chave) {
            imagem.set_paintable(Some(textura));
            return;
        }
        let imagem = gtk::Picture::new();
        imagem.set_content_fit(gtk::ContentFit::Fill);
        imagem.set_can_shrink(false);
        imagem.set_size_request(textura.width(), textura.height());
        imagem.set_paintable(Some(textura));
        self.canvas.put(&imagem, 0.0, 0.0);
        let inverso = (1.0 / fator) as f32;
        let transformacao = gtk::gsk::Transform::new()
            .translate(&gtk::graphene::Point::new(
                (f64::from(tx * TILE) / fator) as f32,
                (f64::from(ty * TILE) / fator) as f32,
            ))
            .scale(inverso, inverso);
        self.canvas
            .set_child_transform(&imagem, Some(&transformacao));
        tiles.insert(chave, imagem);
    }
}

struct Tela {
    janela: adw::ApplicationWindow,
    paginas_box: gtk::Box,
    pagina_rotulo: gtk::Label,
    status: gtk::Label,
    anterior: gtk::Button,
    proxima: gtk::Button,
    modo_arrastar: gtk::ToggleButton,
    aviso: adw::Banner,
    zoom_rotulo: gtk::Label,
    pagina_entrada: gtk::Entry,
    busca_entrada: gtk::Entry,
    busca_resumo: gtk::Label,
    rolagem: gtk::ScrolledWindow,
    painel: gtk::Revealer,
    lista: gtk::ListBox,
    miniaturas: RefCell<Vec<gtk::Picture>>,
    rotulos_painel: RefCell<Vec<gtk::Label>>,
    miniaturas_pedidas: RefCell<HashSet<usize>>,
    miniatura_ids: RefCell<HashMap<u32, usize>>,
    bloqueio_selecao: Cell<bool>,
    doc: RefCell<Option<Documento>>,
    cache: RefCell<Cache>,
    slots: RefCell<Vec<Rc<Slot>>>,
    ids_tamanho: RefCell<HashMap<u32, usize>>,
    tile_ids: RefCell<HashMap<u32, (usize, u32, u32, u32)>>,
    tiles_pendentes: Cell<usize>,
    vivo: Cell<bool>,
    pilha: gtk::Stack,
    spinner: gtk::Spinner,
    zoom_menos: gtk::Button,
    zoom_mais: gtk::Button,
    ajustar: gtk::Button,
    id_selecao: Cell<u32>,
    texto_selecionado: RefCell<String>,
    copiar_ao_chegar: Cell<bool>,
    origem_copia: Cell<&'static str>,
    tempos: RefCell<HashMap<u32, Instant>>,
    busca_inicio: RefCell<Option<Instant>>,
    sombra: telemetria::Telemetria,
    termo_busca_ativo: RefCell<String>,
    sequencia_debounce_busca: Cell<u32>,
    geracao_busca_ui: Cell<u32>,
    paginas_com_achados: Cell<u32>,
    ocorrencias_totais: Cell<u32>,
    paginas_buscadas: Cell<u32>,
    geracao: Cell<u64>,
    proximo_id: Cell<u32>,
}

/// Diretório de libexec fixado na compilação (`CPS_LIBEXECDIR`), usado por pacotes: Debian/Arch
/// instalam em `/usr/libexec/countpdfsimple` e Flatpak em `/app/libexec/countpdfsimple`, onde a
/// busca por `~/.local` e `/usr/local` não chegaria. Só vale caminho absoluto.
const LIBEXEC_COMPILADO: Option<&str> = option_env!("CPS_LIBEXECDIR");

/// Ordem de busca do renderizador: ao lado do `cps` (build de desenvolvimento), depois o libexec
/// fixado na compilação (pacote), `~/.local/libexec` (instalação de usuário) e `/usr/local/libexec`
/// (instalação do sistema). O libexec do pacote vem antes do de usuário para que um `cps` de pacote
/// não pegue um `cps-render` antigo esquecido em `~/.local` (protocolo de outra versão).
fn candidatos_renderizador(
    exe: &Path,
    libexec: Option<&Path>,
    home: Option<&Path>,
) -> Vec<PathBuf> {
    let mut candidatos = Vec::new();
    let mut incluir = |caminho: PathBuf| {
        if !candidatos.contains(&caminho) {
            candidatos.push(caminho);
        }
    };
    if let Some(dir) = exe.parent() {
        incluir(dir.join("cps-render"));
        // Layout de prefixo relativo ao próprio executável (<prefixo>/bin/cps →
        // <prefixo>/libexec/countpdfsimple/cps-render): o pacote binário funciona extraído em
        // qualquer pasta, em /opt ou em ~/.local sem recompilar. `current_exe` já resolve links
        // simbólicos (/proc/self/exe), então um link em /usr/local/bin aponta para o prefixo real.
        if let Some(prefixo) = dir.parent() {
            incluir(prefixo.join("libexec/countpdfsimple/cps-render"));
        }
    }
    if let Some(dir) = libexec.filter(|d| d.is_absolute()) {
        incluir(dir.join("cps-render"));
    }
    if let Some(home) = home {
        incluir(home.join(".local/libexec/countpdfsimple/cps-render"));
    }
    incluir(PathBuf::from(
        "/usr/local/libexec/countpdfsimple/cps-render",
    ));
    candidatos
}

fn caminho_renderizador() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("localizar cps: {e}"))?;
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let libexec = LIBEXEC_COMPILADO.map(Path::new);
    let candidatos = candidatos_renderizador(&exe, libexec, home.as_deref());
    candidatos
        .iter()
        .find(|caminho| caminho.is_file())
        .cloned()
        .ok_or_else(|| {
            let lista: Vec<String> = candidatos.iter().map(|c| c.display().to_string()).collect();
            format!(
                "cps-render não encontrado (procurei em: {})",
                lista.join(", ")
            )
        })
}

/// Variáveis que o renderizador recebe; todo o resto do ambiente da GUI fica de fora.
///
/// `HOME` alimenta as regras de fontes do Landlock; `XDG_*_HOME` e `FONTCONFIG_*` dizem ao
/// fontconfig onde ler; locale só para conversões de texto. Fora, de propósito: tokens,
/// `SSH_AUTH_SOCK`, `DBUS_SESSION_BUS_ADDRESS`, `XDG_RUNTIME_DIR`, `WAYLAND_DISPLAY`,
/// `DISPLAY`, `PATH` (o renderizador não executa nada). `PWD` é fixado em `/` (EP-095).
const AMBIENTE_RENDERIZADOR: &[&str] = &[
    "HOME",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "XDG_CACHE_HOME",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "FONTCONFIG_FILE",
    "FONTCONFIG_PATH",
];

fn ambiente_renderizador<I>(origem: I) -> Vec<(std::ffi::OsString, std::ffi::OsString)>
where
    I: IntoIterator<Item = (std::ffi::OsString, std::ffi::OsString)>,
{
    origem
        .into_iter()
        .filter(|(k, _)| AMBIENTE_RENDERIZADOR.iter().any(|p| k.as_os_str() == *p))
        .collect()
}

/// Comando do renderizador com ambiente limpo e diretório `/`. O `pre_exec` que põe o
/// socket na posição 3 fica com quem chama.
fn comando_renderizador<I>(bin: &Path, origem: I) -> Command
where
    I: IntoIterator<Item = (std::ffi::OsString, std::ffi::OsString)>,
{
    let mut comando = Command::new(bin);
    comando
        .env_clear()
        .envs(ambiente_renderizador(origem))
        .env("PWD", "/")
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    comando
}

/// Zoom a aplicar durante a pinça: `base` = zoom no início do gesto, `fator` = escala acumulada
/// do gesto. Durante o gesto só devolve um valor se ele se afastar ≥ 8% do zoom atual (evita
/// re-renderizar a cada quadro); ao soltar (`fim`), devolve o valor final se mudou algo.
fn passo_pinca(base: f64, fator: f64, atual: f64, fim: bool) -> Option<f64> {
    if !(base.is_finite() && fator.is_finite() && atual.is_finite()) || fator <= 0.0 {
        return None;
    }
    let alvo = (base * fator).clamp(0.25, 8.0);
    let limiar = if fim { 0.005 } else { 0.08 };
    ((alvo / atual - 1.0).abs() >= limiar).then_some(alvo)
}

fn milesimos(escala: f64) -> u32 {
    (escala * 1000.0).round().clamp(0.0, f64::from(u32::MAX)) as u32
}

/// Envia um pedido e espera a resposta correspondente (com timeout de leitura).
fn trocar(
    sock: &OwnedFd,
    id: u32,
    pedido: &Pedido,
    anexo: Option<std::os::fd::BorrowedFd<'_>>,
) -> Result<(Resposta, Option<OwnedFd>), String> {
    let quadro = protocolo::codificar_pedido(id, pedido).map_err(|e| e.to_string())?;
    transporte::enviar(sock, &quadro, anexo).map_err(|e| format!("enviar: {e}"))?;

    let mut buf = vec![0u8; CABECALHO_LEN + MAX_MENSAGEM];
    loop {
        match transporte::receber(sock, &mut buf) {
            Ok((0, _)) => return Err("o renderizador encerrou a conexão".into()),
            Ok((n, fd)) => {
                let (id_resposta, resposta) = protocolo::decodificar_resposta(&buf[..n])
                    .map_err(|e| format!("resposta inválida: {e}"))?;
                if id_resposta != id {
                    return Err(format!("resposta com id {id_resposta}, esperado {id}"));
                }
                return Ok((resposta, fd));
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("receber: {e}")),
        }
    }
}

fn iniciar_worker(
    sock: OwnedFd,
    comandos: Receiver<Comando>,
    respostas: async_channel::Sender<Resultado>,
    ultima_busca: Arc<AtomicU32>,
) {
    std::thread::spawn(move || {
        while let Ok(comando) = comandos.recv() {
            let (id, geracao_busca, pedido) = match comando {
                Comando::Tamanho { id, pagina, escala } => {
                    (id, None, Pedido::Tamanho { pagina, escala })
                }
                Comando::Tile {
                    id,
                    pagina,
                    escala,
                    x,
                    y,
                    largura,
                    altura,
                } => (
                    id,
                    None,
                    Pedido::Tile {
                        pagina,
                        escala,
                        x,
                        y,
                        largura,
                        altura,
                    },
                ),
                Comando::Miniatura {
                    id,
                    pagina,
                    largura,
                } => (id, None, Pedido::Miniatura { pagina, largura }),
                Comando::SelecionarTexto {
                    id,
                    pagina,
                    x1_pt,
                    y1_pt,
                    x2_pt,
                    y2_pt,
                } => (
                    id,
                    None,
                    Pedido::SelecionarTexto {
                        pagina,
                        x1_pt,
                        y1_pt,
                        x2_pt,
                        y2_pt,
                    },
                ),
                Comando::BuscarPagina {
                    geracao_busca,
                    id,
                    pagina,
                    termo,
                } => {
                    // Busca antiga é descartada sem ocupar o renderizador.
                    if ultima_busca.load(Ordering::Relaxed) != geracao_busca {
                        continue;
                    }
                    (id, Some(geracao_busca), Pedido::Buscar { pagina, termo })
                }
                Comando::Encerrar => break,
            };
            let resposta = trocar(&sock, id, &pedido, None);
            if respostas
                .send_blocking(Resultado {
                    id,
                    geracao_busca,
                    resposta,
                })
                .is_err()
            {
                break;
            }
        }
    });
}

fn iniciar(
    caminho: &Path,
    escala: f64,
) -> Result<(Documento, async_channel::Receiver<Resultado>), String> {
    let arquivo =
        std::fs::File::open(caminho).map_err(|e| format!("abrir {}: {e}", caminho.display()))?;
    let meta = arquivo
        .metadata()
        .map_err(|e| format!("estat {}: {e}", caminho.display()))?;
    if !meta.is_file() {
        return Err("o caminho não é um arquivo regular".into());
    }
    if meta.len() > MAX_PDF {
        return Err(format!("arquivo de {} bytes excede o limite", meta.len()));
    }

    // SAFETY: o descritor sai do File; passa a pertencer ao OwnedFd e depois ao handshake.
    let pdf = unsafe { OwnedFd::from_raw_fd(arquivo.into_raw_fd()) };
    let (sock, render) = transporte::par().map_err(|e| format!("socketpair: {e}"))?;
    transporte::definir_timeout_leitura(&sock, TIMEOUT).map_err(|e| format!("timeout: {e}"))?;

    let bin = caminho_renderizador()?;
    let mut comando = comando_renderizador(&bin, std::env::vars_os());
    comando.arg("--socket").arg("3");
    // SAFETY: pre_exec roda após o fork; dup2 é async-signal-safe. O filho recebe a ponta do
    // renderizador na posição 3, que é o contrato do modo `--socket`.
    unsafe {
        comando.pre_exec(move || {
            if libc::dup2(render.as_raw_fd(), 3) < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut filho = comando
        .spawn()
        .map_err(|e| format!("iniciar {}: {e}", bin.display()))?;
    drop(comando);

    let aberto = trocar(&sock, 1, &Pedido::Abrir { senha: None }, Some(pdf.as_fd()));
    let (paginas, javascript, anexos) = match aberto {
        Ok((
            Resposta::Aberto {
                paginas,
                javascript,
                anexos,
            },
            _,
        )) => (paginas, javascript, anexos),
        Ok((Resposta::Erro { codigo }, _)) => {
            encerrar(&mut filho);
            return Err(format!("documento recusado (código {codigo})"));
        }
        Ok(_) => {
            encerrar(&mut filho);
            return Err("resposta inesperada ao abrir".into());
        }
        Err(e) => {
            encerrar(&mut filho);
            return Err(e);
        }
    };

    let (tx_comandos, rx_comandos) = mpsc::channel();
    let (tx_respostas, rx_respostas) = async_channel::unbounded();
    let ultima_busca = Arc::new(AtomicU32::new(0));
    iniciar_worker(sock, rx_comandos, tx_respostas, ultima_busca.clone());

    Ok((
        Documento {
            paginas,
            pagina: 0,
            escala,
            javascript,
            anexos,
            bytes: meta.len(),
            comandos: tx_comandos,
            ultima_busca,
            filho,
        },
        rx_respostas,
    ))
}

fn encerrar(filho: &mut Child) {
    let _ = filho.kill();
    let _ = filho.wait();
}

fn textura_memoria(
    dados: &[u8],
    largura: u32,
    altura: u32,
    stride: u32,
) -> gtk::gdk::MemoryTexture {
    let bytes = gtk::glib::Bytes::from(dados);
    gtk::gdk::MemoryTexture::new(
        largura as i32,
        altura as i32,
        gtk::gdk::MemoryFormat::B8g8r8a8Premultiplied,
        &bytes,
        stride as usize,
    )
}

fn ler_bitmap(
    fd: OwnedFd,
    largura: u32,
    altura: u32,
    stride: u32,
) -> Result<(Vec<u8>, u64), String> {
    // Selos antes do tamanho: ver `Memfd::de_fd_recebido`.
    let (mem, selos) =
        transporte::Memfd::de_fd_recebido(fd).map_err(|e| format!("selos do memfd: {e}"))?;
    let tamanho = mem.tamanho() as u64;
    validacao::validar_bitmap(largura, altura, stride, selos, tamanho)
        .map_err(|e| format!("bitmap recusado: {e:?}"))?;
    let mapa = mem
        .mapear_para_leitura()
        .map_err(|e| format!("mapear bitmap: {e}"))?;
    Ok((mapa.as_slice().to_vec(), tamanho))
}

fn ler_texto_selado(fd: OwnedFd, declarado: u32) -> Result<String, String> {
    // Selos antes do tamanho: ver `Memfd::de_fd_recebido`.
    let (mem, selos) = transporte::Memfd::de_fd_recebido(fd)
        .map_err(|e| format!("selos do memfd de texto: {e}"))?;
    validacao::validar_texto_memfd(declarado, selos, mem.tamanho() as u64)
        .map_err(|e| format!("texto recusado: {e:?}"))?;
    let mapa = mem
        .mapear_para_leitura()
        .map_err(|e| format!("mapear texto: {e}"))?;
    validacao::higienizar_texto_copiado(mapa.as_slice())
        .map_err(|e| format!("UTF-8 inválido no texto: {e:?}"))
}

fn escutar(tela: &Rc<Tela>, geracao: u64, respostas: async_channel::Receiver<Resultado>) {
    let t = tela.clone();
    gtk::glib::spawn_future_local(async move {
        while let Ok(resultado) = respostas.recv().await {
            if t.geracao.get() != geracao {
                break;
            }
            t.tratar(resultado);
        }
    });
}

fn alternar_painel(tela: &Rc<Tela>) {
    let aberto = !tela.painel.reveals_child();
    tela.painel.set_reveal_child(aberto);
    tela.sombra.registrar(telemetria::Evento::Painel { aberto });
}

impl Tela {
    fn escala_atual(&self) -> f64 {
        self.doc.borrow().as_ref().map(|d| d.escala).unwrap_or(1.0)
    }

    /// Escala do monitor em que a janela está (pixels físicos por pixel lógico). No Wayland
    /// vem do protocolo `wp_fractional_scale_v1` (ex.: 1,25; 1,5) via `GdkSurface:scale`; no
    /// X11 é o `GDK_SCALE` inteiro. Antes de a janela existir, 1.
    fn escala_tela(&self) -> f64 {
        let s = self
            .janela
            .surface()
            .map(|superficie| superficie.scale())
            .unwrap_or_else(|| f64::from(self.janela.scale_factor()));
        if s.is_finite() {
            s.clamp(1.0, 4.0)
        } else {
            1.0
        }
    }

    /// Fator efetivo para uma página de `maior_lado` pixels lógicos: a escala do monitor,
    /// limitada para que a página em pixels físicos não passe de `MAX_LADO_PX` (o servidor
    /// recusaria o tile com erro de geometria).
    fn fator_pagina(&self, maior_lado: u32) -> f64 {
        let s = self.escala_tela();
        if maior_lado == 0 {
            return s;
        }
        let limite = f64::from(protocolo::MAX_LADO_PX) / f64::from(maior_lado + 1);
        s.min(limite).max(1.0)
    }

    /// A escala do monitor mudou: tiles e miniaturas são pedidos de novo na nova densidade.
    fn escala_tela_mudou(&self) {
        self.sombra.registrar(telemetria::Evento::EscalaTela {
            escala: self.escala_tela(),
        });
        self.atualizar_visivel();
        self.miniaturas_pedidas.borrow_mut().clear();
        self.miniatura_ids.borrow_mut().clear();
        let visiveis: Vec<usize> = self
            .miniaturas
            .borrow()
            .iter()
            .enumerate()
            .filter(|(_, imagem)| imagem.is_mapped())
            .map(|(i, _)| i)
            .collect();
        for indice in visiveis {
            self.pedir_miniatura(indice);
        }
    }

    fn paginas(&self) -> u32 {
        self.doc.borrow().as_ref().map(|d| d.paginas).unwrap_or(0)
    }

    fn novo_id(&self) -> u32 {
        let id = self.proximo_id.get().wrapping_add(1);
        self.proximo_id.set(id);
        id
    }

    fn altura_slot(&self, indice: usize, escala: f64) -> f64 {
        self.slots
            .borrow()
            .get(indice)
            .map(|s| s.altura(escala))
            .unwrap_or(0.0)
    }

    fn offset_pagina(&self, indice: usize) -> f64 {
        let escala = self.escala_atual();
        let slots = self.slots.borrow();
        let mut y = 0.0;
        for slot in slots.iter().take(indice) {
            y += slot.altura(escala) + f64::from(ESPACO_ENTRE_PAGINAS);
        }
        y
    }

    fn estimar(&self, slot: &Slot) {
        let escala = self.escala_atual();
        slot.dimensionar((612.0 * escala) as i32, (792.0 * escala) as i32, escala);
    }

    fn criar_slots(self: &Rc<Self>, paginas: u32) {
        self.limpar_slots();
        let total = (paginas as usize).min(MAX_SLOTS);
        let mut slots = self.slots.borrow_mut();
        for indice in 0..total {
            let slot = Slot::nova();
            self.estimar(&slot);
            Self::conectar_selecao_slot(self, &slot, indice as u32);
            self.paginas_box.append(&slot.caixa);
            slots.push(slot);
        }
        if paginas as usize > MAX_SLOTS {
            let aviso = gtk::Label::new(Some(
                "rolagem contínua limitada a 2 000 páginas; use o campo pág. para saltar",
            ));
            aviso.add_css_class("dim-label");
            self.paginas_box.append(&aviso);
        }
    }

    fn conectar_selecao_slot(tela: &Rc<Self>, slot: &Rc<Slot>, pagina: u32) {
        let origem = Rc::new(Cell::new((0.0f64, 0.0f64)));
        let pan_inicial = Rc::new(Cell::new((0.0f64, 0.0f64)));
        let em_pan = Rc::new(Cell::new(false));

        let arrasto = gtk::GestureDrag::new();
        arrasto.set_button(1);

        {
            let t = tela.clone();
            let s = slot.clone();
            let orig = origem.clone();
            let pan = pan_inicial.clone();
            let modo_pan = em_pan.clone();
            arrasto.connect_drag_begin(move |gesto, x, y| {
                if std::env::var_os("CPS_DEBUG_DRAG").is_some() {
                    eprintln!(
                        "DBG drag_begin x={x} y={y} hand={}",
                        t.modo_arrastar.is_active()
                    );
                }
                let shift = gesto
                    .current_event_state()
                    .contains(gtk::gdk::ModifierType::SHIFT_MASK);
                if t.modo_arrastar.is_active() || shift {
                    modo_pan.set(true);
                    pan.set((
                        t.rolagem.hadjustment().value(),
                        t.rolagem.vadjustment().value(),
                    ));
                    s.sobreposicao.set_cursor_from_name(Some("grabbing"));
                    return;
                }
                modo_pan.set(false);
                orig.set((x, y));
                // Limpa seleção das demais páginas ao iniciar uma nova seleção nesta página.
                for outro in t.slots.borrow().iter() {
                    if !Rc::ptr_eq(outro, &s) {
                        outro.marcar_selecao(None);
                    }
                }
                let e = t.escala_atual().max(0.01);
                let pt = RetanguloPt {
                    x1: (x / e).max(0.0),
                    y1: (y / e).max(0.0),
                    x2: (x / e).max(0.0),
                    y2: (y / e).max(0.0),
                };
                s.marcar_selecao(Some(pt));
            });
        }

        {
            let t = tela.clone();
            let s = slot.clone();
            let orig = origem.clone();
            let pan = pan_inicial.clone();
            let modo_pan = em_pan.clone();
            arrasto.connect_drag_update(move |_, dx, dy| {
                if modo_pan.get() {
                    let (h0, v0) = pan.get();
                    t.rolagem.hadjustment().set_value(h0 - dx);
                    t.rolagem.vadjustment().set_value(v0 - dy);
                    return;
                }
                let (x0, y0) = orig.get();
                let x1 = x0.min(x0 + dx).max(0.0);
                let y1 = y0.min(y0 + dy).max(0.0);
                let x2 = x0.max(x0 + dx).max(x1);
                let y2 = y0.max(y0 + dy).max(y1);
                let e = t.escala_atual().max(0.01);
                s.marcar_selecao(Some(RetanguloPt {
                    x1: x1 / e,
                    y1: y1 / e,
                    x2: x2 / e,
                    y2: y2 / e,
                }));
            });
        }

        {
            let t = tela.clone();
            let s = slot.clone();
            let modo_pan = em_pan;
            arrasto.connect_drag_end(move |_, dx, dy| {
                if modo_pan.get() {
                    let cursor = if t.modo_arrastar.is_active() {
                        "grab"
                    } else {
                        "text"
                    };
                    s.sobreposicao.set_cursor_from_name(Some(cursor));
                    t.atualizar_visivel();
                    return;
                }
                if dx.hypot(dy) < 3.0 {
                    s.marcar_selecao(None);
                    t.texto_selecionado.borrow_mut().clear();
                    return;
                }
                if let Some(r) = s.selecao_pt.get() {
                    t.pedir_selecao_texto(pagina, r);
                }
            });
        }

        slot.sobreposicao.add_controller(arrasto);
    }

    fn pedir_selecao_texto(&self, pagina: u32, r: RetanguloPt) {
        if !self.vivo.get() {
            return;
        }
        let id = self.novo_id();
        self.id_selecao.set(id);
        self.tempos.borrow_mut().insert(id, Instant::now());
        self.sombra
            .registrar(telemetria::Evento::SelecaoIniciada { pagina });
        self.copiar_ao_chegar.set(false);
        let mut guarda = self.doc.borrow_mut();
        let Some(doc) = guarda.as_mut() else {
            return;
        };
        let _ = doc.comandos.send(Comando::SelecionarTexto {
            id,
            pagina,
            x1_pt: r.x1,
            y1_pt: r.y1,
            x2_pt: r.x2,
            y2_pt: r.y2,
        });
    }

    fn copiar_selecao(&self, origem: &'static str) {
        let texto = self.texto_selecionado.borrow().clone();
        if texto.is_empty() {
            if self.id_selecao.get() != 0 {
                self.origem_copia.set(origem);
                self.copiar_ao_chegar.set(true);
                self.status.set_text("extraindo texto selecionado…");
            } else {
                self.sombra.registrar(telemetria::Evento::CopiaSemSelecao);
                self.status
                    .set_text("nenhum texto selecionado (arraste com o mouse sobre o texto)");
            }
            return;
        }
        self.janela.clipboard().set_text(&texto);
        let chars = texto.chars().count();
        self.sombra
            .registrar(telemetria::Evento::Copiado { chars, origem });
        self.status.set_text(&format!(
            "copiado para a área de transferência ({chars} caractere(s))"
        ));
    }

    fn limpar_selecao(&self) {
        self.id_selecao.set(0);
        self.copiar_ao_chegar.set(false);
        self.texto_selecionado.borrow_mut().clear();
        for slot in self.slots.borrow().iter() {
            slot.marcar_selecao(None);
        }
        self.status.set_text("");
    }

    fn iniciar_busca(&self, termo_bruto: &str) {
        let termo = termo_bruto.trim().to_string();
        if *self.termo_busca_ativo.borrow() == termo {
            return;
        }
        *self.termo_busca_ativo.borrow_mut() = termo.clone();
        let nova_geracao = self.geracao_busca_ui.get().wrapping_add(1);
        self.geracao_busca_ui.set(nova_geracao);
        self.paginas_com_achados.set(0);
        self.ocorrencias_totais.set(0);
        self.paginas_buscadas.set(0);

        // Limpa destaques anteriores nas miniaturas e nos slots.
        for slot in self.slots.borrow().iter() {
            let mut achados = slot.achados_pt.borrow_mut();
            if !achados.is_empty() {
                achados.clear();
                slot.camada.queue_draw();
            }
        }
        let rotulos = self.rotulos_painel.borrow();
        let mut filho = self.lista.first_child();
        let mut indice = 0usize;
        while let Some(widget) = filho {
            if let Ok(linha) = widget.clone().downcast::<gtk::ListBoxRow>() {
                linha.remove_css_class("pagina-achado");
                if let Some(rotulo) = rotulos.get(indice) {
                    rotulo.set_text(&format!("{}", indice + 1));
                }
            }
            filho = widget.next_sibling();
            indice += 1;
        }
        drop(rotulos);

        if termo.is_empty() {
            self.busca_resumo.set_text("Digite e pressione Enter");
            return;
        }
        if termo.len() > protocolo::MAX_TERMO_BUSCA {
            self.busca_resumo.set_text("Termo muito longo");
            return;
        }

        let paginas = self.paginas();
        if paginas == 0 || !self.vivo.get() {
            self.busca_resumo.set_text("Nenhum documento aberto");
            return;
        }

        self.sombra.registrar(telemetria::Evento::BuscaIniciada {
            termo_bytes: termo.len(),
        });
        *self.busca_inicio.borrow_mut() = Some(Instant::now());
        let mut guarda = self.doc.borrow_mut();
        let Some(doc) = guarda.as_mut() else {
            return;
        };
        doc.ultima_busca.store(nova_geracao, Ordering::Relaxed);
        self.busca_resumo.set_text("Buscando…");

        for pagina in 0..paginas {
            let id = self.novo_id();
            let _ = doc.comandos.send(Comando::BuscarPagina {
                geracao_busca: nova_geracao,
                id,
                pagina,
                termo: termo.clone(),
            });
        }
    }

    fn limpar_slots(&self) {
        while let Some(filho) = self.paginas_box.first_child() {
            self.paginas_box.remove(&filho);
        }
        self.slots.borrow_mut().clear();
        self.limpar_selecao();
        self.ids_tamanho.borrow_mut().clear();
        self.tile_ids.borrow_mut().clear();
        self.tiles_pendentes.set(0);
    }

    fn atualizar_visivel(&self) {
        let paginas = self.paginas();
        if paginas == 0 {
            return;
        }
        let escala = self.escala_atual();
        let v = self.rolagem.vadjustment();
        let h = self.rolagem.hadjustment();
        let topo = v.value().max(0.0);
        let base = topo + v.page_size().max(0.0);
        let viewport = v.page_size().max(0.0);
        let mut y = 0.0;
        let mut primeiro = None;
        let mut ultimo = 0usize;
        let total_slots = self.slots.borrow().len();
        for indice in 0..total_slots {
            let altura = self.altura_slot(indice, escala);
            if y + altura >= topo && y <= base {
                primeiro.get_or_insert(indice);
                ultimo = indice;
            }
            y += altura + f64::from(ESPACO_ENTRE_PAGINAS);
        }
        let Some(primeiro) = primeiro else {
            return;
        };

        for indice in primeiro..=ultimo {
            self.garantir_tamanho(indice);
            self.pedir_tiles(indice, topo, base, h.value(), h.page_size());
            // A rolagem move a página sem invalidá-la; o canvas precisa redesenhar para
            // realinhar a origem à grade de pixels físicos (ver alinhado.rs).
            if let Some(slot) = self.slots.borrow().get(indice) {
                slot.canvas.queue_draw();
            }
        }

        // Página atual = a que cobre o centro da área visível.
        let centro = topo + viewport / 2.0;
        let mut y = 0.0;
        let mut atual = 0u32;
        for indice in 0..total_slots {
            let altura = self.altura_slot(indice, escala);
            if centro >= y && centro < y + altura {
                atual = indice as u32;
                break;
            }
            y += altura + f64::from(ESPACO_ENTRE_PAGINAS);
        }
        let mudou_para: Option<u32> = {
            let mut guarda = self.doc.borrow_mut();
            match guarda.as_mut() {
                Some(doc) if doc.pagina != atual => {
                    doc.pagina = atual;
                    Some(atual)
                }
                _ => None,
            }
        };
        if let Some(pagina) = mudou_para {
            self.sombra
                .registrar(telemetria::Evento::PaginaAtual { pagina });
        }
        self.atualizar_cabecalho(atual);
        self.atualizar_controles();
    }

    fn garantir_tamanho(&self, indice: usize) {
        if !self.vivo.get() {
            return;
        }
        let ja_tem = self
            .slots
            .borrow()
            .get(indice)
            .map(|s| s.tamanho.get().0 > 0)
            .unwrap_or(false);
        if ja_tem {
            return;
        }
        if self.ids_tamanho.borrow().values().any(|v| *v == indice) {
            return;
        }
        let id = self.novo_id();
        self.tempos.borrow_mut().insert(id, Instant::now());
        self.ids_tamanho.borrow_mut().insert(id, indice);
        let mut guarda = self.doc.borrow_mut();
        let Some(doc) = guarda.as_mut() else {
            return;
        };
        let _ = doc.comandos.send(Comando::Tamanho {
            id,
            pagina: indice as u32,
            escala: doc.escala,
        });
        self.atualizar_spinner();
    }

    fn pedir_tiles(&self, indice: usize, topo: f64, base: f64, h0: f64, largura_vp: f64) {
        if !self.vivo.get() {
            return;
        }
        let escala = self.escala_atual();
        let (pw, ph) = self
            .slots
            .borrow()
            .get(indice)
            .map(|s| s.tamanho.get())
            .unwrap_or((0, 0));
        if pw == 0 || ph == 0 {
            return;
        }
        // Geometria lógica (rolagem, seleção, achados) continua em pixels lógicos; só a
        // grade de tiles é em pixels físicos: fator = escala do monitor.
        let fator = self.fator_pagina(pw.max(ph));
        let escala_render = escala * fator;
        let escala_m = milesimos(escala_render);
        let fisico = |v: f64| (v * fator).max(0.0);
        let pw_f = (f64::from(pw) * fator).ceil() as u32;
        let ph_f = (f64::from(ph) * fator).ceil() as u32;
        let inicio = self.offset_pagina(indice);
        let ly0 = fisico(topo - inicio) as u32;
        let ly1 = (fisico(base - inicio) as u32)
            .saturating_add((f64::from(TILE_MARGEM) * fator) as u32)
            .min(ph_f);
        let lx0 = fisico(h0) as u32;
        let lx1 = (fisico(h0 + largura_vp) as u32)
            .saturating_add((f64::from(TILE_MARGEM) * fator) as u32)
            .min(pw_f);
        let tx0 = lx0 / TILE;
        let tx1 = lx1.saturating_sub(1) / TILE;
        let ty0 = ly0 / TILE;
        let ty1 = ly1.saturating_sub(1) / TILE;
        if let Some(slot) = self.slots.borrow().get(indice)
            && slot.escala_tiles.get() != escala_m
        {
            slot.descartar_tiles();
            slot.escala_tiles.set(escala_m);
        }

        for ty in ty0..=ty1 {
            for tx in tx0..=tx1 {
                let chave = (indice as u32, escala_m, tx, ty);
                let slot = match self.slots.borrow().get(indice) {
                    Some(s) => s.clone(),
                    None => return,
                };
                if slot.tiles.borrow().contains_key(&(tx, ty)) {
                    continue;
                }
                if let Some(textura) = self.cache.borrow_mut().obter(chave) {
                    slot.mostrar(tx, ty, fator, &textura);
                    continue;
                }
                if self.tiles_pendentes.get() >= MAX_TILES_PENDENTES {
                    return;
                }
                if !slot.pedidos.borrow_mut().insert((tx, ty)) {
                    continue;
                }
                let id = self.novo_id();
                self.tempos.borrow_mut().insert(id, Instant::now());
                self.tile_ids
                    .borrow_mut()
                    .insert(id, (indice, tx, ty, escala_m));
                self.tiles_pendentes.set(self.tiles_pendentes.get() + 1);
                let x = tx * TILE;
                let y = ty * TILE;
                let mut guarda = self.doc.borrow_mut();
                let Some(doc) = guarda.as_mut() else {
                    return;
                };
                let _ = doc.comandos.send(Comando::Tile {
                    id,
                    pagina: indice as u32,
                    escala: escala_render,
                    x,
                    y,
                    largura: TILE.min(pw_f.saturating_sub(x)),
                    altura: TILE.min(ph_f.saturating_sub(y)),
                });
            }
        }
        self.atualizar_spinner();
    }

    fn atualizar_cabecalho(&self, pagina: u32) {
        self.pagina_entrada.set_text(&(pagina + 1).to_string());
        self.pagina_rotulo
            .set_text(&format!("{} / {}", pagina + 1, self.paginas()));
        self.zoom_rotulo
            .set_text(&format!("{:.0}%", self.escala_atual() * 100.0));
    }

    fn tratar(&self, resultado: Resultado) {
        let (resposta, fd) = match resultado.resposta {
            Ok(v) => v,
            Err(e) => {
                // Worker perdeu o renderizador (morte, timeout ou protocolo): não adianta
                // esperar; encerra o processo e deixa a GUI em estado utilizável.
                self.vivo.set(false);
                if let Some(doc) = self.doc.borrow_mut().as_mut() {
                    let _ = doc.filho.kill();
                    let _ = doc.filho.wait();
                }
                self.status
                    .set_text(&format!("renderizador encerrou ({e}) — reabra o documento"));
                return;
            }
        };
        match resposta {
            Resposta::Tamanho {
                pagina,
                largura,
                altura,
            } => {
                let ms = self
                    .tempos
                    .borrow_mut()
                    .remove(&resultado.id)
                    .map(|t| t.elapsed().as_millis() as u64)
                    .unwrap_or(0);
                let indice = self.ids_tamanho.borrow_mut().remove(&resultado.id);
                let Some(indice) = indice else {
                    self.sombra
                        .registrar(telemetria::Evento::RespostaDescartada { motivo: "tamanho" });
                    return;
                };
                if indice as u32 != pagina {
                    self.sombra
                        .registrar(telemetria::Evento::RespostaDescartada { motivo: "pagina" });
                    return;
                }
                let escala = self.escala_atual();
                if let Some(slot) = self.slots.borrow().get(indice) {
                    slot.tamanho.set((largura, altura));
                    slot.dimensionar(largura as i32, altura as i32, escala);
                }
                self.sombra
                    .registrar(telemetria::Evento::TamanhoChegou { pagina, ms });
                self.status.set_text("");
                self.atualizar_visivel();
            }
            Resposta::Tile {
                pagina,
                largura,
                altura,
                stride,
                ..
            } => {
                let ms = self
                    .tempos
                    .borrow_mut()
                    .remove(&resultado.id)
                    .map(|t| t.elapsed().as_millis() as u64)
                    .unwrap_or(0);
                let info = self.tile_ids.borrow_mut().remove(&resultado.id);
                self.tiles_pendentes
                    .set(self.tiles_pendentes.get().saturating_sub(1));
                let Some((indice, tx, ty, escala_m)) = info else {
                    self.sombra
                        .registrar(telemetria::Evento::RespostaDescartada { motivo: "tile" });
                    return;
                };
                let Some(fd) = fd else {
                    return;
                };
                if let Ok((bytes, _)) = ler_bitmap(fd, largura, altura, stride) {
                    let textura = textura_memoria(&bytes, largura, altura, stride);
                    let total = (largura as usize)
                        .saturating_mul(altura as usize)
                        .saturating_mul(4);
                    self.cache.borrow_mut().inserir(
                        (pagina, escala_m, tx, ty),
                        textura.clone(),
                        total,
                    );
                    if let Some(slot) = self.slots.borrow().get(indice) {
                        let _ = slot.pedidos.borrow_mut().remove(&(tx, ty));
                        // Tile de uma densidade antiga (monitor mudou no meio do caminho):
                        // fica no cache, mas não é exibido esticado.
                        let escala_render = f64::from(escala_m) / 1000.0;
                        let fator = escala_render / self.escala_atual();
                        if slot.escala_tiles.get() == escala_m && fator.is_finite() && fator > 0.0 {
                            slot.mostrar(tx, ty, fator, &textura);
                        }
                    }
                    self.sombra
                        .registrar(telemetria::Evento::TileChegou { pagina, tx, ty, ms });
                }
                self.atualizar_visivel();
            }
            Resposta::TextoSelecionado { pagina, tamanho } => {
                let ms = self
                    .tempos
                    .borrow_mut()
                    .remove(&resultado.id)
                    .map(|t| t.elapsed().as_millis() as u64)
                    .unwrap_or(0);
                if resultado.id != self.id_selecao.get() {
                    self.sombra
                        .registrar(telemetria::Evento::RespostaDescartada { motivo: "selecao" });
                    return;
                }
                self.sombra.registrar(telemetria::Evento::TextoSelecionado {
                    pagina,
                    bytes: tamanho,
                    ms,
                });
                if tamanho == 0 {
                    self.texto_selecionado.borrow_mut().clear();
                    self.status.set_text("nenhum texto na área selecionada");
                    return;
                }
                let Some(fd) = fd else {
                    self.status.set_text("texto chegou sem descritor");
                    return;
                };
                match ler_texto_selado(fd, tamanho) {
                    Ok(limpo) => {
                        let chars = limpo.chars().count();
                        let resumo: String = limpo
                            .chars()
                            .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
                            .take(48)
                            .collect();
                        *self.texto_selecionado.borrow_mut() = limpo;
                        if self.copiar_ao_chegar.take() {
                            self.copiar_selecao(self.origem_copia.get());
                        } else if chars > 0 {
                            self.status.set_text(&format!(
                                "selecionado ({chars} car.): \"{resumo}\" — Ctrl+C ou botão direito → Copiar"
                            ));
                        } else {
                            self.status.set_text("nenhum texto na área selecionada");
                        }
                    }
                    Err(e) => self.status.set_text(&e),
                }
            }
            Resposta::Achados {
                pagina,
                total,
                retangulos,
            } => {
                if resultado.geracao_busca != Some(self.geracao_busca_ui.get()) {
                    self.sombra
                        .registrar(telemetria::Evento::RespostaDescartada { motivo: "busca" });
                    return;
                }
                let indice = pagina as usize;
                if total > 0 {
                    self.paginas_com_achados
                        .set(self.paginas_com_achados.get().saturating_add(1));
                    self.ocorrencias_totais
                        .set(self.ocorrencias_totais.get().saturating_add(total));

                    if let Some(slot) = self.slots.borrow().get(indice) {
                        *slot.achados_pt.borrow_mut() = retangulos;
                        slot.camada.queue_draw();
                    }
                    if let Some(linha) = self.lista.row_at_index(pagina as i32) {
                        linha.add_css_class("pagina-achado");
                    }
                    if let Some(rotulo) = self.rotulos_painel.borrow().get(indice) {
                        rotulo.set_text(&format!("pág. {}  •  {} achado(s)", indice + 1, total));
                    }
                }

                self.contabilizar_pagina_buscada();
            }
            Resposta::Pagina { .. } => {}
            Resposta::Miniatura {
                pagina,
                largura,
                altura,
                stride,
            } => {
                let ms = self
                    .tempos
                    .borrow_mut()
                    .remove(&resultado.id)
                    .map(|t| t.elapsed().as_millis() as u64)
                    .unwrap_or(0);
                let indice = self.miniatura_ids.borrow_mut().remove(&resultado.id);
                let (Some(indice), Some(fd)) = (indice, fd) else {
                    return;
                };
                if let Ok((bytes, _)) = ler_bitmap(fd, largura, altura, stride) {
                    let textura = textura_memoria(&bytes, largura, altura, stride);
                    if let Some(imagem) = self.miniaturas.borrow().get(indice) {
                        imagem.set_paintable(Some(&textura));
                    }
                }
                self.sombra
                    .registrar(telemetria::Evento::MiniaturaChegou { pagina, ms });
            }
            Resposta::Erro { codigo } => {
                if resultado.geracao_busca == Some(self.geracao_busca_ui.get()) {
                    self.contabilizar_pagina_buscada();
                }
                // O protocolo só carrega o código, mas o frame traz o id do pedido.
                // Limpar a contabilidade evita que um erro deixe tile/tamanho/miniatura
                // "pendentes" para sempre (spinner preso e pedidos nunca repetidos).
                self.tempos.borrow_mut().remove(&resultado.id);
                if let Some((indice, tx, ty, _)) = self.tile_ids.borrow_mut().remove(&resultado.id)
                {
                    self.tiles_pendentes
                        .set(self.tiles_pendentes.get().saturating_sub(1));
                    if let Some(slot) = self.slots.borrow().get(indice) {
                        let _ = slot.pedidos.borrow_mut().remove(&(tx, ty));
                    }
                }
                self.ids_tamanho.borrow_mut().remove(&resultado.id);
                self.miniatura_ids.borrow_mut().remove(&resultado.id);
                if self.id_selecao.get() == resultado.id {
                    self.id_selecao.set(0);
                }
                self.sombra
                    .registrar(telemetria::Evento::RenderErro { codigo });
                self.status
                    .set_text(&format!("renderizador recusou (código {codigo})"));
                self.atualizar_controles();
            }
            Resposta::Aberto { .. } => {}
        }
    }

    /// Conta uma página consultada e fecha o resumo quando todas responderam.
    /// Chamado também quando a página volta como `Erro` (ex.: retângulo acima do teto):
    /// sem isso o painel ficaria em "Buscando…" para sempre.
    fn contabilizar_pagina_buscada(&self) {
        let buscadas = self.paginas_buscadas.get().saturating_add(1);
        self.paginas_buscadas.set(buscadas);
        let pags = self.paginas_com_achados.get();
        let ocorrs = self.ocorrencias_totais.get();
        let total_doc = self.paginas();
        if buscadas >= total_doc {
            let ms = self
                .busca_inicio
                .borrow_mut()
                .take()
                .map(|t| t.elapsed().as_millis() as u64)
                .unwrap_or(0);
            self.sombra.registrar(telemetria::Evento::BuscaConcluida {
                paginas_com_achados: pags,
                ocorrencias: ocorrs,
                paginas_buscadas: total_doc,
                ms,
            });
        }
        if buscadas < total_doc {
            self.busca_resumo.set_text(&format!(
                "Buscando ({buscadas}/{total_doc})… {pags} pág. ({ocorrs} ocorr.)"
            ));
        } else if pags == 0 {
            self.busca_resumo.set_text("Nenhuma página contém o termo");
        } else {
            self.busca_resumo
                .set_text(&format!("{pags} página(s) destacada(s) ({ocorrs} ocorr.)"));
        }
    }

    fn limpar_painel(&self) {
        while let Some(filho) = self.lista.first_child() {
            self.lista.remove(&filho);
        }
        self.miniaturas.borrow_mut().clear();
        self.rotulos_painel.borrow_mut().clear();
        self.miniaturas_pedidas.borrow_mut().clear();
        self.miniatura_ids.borrow_mut().clear();
    }

    fn preparar_painel(self: &Rc<Self>, paginas: u32) {
        self.limpar_painel();
        let total = (paginas as usize).min(MAX_PAINEL);
        {
            let mut miniaturas = self.miniaturas.borrow_mut();
            let mut rotulos = self.rotulos_painel.borrow_mut();
            for indice in 0..total {
                let imagem = gtk::Picture::new();
                imagem.set_content_fit(gtk::ContentFit::Contain);
                imagem.set_size_request(i32::try_from(LARGURA_MINIATURA).unwrap_or(150), 190);
                let numero = gtk::Label::new(Some(&format!("{}", indice + 1)));
                numero.add_css_class("caption");
                let caixa = gtk::Box::new(gtk::Orientation::Vertical, 2);
                caixa.append(&imagem);
                caixa.append(&numero);
                let linha = gtk::ListBoxRow::new();
                linha.set_child(Some(&caixa));
                let tela = self.clone();
                linha.connect_map(move |_| tela.pedir_miniatura(indice));
                self.lista.append(&linha);
                miniaturas.push(imagem);
                rotulos.push(numero);
            }
        }
        if paginas as usize > MAX_PAINEL {
            let aviso = gtk::Label::new(Some("demais páginas não listadas"));
            aviso.add_css_class("dim-label");
            let linha = gtk::ListBoxRow::new();
            linha.set_child(Some(&aviso));
            linha.set_selectable(false);
            self.lista.append(&linha);
        }
    }

    fn pedir_miniatura(&self, indice: usize) {
        if !self.vivo.get() || !self.miniaturas_pedidas.borrow_mut().insert(indice) {
            return;
        }
        let id = self.novo_id();
        self.tempos.borrow_mut().insert(id, Instant::now());
        self.miniatura_ids.borrow_mut().insert(id, indice);
        let mut guarda = self.doc.borrow_mut();
        let Some(doc) = guarda.as_mut() else {
            return;
        };
        // Miniatura em pixels físicos (o Picture lógico de 150 px a reduz 1:1 no monitor).
        let largura = ((f64::from(LARGURA_MINIATURA) * self.escala_tela()).ceil() as u32)
            .min(protocolo::MAX_MINIATURA_PX);
        let _ = doc.comandos.send(Comando::Miniatura {
            id,
            pagina: indice as u32,
            largura,
        });
    }

    fn atualizar_aviso(&self, javascript: bool, anexos: u32) {
        let mut avisos = Vec::new();
        if javascript {
            avisos.push("JavaScript do documento desativado".to_string());
        }
        if anexos > 0 {
            avisos.push(format!(
                "{anexos} anexo(s) — não serão abertos automaticamente"
            ));
        }
        if avisos.is_empty() {
            self.aviso.set_revealed(false);
        } else {
            self.aviso.set_title(&avisos.join("  ·  "));
            self.aviso.set_revealed(true);
        }
    }

    fn abrir(self: &Rc<Self>, caminho: PathBuf) {
        let comeco = Instant::now();
        let base = caminho
            .file_name()
            .map(|b| b.to_string_lossy().into_owned())
            .unwrap_or_default();
        match iniciar(&caminho, 1.0) {
            Ok((doc, respostas)) => {
                let (javascript, anexos, paginas, bytes) =
                    (doc.javascript, doc.anexos, doc.paginas, doc.bytes);
                self.vivo.set(true);
                self.geracao.set(self.geracao.get().wrapping_add(1));
                let geracao = self.geracao.get();
                *self.doc.borrow_mut() = Some(doc);
                self.cache.borrow_mut().limpar();
                self.texto_selecionado.borrow_mut().clear();
                self.termo_busca_ativo.borrow_mut().clear();
                self.id_selecao.set(0);
                self.busca_entrada.set_text("");
                self.busca_resumo.set_text("Digite e pressione Enter");
                self.pilha.set_visible_child_name("leitor");
                // Só o nome do arquivo: cabe na barra e identifica a janela no alternador.
                let titulo = if base.is_empty() {
                    "CountPDFSimple".to_string()
                } else {
                    base.clone()
                };
                self.janela.set_title(Some(&titulo));
                self.atualizar_aviso(javascript, anexos);
                self.preparar_painel(paginas);
                self.criar_slots(paginas);
                self.status.set_text("");
                escutar(self, geracao, respostas);
                self.rolagem.vadjustment().set_value(0.0);
                self.sombra.registrar(telemetria::Evento::DocumentoAberto {
                    base,
                    bytes,
                    paginas,
                    javascript,
                    anexos,
                    ms: comeco.elapsed().as_millis() as u64,
                });
                self.atualizar_visivel();
            }
            Err(e) => {
                *self.doc.borrow_mut() = None;
                self.vivo.set(false);
                self.pilha.set_visible_child_name("vazio");
                self.janela.set_title(Some("CountPDFSimple"));
                self.aviso.set_revealed(false);
                self.limpar_painel();
                self.limpar_slots();
                self.pagina_rotulo.set_text("");
                self.status
                    .set_text(&format!("Não foi possível abrir: {e}"));
                self.atualizar_controles();
            }
        }
    }

    fn ir_para(&self, indice: u32) {
        if self.paginas() == 0 {
            return;
        }
        let alvo = indice.min(self.paginas().saturating_sub(1)) as usize;
        {
            let mut guarda = self.doc.borrow_mut();
            if let Some(doc) = guarda.as_mut() {
                doc.pagina = alvo as u32;
            }
        }
        let y = self.offset_pagina(alvo);
        self.rolagem.vadjustment().set_value(y);
        self.atualizar_visivel();
    }

    fn navegar(&self, delta: i32) {
        let atual = self.doc.borrow().as_ref().map(|d| d.pagina).unwrap_or(0);
        let alvo = i64::from(atual) + i64::from(delta);
        if alvo >= 0 && alvo < i64::from(self.paginas()) {
            self.ir_para(alvo as u32);
        }
    }

    fn rolar(&self, delta: f64) {
        let v = self.rolagem.vadjustment();
        v.set_value(v.value() + delta);
        self.atualizar_visivel();
    }

    fn definir_escala(&self, nova: f64) {
        let escala = nova.clamp(0.25, 8.0);
        let de: Option<f64>;
        {
            let mut guarda = self.doc.borrow_mut();
            let Some(doc) = guarda.as_mut() else {
                return;
            };
            if (doc.escala - escala).abs() < f64::EPSILON {
                return;
            }
            de = Some(doc.escala);
            doc.escala = escala;
        }
        if let Some(de) = de {
            self.sombra
                .registrar(telemetria::Evento::Zoom { de, para: escala });
        }
        self.limpar_selecao();
        self.ids_tamanho.borrow_mut().clear();
        self.tile_ids.borrow_mut().clear();
        self.tiles_pendentes.set(0);
        {
            let slots = self.slots.borrow().clone();
            for slot in slots.iter() {
                slot.limpar();
                self.estimar(slot);
            }
        }
        self.zoom_rotulo
            .set_text(&format!("{:.0}%", escala * 100.0));
        self.atualizar_visivel();
    }

    fn ajustar_a_largura(&self) {
        let indice = self
            .doc
            .borrow()
            .as_ref()
            .map(|d| d.pagina as usize)
            .unwrap_or(0);
        let (largura_px, _) = self
            .slots
            .borrow()
            .get(indice)
            .map(|s| s.tamanho.get())
            .unwrap_or((0, 0));
        let disponivel = f64::from(self.rolagem.width()) - 48.0;
        if disponivel > 0.0 && largura_px > 0 {
            self.definir_escala(self.escala_atual() * disponivel / f64::from(largura_px));
        }
    }

    fn atualizar_spinner(&self) {
        let ocupado = self.vivo.get()
            && (self.tiles_pendentes.get() > 0 || !self.ids_tamanho.borrow().is_empty());
        self.spinner.set_spinning(ocupado);
    }

    fn atualizar_controles(&self) {
        let (tem_doc, pode_anterior, pode_proxima, pagina_atual) = {
            let guarda = self.doc.borrow();
            match guarda.as_ref() {
                Some(d) => (true, d.pagina > 0, d.pagina + 1 < d.paginas, Some(d.pagina)),
                None => (false, false, false, None),
            }
        };
        self.anterior.set_sensitive(tem_doc && pode_anterior);
        self.proxima.set_sensitive(tem_doc && pode_proxima);
        self.zoom_menos.set_sensitive(tem_doc);
        self.zoom_mais.set_sensitive(tem_doc);
        self.ajustar.set_sensitive(tem_doc);
        self.atualizar_spinner();

        if let Some(pagina) = pagina_atual {
            let mut filho = self.lista.first_child();
            let mut indice = 0i32;
            while let Some(widget) = filho {
                if let Ok(linha) = widget.clone().downcast::<gtk::ListBoxRow>() {
                    if indice == pagina as i32 {
                        linha.add_css_class("pagina-atual");
                    } else {
                        linha.remove_css_class("pagina-atual");
                    }
                }
                filho = widget.next_sibling();
                indice += 1;
            }
            self.bloqueio_selecao.set(true);
            self.lista
                .select_row(self.lista.row_at_index(pagina as i32).as_ref());
            self.bloqueio_selecao.set(false);
        }
    }
}

fn montar(app: &adw::Application, sombra: telemetria::Telemetria) -> Rc<Tela> {
    let abrir = gtk::Button::with_label("Abrir");

    let anterior = gtk::Button::from_icon_name("go-previous-symbolic");
    let proxima = gtk::Button::from_icon_name("go-next-symbolic");

    let modo_arrastar = gtk::ToggleButton::new();
    modo_arrastar.set_icon_name("input-mouse-symbolic");

    let copiar_botao = gtk::Button::from_icon_name("edit-copy-symbolic");

    let pagina_rotulo = gtk::Label::new(None);

    let pagina_entrada = gtk::Entry::new();
    let foco_entrada = gtk::EventControllerFocus::new();
    let entrada_foco = pagina_entrada.clone();
    foco_entrada.connect_enter(move |_| {
        let entrada = entrada_foco.clone();
        gtk::glib::idle_add_local_once(move || entrada.select_region(0, -1));
    });
    pagina_entrada.add_controller(foco_entrada);
    let clique_entrada = gtk::GestureClick::new();
    let entrada_clique = pagina_entrada.clone();
    clique_entrada.connect_pressed(move |_, _, _, _| {
        let entrada = entrada_clique.clone();
        gtk::glib::idle_add_local_once(move || entrada.select_region(0, -1));
    });
    pagina_entrada.add_controller(clique_entrada);
    pagina_entrada.set_width_chars(4);
    pagina_entrada.set_max_width_chars(6);
    pagina_entrada.set_placeholder_text(Some("pág."));
    pagina_entrada.set_input_purpose(gtk::InputPurpose::Digits);
    pagina_entrada.update_property(&[gtk::accessible::Property::Label("Página")]);

    let zoom_menos = gtk::Button::from_icon_name("zoom-out-symbolic");
    let zoom_mais = gtk::Button::from_icon_name("zoom-in-symbolic");
    let zoom_rotulo = gtk::Label::new(Some("100%"));
    let ajustar = gtk::Button::from_icon_name("zoom-fit-best-symbolic");

    let painel_botao = gtk::Button::from_icon_name("sidebar-show-symbolic");

    let menu = gtk::gio::Menu::new();
    menu.append(Some("Copiar seleção (Ctrl+C)"), Some("app.copiar"));
    menu.append(Some("Atalhos"), Some("app.atalhos"));
    menu.append(Some("Sobre"), Some("app.sobre"));
    menu.append(Some("Dicas ao passar o mouse"), Some("app.dicas"));
    let menu_botao = gtk::MenuButton::new();
    menu_botao.set_icon_name("open-menu-symbolic");
    menu_botao.set_menu_model(Some(&menu));

    let cabecalho = adw::HeaderBar::new();
    cabecalho.pack_start(&painel_botao);
    cabecalho.pack_start(&abrir);
    cabecalho.pack_start(&copiar_botao);
    cabecalho.pack_start(&modo_arrastar);
    cabecalho.pack_end(&proxima);
    cabecalho.pack_end(&anterior);
    cabecalho.pack_end(&zoom_mais);
    cabecalho.pack_end(&zoom_rotulo);
    cabecalho.pack_end(&zoom_menos);
    cabecalho.pack_end(&ajustar);
    cabecalho.pack_end(&menu_botao);
    cabecalho.pack_end(&pagina_entrada);

    let paginas_box = gtk::Box::new(gtk::Orientation::Vertical, ESPACO_ENTRE_PAGINAS);
    paginas_box.set_halign(gtk::Align::Center);
    paginas_box.set_margin_top(24);
    paginas_box.set_margin_bottom(24);
    paginas_box.set_margin_start(24);
    paginas_box.set_margin_end(24);

    let rolagem = gtk::ScrolledWindow::new();
    rolagem.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
    rolagem.set_child(Some(&paginas_box));
    rolagem.set_vexpand(true);
    rolagem.set_hexpand(true);
    // O arrasto é nosso (seleção ou mão); rolagem cinética disputaria o mesmo gesto.
    rolagem.set_kinetic_scrolling(false);

    // Topo do menu lateral: busca textual + resumo de páginas encontradas.
    let busca_entrada = gtk::Entry::new();
    busca_entrada.set_placeholder_text(Some("Buscar no PDF…"));
    busca_entrada.set_primary_icon_name(Some("system-search-symbolic"));
    busca_entrada.set_secondary_icon_name(Some("edit-clear-symbolic"));
    busca_entrada.update_property(&[gtk::accessible::Property::Label("Buscar no documento")]);

    let busca_resumo = gtk::Label::new(Some("Digite para buscar"));
    busca_resumo.set_xalign(0.0);
    busca_resumo.add_css_class("caption");
    busca_resumo.add_css_class("dim-label");

    let caixa_busca = gtk::Box::new(gtk::Orientation::Vertical, 4);
    caixa_busca.set_margin_top(8);
    caixa_busca.set_margin_bottom(8);
    caixa_busca.set_margin_start(8);
    caixa_busca.set_margin_end(8);
    caixa_busca.append(&busca_entrada);
    caixa_busca.append(&busca_resumo);

    let lista = gtk::ListBox::new();
    lista.set_selection_mode(gtk::SelectionMode::Single);
    lista.add_css_class("navigation-sidebar");
    let painel_rolagem = gtk::ScrolledWindow::new();
    painel_rolagem.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    painel_rolagem.set_child(Some(&lista));
    painel_rolagem.set_vexpand(true);
    painel_rolagem.set_size_request(210, -1);

    // Dicas de uso ao passar o mouse (rótulo rápido + cartão com o mouse parado). Ligadas por
    // padrão no Windows, onde o público espera esse tipo de ajuda; no Linux, pelo menu ou
    // `CPS_DICAS=1`.
    let dicas =
        dicas::Dicas::new(cfg!(windows) || std::env::var_os("CPS_DICAS").is_some_and(|v| v == "1"));
    for (widget, dica) in [
        (abrir.upcast_ref::<gtk::Widget>(), &dicas::ABRIR),
        (anterior.upcast_ref(), &dicas::ANTERIOR),
        (proxima.upcast_ref(), &dicas::PROXIMA),
        (modo_arrastar.upcast_ref(), &dicas::MODO_MAO),
        (copiar_botao.upcast_ref(), &dicas::COPIAR),
        (pagina_entrada.upcast_ref(), &dicas::PAGINA),
        (zoom_menos.upcast_ref(), &dicas::ZOOM_MENOS),
        (zoom_mais.upcast_ref(), &dicas::ZOOM_MAIS),
        (ajustar.upcast_ref(), &dicas::AJUSTAR),
        (painel_botao.upcast_ref(), &dicas::PAINEL),
        (menu_botao.upcast_ref(), &dicas::MENU),
        (busca_entrada.upcast_ref(), &dicas::BUSCA),
        (rolagem.upcast_ref(), &dicas::AREA_PAGINA),
        // Na rolagem, não na ListBox: o app percorre e remove os filhos da lista, e o cartão
        // (um filho a mais) travaria a limpeza num laço infinito.
        (painel_rolagem.upcast_ref(), &dicas::MINIATURAS),
    ] {
        dicas::anexar(widget, dica, &dicas);
    }

    let painel_caixa = gtk::Box::new(gtk::Orientation::Vertical, 0);
    painel_caixa.append(&caixa_busca);
    painel_caixa.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    painel_caixa.append(&painel_rolagem);

    let painel = gtk::Revealer::new();
    painel.set_child(Some(&painel_caixa));
    painel.set_transition_type(gtk::RevealerTransitionType::SlideRight);
    painel.set_reveal_child(false);

    // Menu de contexto flutuante do botão direito (renderizado dentro da janela, sem depender de
    // alocação de GtkPopover em GtkScrolledWindow).
    let botao_ctx_copiar = gtk::Button::with_label("Copiar (Ctrl+C)");
    botao_ctx_copiar.add_css_class("flat");
    let botao_ctx_limpar = gtk::Button::with_label("Limpar seleção (Esc)");
    botao_ctx_limpar.add_css_class("flat");
    let menu_contexto = gtk::Box::new(gtk::Orientation::Vertical, 2);
    menu_contexto.add_css_class("osd");
    menu_contexto.add_css_class("menu-contexto");
    menu_contexto.set_halign(gtk::Align::Start);
    menu_contexto.set_valign(gtk::Align::Start);
    menu_contexto.set_visible(false);
    menu_contexto.append(&botao_ctx_copiar);
    menu_contexto.append(&botao_ctx_limpar);

    let sobreposicao_leitura = gtk::Overlay::new();
    sobreposicao_leitura.set_hexpand(true);
    sobreposicao_leitura.set_vexpand(true);
    sobreposicao_leitura.set_child(Some(&rolagem));
    sobreposicao_leitura.add_overlay(&menu_contexto);

    let conteudo = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    conteudo.append(&painel);
    conteudo.append(&sobreposicao_leitura);

    let status = gtk::Label::new(None);
    status.set_hexpand(true);
    status.set_xalign(0.0);
    status.set_margin_top(6);
    status.set_margin_bottom(6);
    status.set_margin_start(12);
    status.set_margin_end(12);
    status.add_css_class("dim-label");

    let aviso = adw::Banner::new("");
    aviso.set_revealed(false);

    let spinner = gtk::Spinner::new();
    spinner.set_spinning(false);
    spinner.set_visible(true);

    let barra = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    barra.set_margin_top(4);
    barra.set_margin_bottom(4);
    barra.set_margin_start(12);
    barra.set_margin_end(12);
    pagina_rotulo.add_css_class("dim-label");
    barra.append(&pagina_rotulo);
    barra.append(&spinner);
    barra.append(&status);

    let abrir_vazio = gtk::Button::with_label("Abrir PDF");
    abrir_vazio.add_css_class("pill");
    abrir_vazio.set_halign(gtk::Align::Center);
    abrir_vazio.add_css_class("suggested-action");
    let vazio = adw::StatusPage::builder()
        .icon_name("x-office-document-symbolic")
        .title("Nenhum documento aberto")
        .description("Abra um PDF para começar. O renderizador roda isolado e recebe apenas o descritor do arquivo.")
        .child(&abrir_vazio)
        .build();

    let pilha = gtk::Stack::new();
    pilha.set_transition_type(gtk::StackTransitionType::Crossfade);
    pilha.add_named(&vazio, Some("vazio"));
    pilha.add_named(&conteudo, Some("leitor"));
    pilha.set_visible_child_name("vazio");

    let corpo = adw::ToolbarView::new();
    corpo.add_top_bar(&cabecalho);
    corpo.add_top_bar(&aviso);
    corpo.set_content(Some(&pilha));
    corpo.add_bottom_bar(&barra);

    // Destaques visuais distintos no menu lateral:
    // - `pagina-atual` (azul à esquerda): página atualmente aberta na visualização.
    // - `pagina-achado` (âmbar/dourado com fundo e borda): página que contém o termo buscado.
    let css = gtk::CssProvider::new();
    css.load_from_string(
        "row.pagina-atual { box-shadow: inset 4px 0 0 #3584e4; }\n\
         row.pagina-achado { background: rgba(245, 194, 17, 0.22); box-shadow: inset 0 0 0 2px #f5c211; border-radius: 6px; }\n\
         row.pagina-atual.pagina-achado { background: rgba(245, 194, 17, 0.26); box-shadow: inset 5px 0 0 #3584e4, inset 0 0 0 2px #f5c211; border-radius: 6px; }\n\
         box.menu-contexto { padding: 6px; border-radius: 8px; border: 1px solid rgba(255,255,255,0.18); }\n\
         box.selecao-texto { background: rgba(54,132,228,0.26); border: 1px solid rgba(54,132,228,0.90); border-radius: 1px; }\n\
         popover.dica > contents { padding: 10px 12px; }\n\
         .dica-titulo { font-weight: bold; }\n\
         .dica-como { opacity: 0.75; font-size: smaller; }\n\
         .dica-atalho { font-size: smaller; padding: 0 6px; border-radius: 4px; border: 1px solid alpha(currentColor, 0.3); }",
    );
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        tema::aplicar(&display);
    }

    let janela = adw::ApplicationWindow::builder()
        .application(app)
        .title("CountPDFSimple")
        .default_width(1000)
        .default_height(800)
        .content(&corpo)
        .build();

    let tela = Rc::new(Tela {
        janela,
        sombra: sombra.clone(),
        paginas_box,
        pagina_rotulo,
        status,
        anterior,
        proxima,
        modo_arrastar: modo_arrastar.clone(),
        aviso,
        zoom_rotulo,
        pagina_entrada,
        busca_entrada: busca_entrada.clone(),
        busca_resumo,
        rolagem: rolagem.clone(),
        painel,
        lista,
        miniaturas: RefCell::new(Vec::new()),
        rotulos_painel: RefCell::new(Vec::new()),
        miniaturas_pedidas: RefCell::new(HashSet::new()),
        miniatura_ids: RefCell::new(HashMap::new()),
        bloqueio_selecao: Cell::new(false),
        doc: RefCell::new(None),
        cache: RefCell::new(Cache::default()),
        slots: RefCell::new(Vec::new()),
        ids_tamanho: RefCell::new(HashMap::new()),
        tile_ids: RefCell::new(HashMap::new()),
        tiles_pendentes: Cell::new(0),
        vivo: Cell::new(false),
        pilha,
        spinner,
        zoom_menos: zoom_menos.clone(),
        zoom_mais: zoom_mais.clone(),
        ajustar: ajustar.clone(),
        id_selecao: Cell::new(0),
        texto_selecionado: RefCell::new(String::new()),
        copiar_ao_chegar: Cell::new(false),
        origem_copia: Cell::new(""),
        tempos: RefCell::new(HashMap::new()),
        busca_inicio: RefCell::new(None),
        termo_busca_ativo: RefCell::new(String::new()),
        sequencia_debounce_busca: Cell::new(0),
        geracao_busca_ui: Cell::new(0),
        paginas_com_achados: Cell::new(0),
        ocorrencias_totais: Cell::new(0),
        paginas_buscadas: Cell::new(0),
        geracao: Cell::new(0),
        proximo_id: Cell::new(0),
    });

    let t = tela.clone();
    abrir.connect_clicked(move |_| escolher_arquivo(&t));
    let t = tela.clone();
    abrir_vazio.connect_clicked(move |_| escolher_arquivo(&t));
    let t = tela.clone();
    copiar_botao.connect_clicked(move |_| t.copiar_selecao("botao"));
    let t = tela.clone();
    modo_arrastar.connect_toggled(move |botao| {
        let cursor = if botao.is_active() { "grab" } else { "text" };
        for slot in t.slots.borrow().iter() {
            slot.sobreposicao.set_cursor_from_name(Some(cursor));
        }
    });
    let t = tela.clone();
    tela.anterior.connect_clicked(move |_| t.navegar(-1));
    let t = tela.clone();
    tela.proxima.connect_clicked(move |_| t.navegar(1));
    let t = tela.clone();
    zoom_menos.connect_clicked(move |_| t.definir_escala(t.escala_atual() / 1.25));
    let t = tela.clone();
    zoom_mais.connect_clicked(move |_| t.definir_escala(t.escala_atual() * 1.25));
    let t = tela.clone();
    ajustar.connect_clicked(move |_| t.ajustar_a_largura());
    let t = tela.clone();
    painel_botao.connect_clicked(move |_| alternar_painel(&t));
    let t = tela.clone();
    tela.pagina_entrada.connect_activate(move |entrada| {
        if let Ok(numero) = entrada.text().trim().parse::<u32>() {
            t.ir_para(numero.saturating_sub(1));
        }
        let atual = t.doc.borrow().as_ref().map(|d| d.pagina + 1).unwrap_or(1);
        entrada.set_text(&atual.to_string());
    });

    // Busca textual no painel lateral: dispara ao digitar (debounce 250 ms), no Enter ou ao limpar.
    let t = tela.clone();
    busca_entrada.connect_activate(move |entrada| {
        t.iniciar_busca(&entrada.text());
    });
    let t = tela.clone();
    busca_entrada.connect_changed(move |entrada| {
        let seq = t.sequencia_debounce_busca.get().wrapping_add(1);
        t.sequencia_debounce_busca.set(seq);
        let texto = entrada.text().to_string();
        if texto.trim().is_empty() {
            t.iniciar_busca("");
            return;
        }
        let t_timer = t.clone();
        gtk::glib::timeout_add_local_once(Duration::from_millis(250), move || {
            if t_timer.sequencia_debounce_busca.get() == seq {
                t_timer.iniciar_busca(&texto);
            }
        });
    });
    let t = tela.clone();
    busca_entrada.connect_icon_release(move |entrada, pos| {
        if pos == gtk::EntryIconPosition::Secondary {
            entrada.set_text("");
            t.iniciar_busca("");
        } else {
            t.iniciar_busca(&entrada.text());
        }
    });

    // Arrastar com o botão do meio (button 2) sempre move o documento.
    let inicio_pan = Rc::new(Cell::new((0.0f64, 0.0f64)));
    let arrasto_meio = gtk::GestureDrag::new();
    arrasto_meio.set_button(2);
    let t = tela.clone();
    let inicio = inicio_pan.clone();
    arrasto_meio.connect_drag_begin(move |_, _, _| {
        inicio.set((
            t.rolagem.hadjustment().value(),
            t.rolagem.vadjustment().value(),
        ));
    });
    let t = tela.clone();
    let inicio = inicio_pan.clone();
    arrasto_meio.connect_drag_update(move |_, dx, dy| {
        let (h0, v0) = inicio.get();
        t.rolagem.hadjustment().set_value(h0 - dx);
        t.rolagem.vadjustment().set_value(v0 - dy);
    });
    let t = tela.clone();
    arrasto_meio.connect_drag_end(move |_, _, _| {
        t.atualizar_visivel();
    });
    tela.rolagem.add_controller(arrasto_meio);

    // Menu de contexto no botão direito do mouse ("Copiar" e "Limpar seleção").
    {
        let t = tela.clone();
        let menu = menu_contexto.clone();
        botao_ctx_copiar.connect_clicked(move |_| {
            menu.set_visible(false);
            t.copiar_selecao("menu");
        });
    }
    {
        let t = tela.clone();
        let menu = menu_contexto.clone();
        botao_ctx_limpar.connect_clicked(move |_| {
            menu.set_visible(false);
            t.limpar_selecao();
        });
    }
    let clique_direito = gtk::GestureClick::new();
    clique_direito.set_button(3);
    let menu_dir = menu_contexto.clone();
    clique_direito.connect_pressed(move |_, _, x, y| {
        menu_dir.set_margin_start((x as i32).max(8));
        menu_dir.set_margin_top((y as i32).max(8));
        menu_dir.set_visible(true);
    });
    sobreposicao_leitura.add_controller(clique_direito);

    let fechar_ctx = gtk::GestureClick::new();
    fechar_ctx.set_button(1);
    let menu_esq = menu_contexto.clone();
    fechar_ctx.connect_pressed(move |_, _, _, _| {
        if menu_esq.is_visible() {
            menu_esq.set_visible(false);
        }
    });
    tela.rolagem.add_controller(fechar_ctx);

    let t = tela.clone();
    tela.lista.connect_row_selected(move |_, linha| {
        if t.bloqueio_selecao.get() {
            return;
        }
        if let Some(linha) = linha {
            t.ir_para(linha.index().max(0) as u32);
        }
    });

    // Ctrl+roda dá zoom; roda normal rola.
    let roda = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
    let t = tela.clone();
    roda.connect_scroll(move |controlador, _dx, dy| {
        if !controlador
            .current_event_state()
            .contains(gtk::gdk::ModifierType::CONTROL_MASK)
        {
            return gtk::glib::Propagation::Proceed;
        }
        let fator = if dy < 0.0 { 1.15 } else { 1.0 / 1.15 };
        t.definir_escala(t.escala_atual() * fator);
        gtk::glib::Propagation::Stop
    });
    rolagem.add_controller(roda);

    // Pinça no touchpad/tela de toque. No Linux o GTK 4 só recebe a pinça do touchpad pelo
    // Wayland (zwp_pointer_gestures_v1); no X11 resta Ctrl+roda. Re-renderizar a cada quadro do
    // gesto seria caro: o zoom anda em degraus de ~8% e o valor final é aplicado ao soltar.
    let pinca = gtk::GestureZoom::new();
    let base = Rc::new(Cell::new(1.0f64));
    let t = tela.clone();
    let b = base.clone();
    pinca.connect_begin(move |_, _| b.set(t.escala_atual()));
    let t = tela.clone();
    let b = base.clone();
    pinca.connect_scale_changed(move |_, fator| {
        if let Some(nova) = passo_pinca(b.get(), fator, t.escala_atual(), false) {
            t.definir_escala(nova);
        }
    });
    let t = tela.clone();
    pinca.connect_end(move |gesto, _| {
        if let Some(nova) = passo_pinca(base.get(), gesto.scale_delta(), t.escala_atual(), true) {
            t.definir_escala(nova);
        }
    });
    rolagem.add_controller(pinca);

    let t = tela.clone();
    tela.rolagem
        .vadjustment()
        .connect_value_changed(move |_| t.atualizar_visivel());
    let t = tela.clone();
    tela.rolagem
        .hadjustment()
        .connect_value_changed(move |_| t.atualizar_visivel());
    // `changed` = tamanho da vista mudou (janela redimensionada, painel ou busca abertos): a
    // página centralizada muda de posição e precisa ser realinhada e completada.
    for ajuste in [tela.rolagem.vadjustment(), tela.rolagem.hadjustment()] {
        let t = tela.clone();
        ajuste.connect_changed(move |_| t.atualizar_visivel());
    }

    // Atalhos (fase de captura; campos de texto protegidos).
    let teclas = gtk::EventControllerKey::new();
    teclas.set_propagation_phase(gtk::PropagationPhase::Capture);
    let t = tela.clone();
    teclas.connect_key_pressed(move |_, tecla, _, estado| {
        let ctrl = estado.contains(gtk::gdk::ModifierType::CONTROL_MASK);
        let foco_no_campo = gtk::prelude::GtkWindowExt::focus(&t.janela)
            .map(|w| w.is::<gtk::Entry>())
            .unwrap_or(false);
        match tecla {
            gtk::gdk::Key::c | gtk::gdk::Key::C
                if ctrl
                    && (!foco_no_campo
                        || !t.texto_selecionado.borrow().is_empty()
                        || t.id_selecao.get() != 0) =>
            {
                t.copiar_selecao("atalho");
                gtk::glib::Propagation::Stop
            }
            gtk::gdk::Key::f | gtk::gdk::Key::F if ctrl => {
                t.painel.set_reveal_child(true);
                // O campo só é focável depois de mapeado; focar no mesmo evento falha.
                let entrada = t.busca_entrada.clone();
                gtk::glib::timeout_add_local_once(Duration::from_millis(60), move || {
                    let _ = entrada.grab_focus();
                });
                gtk::glib::Propagation::Stop
            }
            gtk::gdk::Key::Escape if !foco_no_campo => {
                t.limpar_selecao();
                gtk::glib::Propagation::Stop
            }
            gtk::gdk::Key::_0 if ctrl => {
                t.definir_escala(1.0);
                gtk::glib::Propagation::Stop
            }
            gtk::gdk::Key::plus | gtk::gdk::Key::equal if ctrl => {
                t.definir_escala(t.escala_atual() * 1.25);
                gtk::glib::Propagation::Stop
            }
            gtk::gdk::Key::minus if ctrl => {
                t.definir_escala(t.escala_atual() / 1.25);
                gtk::glib::Propagation::Stop
            }
            gtk::gdk::Key::Up if !foco_no_campo => {
                t.rolar(-PASSO_SETA);
                gtk::glib::Propagation::Stop
            }
            gtk::gdk::Key::Down if !foco_no_campo => {
                t.rolar(PASSO_SETA);
                gtk::glib::Propagation::Stop
            }
            gtk::gdk::Key::Left if !foco_no_campo => {
                t.navegar(-1);
                gtk::glib::Propagation::Stop
            }
            gtk::gdk::Key::Right if !foco_no_campo => {
                t.navegar(1);
                gtk::glib::Propagation::Stop
            }
            gtk::gdk::Key::Page_Up if !foco_no_campo => {
                t.rolar(-t.rolagem.height().max(200) as f64 * 0.9);
                gtk::glib::Propagation::Stop
            }
            gtk::gdk::Key::Page_Down if !foco_no_campo => {
                t.rolar(t.rolagem.height().max(200) as f64 * 0.9);
                gtk::glib::Propagation::Stop
            }
            gtk::gdk::Key::Home if !foco_no_campo => {
                t.ir_para(0);
                gtk::glib::Propagation::Stop
            }
            gtk::gdk::Key::End if !foco_no_campo => {
                t.ir_para(t.paginas().saturating_sub(1));
                gtk::glib::Propagation::Stop
            }
            gtk::gdk::Key::b | gtk::gdk::Key::B if ctrl => {
                alternar_painel(&t);
                gtk::glib::Propagation::Stop
            }
            gtk::gdk::Key::F9 => {
                alternar_painel(&t);
                gtk::glib::Propagation::Stop
            }
            gtk::gdk::Key::o | gtk::gdk::Key::O if ctrl => {
                escolher_arquivo(&t);
                gtk::glib::Propagation::Stop
            }
            _ => gtk::glib::Propagation::Proceed,
        }
    });
    tela.janela.add_controller(teclas);

    let acao_copiar = gtk::gio::SimpleAction::new("copiar", None);
    let t = tela.clone();
    acao_copiar.connect_activate(move |_, _| t.copiar_selecao("menu"));
    app.add_action(&acao_copiar);

    let acao_dicas =
        gtk::gio::SimpleAction::new_stateful("dicas", None, &dicas.ativas().to_variant());
    let d = dicas.clone();
    acao_dicas.connect_change_state(move |acao, estado| {
        if let Some(ativas) = estado.and_then(|v| v.get::<bool>()) {
            d.definir_ativas(ativas);
            acao.set_state(&ativas.to_variant());
        }
    });
    app.add_action(&acao_dicas);

    let acao_limpar = gtk::gio::SimpleAction::new("limpar_selecao", None);
    let t = tela.clone();
    acao_limpar.connect_activate(move |_, _| t.limpar_selecao());
    app.add_action(&acao_limpar);

    let atalhos = gtk::gio::SimpleAction::new("atalhos", None);
    let janela_atalhos = tela.janela.clone();
    atalhos.connect_activate(move |_, _| {
        let dialogo = adw::AlertDialog::new(
            Some("Atalhos"),
            Some(
                "Ctrl+O  abrir PDF\n\
                 Ctrl+B / F9  painel lateral\n\
                 Ctrl+F  buscar texto no painel lateral\n\
                 Ctrl+C / botão direito → Copiar  copiar texto selecionado\n\
                 arrastar com botão esquerdo  selecionar texto na página\n\
                 Shift+arrastar (ou modo mão / botão do meio)  mover documento\n\
                 Ctrl++ / Ctrl+- / Ctrl+0 / Ctrl+roda  zoom\n\
                 ↑ / ↓ / roda  rolar\n\
                 ← / →  página anterior/próxima\n\
                 PgUp / PgDn  rolar uma tela\n\
                 Home / End  primeira/última página",
            ),
        );
        dialogo.add_response("fechar", "Fechar");
        dialogo.set_default_response(Some("fechar"));
        dialogo.present(Some(&janela_atalhos));
    });
    app.add_action(&atalhos);

    let sobre = gtk::gio::SimpleAction::new("sobre", None);
    let janela_sobre = tela.janela.clone();
    sobre.connect_activate(move |_, _| {
        let janela = adw::AboutDialog::builder()
            .application_name("CountPDFSimple")
            .application_icon(ID_APP)
            .developer_name("error")
            .version(env!("CARGO_PKG_VERSION"))
            .comments("Leitor de PDF com renderizador isolado (poppler + Landlock + seccomp).")
            .build();
        janela.present(Some(&janela_sobre));
    });
    app.add_action(&sobre);

    sombra.registrar(telemetria::Evento::SessaoIniciada {
        versao: env!("CARGO_PKG_VERSION"),
    });
    {
        // Escala do monitor: a superfície só existe após realizar a janela. No Wayland a
        // escala fracionária chega depois (evento `preferred_scale` do compositor) e muda
        // quando a janela passa para outro monitor; em ambos os casos os tiles são refeitos
        // na nova densidade em vez de esticados.
        let fraca = Rc::downgrade(&tela);
        tela.janela.connect_realize(move |janela| {
            let Some(superficie) = janela.surface() else {
                return;
            };
            let fraca = fraca.clone();
            superficie.connect_scale_notify(move |_| {
                if let Some(tela) = fraca.upgrade() {
                    tela.escala_tela_mudou();
                }
            });
        });
    }
    tela.janela.present();
    tela.atualizar_controles();
    tela
}

fn escolher_arquivo(tela: &Rc<Tela>) {
    let dialogo = gtk::FileDialog::new();
    dialogo.set_title("Abrir PDF");
    let janela = tela.janela.clone();
    let tela = tela.clone();
    dialogo.open(
        Some(&janela),
        gtk::gio::Cancellable::NONE,
        move |resultado| {
            if let Ok(arquivo) = resultado
                && let Some(caminho) = arquivo.path()
            {
                tela.abrir(caminho);
            }
        },
    );
}

thread_local! {
    /// Uma única janela por processo; `HANDLES_OPEN` reaproveita esta instância.
    static TELA: RefCell<Option<Rc<Tela>>> = const { RefCell::new(None) };
}

fn garantir_tela(app: &adw::Application, sombra: &telemetria::Telemetria) -> Rc<Tela> {
    TELA.with(|slot| {
        if let Some(tela) = slot.borrow().as_ref() {
            return tela.clone();
        }
        let tela = montar(app, sombra.clone());
        *slot.borrow_mut() = Some(tela.clone());
        tela
    })
}

fn main() {
    // Telemetria sombra local: eventos e latências, nunca conteúdo. `CPS_TELEMETRIA=0` desliga.
    let sombra = telemetria::Telemetria::nova();
    let sombra_fim = sombra.clone();

    // No Wayland o `app_id` do xdg_toplevel vem do id da aplicação só se ela se registrar no
    // D-Bus de sessão; sem barramento (sessões mínimas, sandboxes, CI) o GTK usa o prgname, e a
    // janela deixaria de casar com `org.countpdfsimple.CPS.desktop` (ícone e agrupamento
    // errados na dock). Fixar o prgname mantém o mesmo app_id nos dois casos.
    gtk::glib::set_prgname(Some(ID_APP));

    let app = adw::Application::builder()
        .application_id(ID_APP)
        .flags(gtk::gio::ApplicationFlags::HANDLES_OPEN)
        .build();

    // Ícone das janelas (barra de tarefas no X11); no Wayland o compositor usa o app id.
    app.connect_startup(|_| gtk::Window::set_default_icon_name(ID_APP));

    let sombra_ativar = sombra.clone();
    app.connect_activate(move |app| {
        let tela = garantir_tela(app, &sombra_ativar);
        tela.janela.present();
    });

    let sombra_abrir = sombra.clone();
    app.connect_open(move |app, arquivos, _| {
        let tela = garantir_tela(app, &sombra_abrir);
        if let Some(caminho) = arquivos.iter().find_map(|arquivo| arquivo.path()) {
            tela.abrir(caminho);
        }
        tela.janela.present();
    });

    // Com HANDLES_OPEN o GApplication entrega o argumento em `open`; a GUI segue abrindo só
    // o descritor e nunca passa o caminho ao renderizador.
    app.run();

    sombra_fim.encerrar(telemetria::Evento::SessaoEncerrada);
}

#[cfg(test)]
mod tests {
    #[test]
    fn pinca_anda_em_degraus_e_fecha_no_valor_final() {
        use super::passo_pinca;
        // Movimento pequeno durante o gesto: não re-renderiza.
        assert_eq!(passo_pinca(1.0, 1.05, 1.0, false), None);
        // Passou de 8%: aplica.
        assert_eq!(passo_pinca(1.0, 1.10, 1.0, false), Some(1.10));
        // Ao soltar, aplica o valor exato mesmo se a diferença for pequena.
        assert_eq!(passo_pinca(1.0, 1.13, 1.10, true), Some(1.13));
        // Limites do zoom e valores inválidos vindos do evento.
        assert_eq!(passo_pinca(4.0, 10.0, 4.0, false), Some(8.0));
        assert_eq!(passo_pinca(1.0, 0.0, 1.0, true), None);
        assert_eq!(passo_pinca(1.0, f64::NAN, 1.0, true), None);
        assert_eq!(passo_pinca(1.0, 1.0, 1.0, true), None);
    }

    use super::*;

    #[test]
    fn ambiente_do_renderizador_so_tem_a_allowlist() {
        let origem = [
            ("HOME", "/home/x"),
            ("LANG", "pt_BR.UTF-8"),
            ("SSH_AUTH_SOCK", "/run/user/1000/ssh"),
            ("DBUS_SESSION_BUS_ADDRESS", "unix:path=/run/user/1000/bus"),
            ("XDG_RUNTIME_DIR", "/run/user/1000"),
            ("WAYLAND_DISPLAY", "wayland-0"),
            ("GITHUB_TOKEN", "segredo"),
            ("PATH", "/usr/bin"),
        ]
        .map(|(k, v)| (k.into(), v.into()));
        let mut nomes: Vec<String> = ambiente_renderizador(origem)
            .into_iter()
            .map(|(k, _)| k.into_string().unwrap())
            .collect();
        nomes.sort();
        assert_eq!(nomes, ["HOME", "LANG"]);
    }

    #[test]
    fn processo_do_renderizador_nasce_com_ambiente_limpo() {
        // Prova no processo real (não só na lista): o mesmo comando, executando `env`.
        let origem = [
            ("HOME", "/home/x"),
            ("SSH_AUTH_SOCK", "/run/user/1000/ssh"),
            ("GITHUB_TOKEN", "segredo"),
        ]
        .map(|(k, v)| (k.into(), v.into()));
        let mut cmd = comando_renderizador(Path::new("/usr/bin/env"), origem);
        cmd.stdout(Stdio::piped());
        let saida = cmd.output().expect("executar env");
        let mut linhas: Vec<String> = String::from_utf8(saida.stdout)
            .unwrap()
            .lines()
            .map(str::to_string)
            .collect();
        linhas.sort();
        assert_eq!(linhas, ["HOME=/home/x", "PWD=/"]);
    }

    #[test]
    fn candidatos_do_renderizador_em_ordem() {
        let exe = Path::new("/usr/bin/cps");
        let home = Path::new("/home/err");
        let lista = candidatos_renderizador(exe, None, Some(home));
        assert_eq!(
            lista,
            [
                PathBuf::from("/usr/bin/cps-render"),
                PathBuf::from("/usr/libexec/countpdfsimple/cps-render"),
                PathBuf::from("/home/err/.local/libexec/countpdfsimple/cps-render"),
                PathBuf::from("/usr/local/libexec/countpdfsimple/cps-render"),
            ]
        );

        // Pacote binário extraído numa pasta qualquer: acha o renderizador no prefixo relativo.
        let extraido = candidatos_renderizador(
            Path::new("/home/err/Downloads/countpdfsimple-0.2.0/bin/cps"),
            Some(Path::new("/usr/local/libexec/countpdfsimple")),
            None,
        );
        assert_eq!(
            extraido[1],
            PathBuf::from(
                "/home/err/Downloads/countpdfsimple-0.2.0/libexec/countpdfsimple/cps-render"
            )
        );

        // Sem HOME, o candidato de usuário desaparece, mas o do sistema fica.
        let sem_home = candidatos_renderizador(exe, None, None);
        assert_eq!(
            sem_home,
            [
                PathBuf::from("/usr/bin/cps-render"),
                PathBuf::from("/usr/libexec/countpdfsimple/cps-render"),
                PathBuf::from("/usr/local/libexec/countpdfsimple/cps-render"),
            ]
        );
    }

    #[test]
    fn libexec_de_pacote_vem_antes_do_usuario() {
        let home = Path::new("/home/err");
        let lista = candidatos_renderizador(
            Path::new("/usr/bin/cps"),
            Some(Path::new("/usr/libexec/countpdfsimple")),
            Some(home),
        );
        assert_eq!(
            lista,
            [
                PathBuf::from("/usr/bin/cps-render"),
                PathBuf::from("/usr/libexec/countpdfsimple/cps-render"),
                PathBuf::from("/home/err/.local/libexec/countpdfsimple/cps-render"),
                PathBuf::from("/usr/local/libexec/countpdfsimple/cps-render"),
            ]
        );

        // Flatpak: prefixo /app.
        let flatpak = candidatos_renderizador(
            Path::new("/app/bin/cps"),
            Some(Path::new("/app/libexec/countpdfsimple")),
            None,
        );
        assert_eq!(
            flatpak[1],
            PathBuf::from("/app/libexec/countpdfsimple/cps-render")
        );
    }

    #[test]
    fn libexec_relativo_ou_repetido_e_ignorado() {
        let exe = Path::new("/usr/bin/cps");
        // Relativo dependeria do diretório corrente: descartado.
        let relativo = candidatos_renderizador(exe, Some(Path::new("libexec")), None);
        assert_eq!(relativo.len(), 3);
        // Igual a um candidato fixo: não aparece duas vezes.
        let repetido = candidatos_renderizador(
            exe,
            Some(Path::new("/usr/local/libexec/countpdfsimple")),
            None,
        );
        assert_eq!(
            repetido,
            [
                PathBuf::from("/usr/bin/cps-render"),
                PathBuf::from("/usr/libexec/countpdfsimple/cps-render"),
                PathBuf::from("/usr/local/libexec/countpdfsimple/cps-render"),
            ]
        );
    }

    #[test]
    fn cache_lru_respeita_ordem_e_teto() {
        let mut cache = Cache::default();
        let a = textura_memoria(&[0u8; 16], 2, 2, 8);
        let b = textura_memoria(&[0u8; 16], 2, 2, 8);
        cache.inserir((0, 1000, 0, 0), a, 16);
        cache.inserir((1, 1000, 0, 0), b, 16);
        assert!(cache.obter((0, 1000, 0, 0)).is_some());
        assert!(cache.obter((1, 1000, 0, 0)).is_some());
        assert!(cache.obter((2, 1000, 0, 0)).is_none());
        cache.limpar();
        assert!(cache.obter((0, 1000, 0, 0)).is_none());
    }
}
