//! `cps` — interface GTK4 + libadwaita do CountPDFSimple.
//!
//! A interface nunca interpreta o PDF: lança `cps-render`, entrega **só o descritor** e valida
//! bitmaps e textos recebidos por `memfd` selado antes de exibir ou copiar.

// No Windows, o build de release é programa de janela: sem a janela preta de console ao lado.
// O de debug continua de console, para as mensagens de depuração aparecerem na bancada.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod alinhado;
mod apresentacao;
mod conteudo_ativo;
mod cores;
mod cursor;
mod dicas;
mod doacao;
mod falha;
#[cfg(windows)]
mod guarda_senha;
mod idioma;
mod impressao;
mod instalacao;
#[cfg(target_os = "linux")]
#[path = "../../render/src/liberacao_linux.rs"]
mod liberacao;
#[cfg(windows)]
#[path = "../../render/src/liberacao.rs"]
mod liberacao;
mod plataforma;
mod preferencias;
mod relato;
mod senha_guardada;
#[cfg(target_os = "linux")]
mod ssip;
mod tema;
mod validacao;
mod voz;
#[cfg(target_os = "linux")]
mod voz_interna;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use gtk4 as gtk;
use libadwaita as adw;

use adw::prelude::*;
use protocolo::{Pedido, Resposta, RetanguloPt};

const TIMEOUT: Duration = Duration::from_secs(10);
/// Prazo do primeiro pedido (subir o renderizador e abrir): logo depois de instalar, com as DLLs
/// e as 338 fontes do Windows fora do cache do disco, passou de 10 s (EP-CPS-51).
/// Aberto sem documento: sobe o renderizador confinado uma vez em segundo plano, só para se
/// conferir (`--sonda nada`, o mesmo do relato de problema). Na primeira vez depois de instalar
/// ou atualizar, é aqui que o Windows verifica os arquivos novos, enquanto a pessoa ainda escolhe
/// o PDF, e a primeira abertura de verdade fica mais rápida. Não lê documento nenhum e não muda
/// o confinamento; elevado, não faz nada (o leitor recusa documentos como administrador).
fn aquecer_renderizador() {
    static FEITO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if FEITO.swap(true, std::sync::atomic::Ordering::AcqRel) {
        return;
    }
    #[cfg(windows)]
    if matches!(instalacao::estado(), instalacao::Estado::Elevado) {
        return;
    }
    let Ok(bin) = caminho_renderizador() else {
        return;
    };
    let _ = std::thread::Builder::new()
        .name("aquecimento".into())
        .spawn(move || {
            let _ = plataforma::testar_confinamento(&bin, TIMEOUT_INICIO);
        });
}
/// Depois disso, a barra de status explica por que a abertura está demorando.
const AVISO_DEMORA: Duration = Duration::from_secs(4);
const TIMEOUT_INICIO: Duration = Duration::from_secs(60);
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
    resposta: Result<(Resposta, Option<plataforma::Anexo>), String>,
}

struct Documento {
    paginas: u32,
    pagina: u32,
    escala: f64,
    javascript: bool,
    anexos: u32,
    midia: bool,
    bytes: u64,
    comandos: Sender<Comando>,
    ultima_busca: Arc<AtomicU32>,
    filho: plataforma::Processo,
    /// O documento só abriu com senha. A senha em si não fica guardada aqui: Imprimir e
    /// Apresentar sobem outro renderizador e pedem a senha de novo na hora.
    protegido: bool,
}

/// Por que a abertura falhou.
enum FalhaAbertura {
    /// O documento pede senha, ou a senha dada está errada.
    Senha,
    /// A senha tem caracteres que este renderizador não consegue usar (código 8).
    SenhaNaoSuportada,
    Outra(String),
}

impl From<String> for FalhaAbertura {
    fn from(e: String) -> Self {
        FalhaAbertura::Outra(e)
    }
}

/// Tentativas de senha por abertura. Não é defesa contra adivinhação (quem tem o arquivo tenta
/// fora do leitor); só evita que um engano vire um laço de janelas.
const MAX_TENTATIVAS_SENHA: u32 = 5;

/// Ação que sobe outro renderizador confinado e por isso pede a senha de novo quando o
/// documento aberto é protegido (a senha não fica guardada na janela).
#[derive(Clone, Copy)]
enum AcaoProtegida {
    Imprimir,
    Apresentar { paginas: u32, atual: u32 },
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
        cursor::aplicar(&sobreposicao, cursor::Cursor::Texto);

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
    /// "Relatar problema" na barra de status: só aparece depois de um erro.
    relatar: gtk::Button,
    ultimo_erro: RefCell<Option<String>>,
    /// Tema da interface (e o que ele faz com a página).
    aparencia: Rc<tema::Aparencia>,
    /// Ajuste de visão escolhido (independe do tema).
    visao: Cell<cores::Visao>,
    /// Filtro de cor das páginas na tela, refeito quando tema ou visão mudam.
    filtro: RefCell<Rc<cores::Filtro>>,
    /// Arquivo aberto, para a impressão reabrir (o renderizador da tela já tem o dele).
    caminho: RefCell<Option<PathBuf>>,
    anterior: gtk::Button,
    proxima: gtk::Button,
    modo_arrastar: gtk::ToggleButton,
    aviso: adw::Banner,
    /// Texto do "Saiba mais" da faixa de aviso.
    aviso_detalhe: RefCell<String>,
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
    /// A resposta da seleção atual já chegou (com ou sem texto): não há mais o que esperar.
    selecao_respondida: Cell<bool>,
    /// Ler em voz alta a seleção assim que o texto dela chegar do renderizador.
    ler_ao_chegar: Cell<bool>,
    /// Leitura em voz alta (SAPI 5, só texto puro; R-56).
    voz: voz::Voz,
    lendo: Cell<bool>,
    /// Linux: aviso da voz interna nesta leitura (trecho pulado), mantido no fim em vez de
    /// "leitura concluída" para não sumir antes de ser visto.
    #[cfg(target_os = "linux")]
    aviso_leitura: RefCell<Option<String>>,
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
    /// Número do último pedido de abertura: um resultado que chega depois de outro pedido é
    /// descartado.
    abertura: Cell<u64>,
    /// Diálogo de senha na tela, se houver: abrir outro documento o fecha (R-62).
    dialogo_senha: RefCell<Option<adw::AlertDialog>>,
    /// Um documento está abrindo: só um renderizador subindo por vez, para que pedidos repetidos
    /// de um PDF lento não acumulem processos até o prazo de cada um (R-55).
    abrindo: Cell<bool>,
    proximo_id: Cell<u32>,
}

/// Diretório de libexec fixado na compilação (`CPS_LIBEXECDIR`), usado por pacotes: Debian/Arch
/// instalam em `/usr/libexec/countpdfsimple` e Flatpak em `/app/libexec/countpdfsimple`, onde a
/// busca por `~/.local` e `/usr/local` não chegaria. Só vale caminho absoluto.
#[cfg(target_os = "linux")]
const LIBEXEC_COMPILADO: Option<&str> = option_env!("CPS_LIBEXECDIR");

/// Ordem de busca do renderizador: ao lado do `cps` (build de desenvolvimento), depois o libexec
/// fixado na compilação (pacote), `~/.local/libexec` (instalação de usuário) e `/usr/local/libexec`
/// (instalação do sistema). O libexec do pacote vem antes do de usuário para que um `cps` de pacote
/// não pegue um `cps-render` antigo esquecido em `~/.local` (protocolo de outra versão).
#[cfg(target_os = "linux")]
fn candidatos_renderizador(
    exe: &Path,
    libexec: Option<&Path>,
    home: Option<&Path>,
) -> Vec<PathBuf> {
    candidatos_auxiliar("cps-render", exe, libexec, home)
}

/// Mesma ordem de busca de [`candidatos_renderizador`] para qualquer processo auxiliar
/// (`cps-render`, `cps-voz`).
#[cfg(target_os = "linux")]
fn candidatos_auxiliar(
    nome: &str,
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
        incluir(dir.join(nome));
        // Layout de prefixo relativo ao próprio executável (<prefixo>/bin/cps →
        // <prefixo>/libexec/countpdfsimple/cps-render): o pacote binário funciona extraído em
        // qualquer pasta, em /opt ou em ~/.local sem recompilar. `current_exe` já resolve links
        // simbólicos (/proc/self/exe), então um link em /usr/local/bin aponta para o prefixo real.
        if let Some(prefixo) = dir.parent() {
            incluir(prefixo.join("libexec/countpdfsimple").join(nome));
        }
    }
    if let Some(dir) = libexec.filter(|d| d.is_absolute()) {
        incluir(dir.join(nome));
    }
    if let Some(home) = home {
        incluir(home.join(".local/libexec/countpdfsimple").join(nome));
    }
    incluir(Path::new("/usr/local/libexec/countpdfsimple").join(nome));
    candidatos
}

#[cfg(target_os = "linux")]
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

/// `cps-voz` (voz interna), procurado como o renderizador. Sem ele, só a voz do sistema.
#[cfg(target_os = "linux")]
fn caminho_cps_voz() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let libexec = LIBEXEC_COMPILADO.map(Path::new);
    candidatos_auxiliar("cps-voz", &exe, libexec, home.as_deref())
        .into_iter()
        .find(|c| c.is_file())
}

/// Como a leitura em voz alta deve escolher a voz, a partir das preferências.
#[cfg(target_os = "linux")]
fn config_voz(p: &preferencias::Preferencias) -> voz_interna::Config {
    let interface = idioma::resolver(p.idioma);
    voz_interna::Config {
        interna_sempre: p.leitura.voz_interna,
        flatpak: voz_interna::em_flatpak(),
        idioma_fixo: p.leitura.idioma,
        latino: ::voz::escrita::latino_da_interface(interface.id()),
        interface_ja: interface == idioma::Idioma::Ja,
        bin: caminho_cps_voz(),
        dados: voz_interna::localizar_dados(),
        pacotes: voz_interna::pasta_pacotes(),
        cache: voz_interna::pasta_cache(),
    }
}

/// Linux: submenu "Leitura em voz alta" — voz interna e idioma da leitura. No Flatpak a voz
/// interna é a única, então a opção de forçá-la não aparece.
#[cfg(target_os = "linux")]
fn menu_leitura() -> gtk::gio::Menu {
    let idiomas = gtk::gio::Menu::new();
    idiomas.append(
        Some(idioma::t("Automático (pela escrita do texto)")),
        Some("app.idioma_leitura::auto"),
    );
    for i in ::voz::protocolo::Idioma::TODOS {
        idiomas.append(
            Some(voz_interna::nome(i)),
            Some(&format!("app.idioma_leitura::{}", i.codigo())),
        );
    }
    let leitura = gtk::gio::Menu::new();
    if !voz_interna::em_flatpak() {
        leitura.append(
            Some(idioma::t("Usar sempre a voz interna")),
            Some("app.voz_interna"),
        );
    }
    leitura.append_submenu(Some(idioma::t("Idioma da voz interna")), &idiomas);
    let pacotes = gtk::gio::Menu::new();
    pacotes.append(
        Some(idioma::t("Instalar idioma…")),
        Some("app.instalar_idioma"),
    );
    pacotes.append(Some(idioma::t("Vozes…")), Some("app.vozes"));
    leitura.append_section(None, &pacotes);
    let secao = gtk::gio::Menu::new();
    secao.append_submenu(Some(idioma::t("Leitura em voz alta")), &leitura);
    secao
}

/// Linux: ações do submenu de leitura; cada mudança vai para as preferências e para a voz.
#[cfg(target_os = "linux")]
fn acoes_leitura(app: &adw::Application, tela: &Rc<Tela>) {
    let p = preferencias::carregar();
    let interna = gtk::gio::SimpleAction::new_stateful(
        "voz_interna",
        None,
        &p.leitura.voz_interna.to_variant(),
    );
    let t = tela.clone();
    interna.connect_activate(move |acao, _| {
        let novo = !acao.state().and_then(|v| v.get::<bool>()).unwrap_or(false);
        acao.set_state(&novo.to_variant());
        t.mudar_leitura(|l| l.voz_interna = novo);
    });
    app.add_action(&interna);
    let lingua = gtk::gio::SimpleAction::new_stateful(
        "idioma_leitura",
        Some(gtk::glib::VariantTy::STRING),
        &p.leitura.idioma.map_or("auto", |i| i.codigo()).to_variant(),
    );
    let t = tela.clone();
    lingua.connect_change_state(move |acao, estado| {
        let Some(codigo) = estado.and_then(|v| v.get::<String>()) else {
            return;
        };
        let escolha = match codigo.as_str() {
            "auto" => None,
            outro => match ::voz::protocolo::Idioma::de_codigo(outro) {
                Some(i) => Some(i),
                None => return,
            },
        };
        acao.set_state(&codigo.to_variant());
        t.mudar_leitura(|l| l.idioma = escolha);
    });
    app.add_action(&lingua);

    let instalar = gtk::gio::SimpleAction::new("instalar_idioma", None);
    let t = tela.clone();
    instalar.connect_activate(move |_, _| instalar_idioma(&t));
    app.add_action(&instalar);

    let vozes = gtk::gio::SimpleAction::new("vozes", None);
    let t = tela.clone();
    vozes.connect_activate(move |_, _| {
        let cfg = config_voz(&preferencias::carregar());
        let texto = voz_interna::resumo(
            cfg.dados.as_deref(),
            cfg.pacotes.as_deref(),
            cfg.usa_sistema(),
        );
        let dialogo = adw::AlertDialog::new(Some(idioma::t("Vozes da leitura")), Some(&texto));
        dialogo.add_response("instalar", idioma::t("Instalar idioma…"));
        dialogo.add_response("fechar", idioma::t("Fechar"));
        dialogo.set_default_response(Some("fechar"));
        dialogo.set_close_response("fechar");
        let t2 = t.clone();
        dialogo.connect_response(Some("instalar"), move |_, _| instalar_idioma(&t2));
        dialogo.present(Some(&t.janela));
    });
    app.add_action(&vozes);
}

/// Linux: "Instalar idioma…" — o usuário escolhe um `.cpsvoz` baixado; o leitor confere o
/// SHA-384 contra o manifesto compilado antes de abrir o conteúdo e copia para a pasta de
/// pacotes. No Flatpak o seletor é o do portal.
#[cfg(target_os = "linux")]
fn instalar_idioma(tela: &Rc<Tela>) {
    let dialogo = gtk::FileDialog::new();
    dialogo.set_title(idioma::t("Instalar idioma da voz interna"));
    let filtro = gtk::FileFilter::new();
    filtro.set_name(Some(idioma::t("Pacote de idioma (.cpsvoz)")));
    filtro.add_suffix("cpsvoz");
    let filtros = gtk::gio::ListStore::new::<gtk::FileFilter>();
    filtros.append(&filtro);
    dialogo.set_filters(Some(&filtros));
    dialogo.set_default_filter(Some(&filtro));
    let janela = tela.janela.clone();
    let tela = tela.clone();
    dialogo.open(
        Some(&janela),
        gtk::gio::Cancellable::NONE,
        move |resultado| {
            let Some(caminho) = resultado.ok().and_then(|a| a.path()) else {
                return;
            };
            match voz_interna::instalar(&caminho) {
                Ok(i) => {
                    tela.status.set_text(&idioma::tf(
                        "idioma {} instalado na voz interna",
                        &[&voz_interna::nome(i)],
                    ));
                    tela.voz.configurar(config_voz(&preferencias::carregar()));
                }
                Err(msg) => tela.status.set_text(&msg),
            }
        },
    );
}

/// Barra de status quando a leitura em voz alta não tem voz.
#[cfg(windows)]
fn voz_indisponivel() -> &'static str {
    idioma::t("a voz do Windows não está disponível")
}

#[cfg(not(windows))]
fn voz_indisponivel() -> &'static str {
    idioma::t("nenhuma voz do sistema encontrada (instale o speech-dispatcher)")
}

/// No Windows o renderizador só é procurado ao lado do `cps.exe`, na pasta do programa
/// (Program Files, com ACL do instalador): nada de pastas do usuário nem `PATH`.
#[cfg(windows)]
fn caminho_renderizador() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("localizar cps: {e}"))?;
    let caminho = exe
        .parent()
        .map(|d| d.join("cps-render.exe"))
        .ok_or("pasta do cps desconhecida")?;
    if caminho.is_file() {
        Ok(caminho)
    } else {
        Err(format!(
            "cps-render.exe não encontrado em {}",
            caminho.display()
        ))
    }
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

/// O lado do worker de um documento aberto: a conexão com o renderizador e as filas.
///
/// [`Trabalho::servir`] tem de rodar **na mesma thread que criou o renderizador**. No Linux o
/// renderizador pede `PR_SET_PDEATHSIG` (SIGKILL), e o kernel considera "pai" a *thread* que fez
/// o fork, não o processo: se ela terminar, o renderizador morre junto. Servindo os pedidos nela,
/// o renderizador vive exatamente enquanto o documento está aberto, e morre se a interface cair.
struct Trabalho {
    sock: plataforma::Conexao,
    comandos: Receiver<Comando>,
    respostas: async_channel::Sender<Resultado>,
    ultima_busca: Arc<AtomicU32>,
}

impl Trabalho {
    /// Atende os pedidos até `Encerrar`, até a interface largar o documento ou até ela parar de
    /// ler as respostas. Bloqueia a thread que o chama.
    fn servir(self) {
        let Trabalho {
            sock,
            comandos,
            respostas,
            ultima_busca,
        } = self;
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
            let resposta = sock.trocar(id, &pedido, None);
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
    }
}

/// Sobe o renderizador e abre o documento. Quem chama tem de rodar o [`Trabalho`] devolvido
/// nesta mesma thread (veja [`Trabalho`]).
fn iniciar(
    caminho: &Path,
    escala: f64,
    senha: Option<protocolo::Senha>,
) -> Result<(Documento, async_channel::Receiver<Resultado>, Trabalho), FalhaAbertura> {
    let (arquivo, meta) = abrir_pdf(caminho)?;
    let bin = caminho_renderizador()?;
    let (mut sock, mut filho) = plataforma::iniciar_renderizador(&bin, TIMEOUT_INICIO)?;
    // O PDF vai anexado ao `Abrir` (fd por SCM_RIGHTS no Linux, handle só de leitura no
    // Windows) e o arquivo fecha aqui no fim: o renderizador fica com a cópia dele. A senha,
    // quando há, só sai deste processo por este canal, para o renderizador confinado, e é
    // zerada aqui assim que a tentativa termina: o documento aberto guarda só se é protegido.
    let protegido = senha.is_some();
    let pedido = Pedido::Abrir {
        senha: senha.clone(),
    };
    let aberto = sock.trocar(1, &pedido, Some(&arquivo));
    drop(pedido);
    drop(senha);
    drop(arquivo);
    let (paginas, javascript, anexos, midia) = match aberto {
        Ok((
            Resposta::Aberto {
                paginas,
                javascript,
                anexos,
                midia,
            },
            _,
        )) => (paginas, javascript, anexos, midia),
        Ok((Resposta::Erro { codigo }, _)) if codigo == protocolo::ERRO_SENHA => {
            encerrar(&mut filho);
            return Err(FalhaAbertura::Senha);
        }
        Ok((Resposta::Erro { codigo }, _)) if codigo == protocolo::ERRO_SENHA_NAO_SUPORTADA => {
            encerrar(&mut filho);
            return Err(FalhaAbertura::SenhaNaoSuportada);
        }
        Ok((Resposta::Erro { codigo }, _)) => {
            encerrar(&mut filho);
            return Err(idioma::tf("documento recusado (código {})", &[&codigo]).into());
        }
        Ok(_) => {
            encerrar(&mut filho);
            return Err(String::from(idioma::t("resposta inesperada ao abrir")).into());
        }
        Err(e) => {
            encerrar(&mut filho);
            return Err(e.into());
        }
    };

    if let Err(e) = sock.definir_prazo(TIMEOUT) {
        encerrar(&mut filho);
        return Err(e.into());
    }

    let (tx_comandos, rx_comandos) = mpsc::channel();
    let (tx_respostas, rx_respostas) = async_channel::unbounded();
    let ultima_busca = Arc::new(AtomicU32::new(0));
    let trabalho = Trabalho {
        sock,
        comandos: rx_comandos,
        respostas: tx_respostas,
        ultima_busca: ultima_busca.clone(),
    };

    Ok((
        Documento {
            paginas,
            pagina: 0,
            escala,
            javascript,
            anexos,
            midia,
            bytes: meta.len(),
            comandos: tx_comandos,
            ultima_busca,
            filho,
            protegido,
        },
        rx_respostas,
        trabalho,
    ))
}

/// Abre o PDF só para leitura e confere que é um arquivo regular dentro do limite.
fn abrir_pdf(caminho: &Path) -> Result<(std::fs::File, std::fs::Metadata), String> {
    // No Windows o caminho pode ser pipe ou dispositivo: `abrir_documento` recusa e abre sem
    // deixar quem está do outro lado se passar pelo usuário.
    #[cfg(windows)]
    let arquivo = transporte::abrir_documento(caminho);
    #[cfg(not(windows))]
    let arquivo = std::fs::File::open(caminho);
    let arquivo = arquivo.map_err(|e| format!("abrir {}: {e}", caminho.display()))?;
    let meta = arquivo
        .metadata()
        .map_err(|e| format!("estat {}: {e}", caminho.display()))?;
    if !meta.is_file() {
        return Err(idioma::t("o caminho não é um arquivo regular").into());
    }
    if meta.len() > MAX_PDF {
        return Err(idioma::tf(
            "arquivo de {} bytes excede o limite",
            &[&meta.len()],
        ));
    }
    Ok((arquivo, meta))
}

fn encerrar(filho: &mut plataforma::Processo) {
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

    /// Refaz o filtro de cor (tema ou visão mudou) e repinta páginas e miniaturas: as texturas
    /// guardadas foram feitas com o filtro antigo, então saem do cache.
    fn recolorir(&self) {
        let novo = cores::Filtro::novo(self.aparencia.pagina(), self.visao.get());
        *self.filtro.borrow_mut() = Rc::new(novo);
        self.cache.borrow_mut().limpar();
        for slot in self.slots.borrow().iter() {
            slot.descartar_tiles();
        }
        self.escala_tela_mudou();
    }

    /// Linux: muda uma escolha da leitura em voz alta, guarda e avisa a voz.
    #[cfg(target_os = "linux")]
    fn mudar_leitura(&self, mudar: impl FnOnce(&mut preferencias::Leitura)) {
        let mut p = preferencias::carregar();
        mudar(&mut p.leitura);
        if let Err(e) = preferencias::salvar(&p) {
            self.status.set_text(&idioma::tf(
                "Não foi possível guardar a preferência: {}",
                &[&e],
            ));
        }
        self.voz.configurar(config_voz(&p));
    }

    fn salvar_preferencias(&self) {
        // Relê para não apagar o que outras partes guardaram (ex.: a apresentação).
        let mut p = preferencias::carregar();
        p.tema = self.aparencia.tema();
        p.visao = self.visao.get();
        if let Err(e) = preferencias::salvar(&p) {
            self.status.set_text(&idioma::tf(
                "Não foi possível guardar a preferência: {}",
                &[&e],
            ));
        }
    }

    /// O documento aberto só abriu com senha? A senha em si não fica guardada na janela.
    fn protegido(&self) -> bool {
        self.doc.borrow().as_ref().is_some_and(|d| d.protegido)
    }

    fn imprimir(self: &Rc<Self>) {
        let Some(caminho) = self.caminho.borrow().clone() else {
            self.status
                .set_text(idioma::t("Abra um PDF para imprimir."));
            return;
        };
        let titulo = self
            .janela
            .title()
            .map(|t| t.to_string())
            .unwrap_or_default();
        if self.protegido() {
            self.pedir_senha_acao(caminho, titulo, AcaoProtegida::Imprimir);
            return;
        }
        self.imprimir_com(caminho, titulo, None);
    }

    /// `senha` só existe em memória durante a ação (aqui, até o renderizador da impressão
    /// abrir a sessão e ela ser zerada); o documento aberto não guarda cópia.
    fn imprimir_com(&self, caminho: PathBuf, titulo: String, senha: Option<protocolo::Senha>) {
        match (abrir_pdf(&caminho), caminho_renderizador()) {
            (Ok((arquivo, _)), Ok(bin)) => {
                impressao::imprimir(&self.janela, &self.status, bin, arquivo, senha, &titulo)
            }
            (Err(e), _) | (_, Err(e)) => {
                self.mostrar_erro(idioma::tf("Não foi possível imprimir: {}", &[&e]))
            }
        }
    }

    /// Modo apresentação (tela cheia), com outro renderizador confinado, como a impressão.
    fn apresentar(self: &Rc<Self>) {
        let Some(caminho) = self.caminho.borrow().clone() else {
            self.status
                .set_text(idioma::t("Abra um PDF para apresentar."));
            return;
        };
        let Some((paginas, atual)) = self.doc.borrow().as_ref().map(|d| (d.paginas, d.pagina))
        else {
            self.status
                .set_text(idioma::t("Abra um PDF para apresentar."));
            return;
        };
        let titulo = self
            .janela
            .title()
            .map(|t| t.to_string())
            .unwrap_or_default();
        if self.protegido() {
            self.pedir_senha_acao(
                caminho,
                titulo,
                AcaoProtegida::Apresentar { paginas, atual },
            );
            return;
        }
        self.apresentar_com(caminho, titulo, paginas, atual, None);
    }

    /// `senha` vive só até a sessão da apresentação abrir; a cópia da janela não existe.
    fn apresentar_com(
        &self,
        caminho: PathBuf,
        titulo: String,
        paginas: u32,
        atual: u32,
        senha: Option<protocolo::Senha>,
    ) {
        match (abrir_pdf(&caminho), caminho_renderizador()) {
            (Ok((arquivo, _)), Ok(bin)) => apresentacao::preparar(
                &self.janela,
                &self.status,
                bin,
                arquivo,
                senha,
                &titulo,
                paginas,
                atual,
            ),
            (Err(e), _) | (_, Err(e)) => {
                self.mostrar_erro(idioma::tf("Não foi possível apresentar: {}", &[&e]))
            }
        }
    }

    /// Pede a senha de novo antes de Imprimir/Apresentar um documento protegido. A senha
    /// digitada vai só para a ação e é zerada quando ela termina; o documento aberto não
    /// guarda cópia.
    fn pedir_senha_acao(self: &Rc<Self>, caminho: PathBuf, titulo: String, acao: AcaoProtegida) {
        let base = caminho
            .file_name()
            .map(|b| b.to_string_lossy().into_owned())
            .unwrap_or_default();
        let corpo = idioma::tf("“{}” é protegido por senha.", &[&base]);
        let dialogo = adw::AlertDialog::new(Some(idioma::t("Documento protegido")), Some(&corpo));
        // Antes da primeira tecla: enquanto se digita, a senha já está na memória da janela.
        #[cfg(target_os = "linux")]
        let zerando = {
            plataforma::proteger_memoria();
            Cell::new(liberacao::Zerando::novo())
        };
        #[cfg(windows)]
        let guarda = guarda_senha::Guarda::nova();
        let entrada = campo_de_senha();
        #[cfg(windows)]
        dialogo.set_extra_child(Some(&guarda.ligar(&entrada)));
        #[cfg(not(windows))]
        dialogo.set_extra_child(Some(&entrada));
        dialogo.add_response("cancelar", idioma::t("Cancelar"));
        let rotulo = match acao {
            AcaoProtegida::Imprimir => idioma::t("Imprimir"),
            AcaoProtegida::Apresentar { .. } => idioma::t("Apresentar"),
        };
        dialogo.add_response("confirmar", rotulo);
        dialogo.set_response_appearance("confirmar", adw::ResponseAppearance::Suggested);
        dialogo.set_default_response(Some("confirmar"));
        dialogo.set_close_response("cancelar");
        dialogo.set_focus(Some(&entrada));
        let tela = self.clone();
        let campo = entrada.clone();
        let pedido = self.abertura.get();
        *self.dialogo_senha.borrow_mut() = Some(dialogo.clone());
        dialogo.connect_response(None, move |_, resposta| {
            #[cfg(windows)]
            guarda.completar();
            let senha = senha_do_campo(&campo);
            sobrescrever_campo(&campo);
            #[cfg(target_os = "linux")]
            soltar_depois(zerando.take());
            #[cfg(windows)]
            guarda.encerrar();
            if tela.abertura.get() != pedido {
                return;
            }
            tela.dialogo_senha.take();
            if resposta != "confirmar" {
                drop(senha);
                return;
            }
            match acao {
                AcaoProtegida::Imprimir => {
                    tela.imprimir_com(caminho.clone(), titulo.clone(), Some(senha));
                }
                AcaoProtegida::Apresentar { paginas, atual } => {
                    tela.apresentar_com(
                        caminho.clone(),
                        titulo.clone(),
                        paginas,
                        atual,
                        Some(senha),
                    );
                }
            }
        });
        // Antes da primeira tecla: enquanto se digita, a senha já está na memória da janela.
        dialogo.present(Some(&self.janela));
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
            // Documento aberto com o modo mão já ligado: as páginas novas já mostram a mão.
            if self.modo_arrastar.is_active() {
                cursor::aplicar(&slot.sobreposicao, cursor::Cursor::Mao);
            }
            self.paginas_box.append(&slot.caixa);
            slots.push(slot);
        }
        if paginas as usize > MAX_SLOTS {
            let aviso = gtk::Label::new(Some(idioma::t(
                "rolagem contínua limitada a 2 000 páginas; use o campo pág. para saltar",
            )));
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
                    cursor::aplicar(&s.sobreposicao, cursor::Cursor::MaoFechada);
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
                    let c = if t.modo_arrastar.is_active() {
                        cursor::Cursor::Mao
                    } else {
                        cursor::Cursor::Texto
                    };
                    cursor::aplicar(&s.sobreposicao, c);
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
        self.ler_ao_chegar.set(false);
        self.selecao_respondida.set(false);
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
            if self.id_selecao.get() != 0 && !self.selecao_respondida.get() {
                self.origem_copia.set(origem);
                self.copiar_ao_chegar.set(true);
                self.status
                    .set_text(idioma::t("extraindo texto selecionado…"));
            } else {
                self.sombra.registrar(telemetria::Evento::CopiaSemSelecao);
                self.status.set_text(idioma::t(
                    "nenhum texto selecionado (arraste com o mouse sobre o texto)",
                ));
            }
            return;
        }
        self.janela.clipboard().set_text(&texto);
        let chars = texto.chars().count();
        self.sombra
            .registrar(telemetria::Evento::Copiado { chars, origem });
        self.status.set_text(&idioma::tf(
            "copiado para a área de transferência ({} caractere(s))",
            &[&chars],
        ));
    }

    /// Lê a seleção em voz alta, ou para a leitura em andamento.
    fn ler_selecao(&self) {
        if self.lendo.get() {
            self.parar_leitura();
            return;
        }
        let texto = self.texto_selecionado.borrow().clone();
        if texto.is_empty() {
            if self.id_selecao.get() != 0 && !self.selecao_respondida.get() {
                self.ler_ao_chegar.set(true);
                self.status
                    .set_text(idioma::t("extraindo texto selecionado…"));
            } else if self.id_selecao.get() != 0 {
                // A área foi selecionada, mas não tem texto (página escaneada ou desenhada).
                self.status
                    .set_text(idioma::t("nenhum texto na área selecionada"));
            } else {
                self.status.set_text(idioma::t(
                    "nenhum texto selecionado (arraste com o mouse sobre o texto)",
                ));
            }
            return;
        }
        let (limpo, cortado) = voz::texto_para_voz(&texto);
        if limpo.is_empty() {
            self.status
                .set_text(idioma::t("nenhum texto na área selecionada"));
            return;
        }
        self.voz.falar(&limpo);
        self.lendo.set(true);
        #[cfg(target_os = "linux")]
        self.aviso_leitura.replace(None);
        if cortado {
            self.status.set_text(&idioma::tf(
                "lendo em voz alta os primeiros {} caracteres — Ctrl+Shift+U ou Esc para parar",
                &[&voz::MAX_CARACTERES_VOZ],
            ));
        } else {
            self.status.set_text(idioma::t(
                "lendo em voz alta — Ctrl+Shift+U ou Esc para parar",
            ));
        }
    }

    fn parar_leitura(&self) {
        if self.lendo.replace(false) {
            self.voz.parar();
            self.status.set_text(idioma::t("leitura interrompida"));
        }
    }

    fn limpar_selecao(&self) {
        self.parar_leitura();
        self.id_selecao.set(0);
        self.copiar_ao_chegar.set(false);
        self.ler_ao_chegar.set(false);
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
            self.busca_resumo
                .set_text(idioma::t("Digite e pressione Enter"));
            return;
        }
        if termo.len() > protocolo::MAX_TERMO_BUSCA {
            self.busca_resumo.set_text(idioma::t("Termo muito longo"));
            return;
        }

        let paginas = self.paginas();
        if paginas == 0 || !self.vivo.get() {
            self.busca_resumo
                .set_text(idioma::t("Nenhum documento aberto"));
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
        self.busca_resumo.set_text(idioma::t("Buscando…"));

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
            .set_text(&idioma::contador(pagina + 1, self.paginas()));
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
                self.status.set_text(&idioma::tf(
                    "renderizador encerrou ({}) — reabra o documento",
                    &[&e],
                ));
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
                if let Ok((mut bytes, _)) = plataforma::ler_bitmap(fd, largura, altura, stride) {
                    self.filtro
                        .borrow()
                        .aplicar(&mut bytes, largura, altura, stride);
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
                self.selecao_respondida.set(true);
                self.sombra.registrar(telemetria::Evento::TextoSelecionado {
                    pagina,
                    bytes: tamanho,
                    ms,
                });
                if tamanho == 0 {
                    self.texto_selecionado.borrow_mut().clear();
                    self.status
                        .set_text(idioma::t("nenhum texto na área selecionada"));
                    return;
                }
                let Some(fd) = fd else {
                    self.status
                        .set_text(idioma::t("texto chegou sem descritor"));
                    return;
                };
                match plataforma::ler_texto(fd, tamanho) {
                    Ok(limpo) => {
                        let chars = limpo.chars().count();
                        let resumo = previa_segura(&limpo, MAX_PREVIA);
                        *self.texto_selecionado.borrow_mut() = limpo;
                        if self.copiar_ao_chegar.take() {
                            self.copiar_selecao(self.origem_copia.get());
                        } else if self.ler_ao_chegar.take() {
                            self.ler_selecao();
                        } else if chars > 0 {
                            self.status.set_text(&idioma::tf(
                                "selecionado ({} car.): \"{}\" — Ctrl+C ou botão direito → Copiar",
                                &[&chars, &resumo],
                            ));
                        } else {
                            self.status
                                .set_text(idioma::t("nenhum texto na área selecionada"));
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
                        rotulo.set_text(&idioma::tf(
                            "pág. {}  •  {} achado(s)",
                            &[&(indice + 1), &total],
                        ));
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
                if let Ok((mut bytes, _)) = plataforma::ler_bitmap(fd, largura, altura, stride) {
                    self.filtro
                        .borrow()
                        .aplicar(&mut bytes, largura, altura, stride);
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
                self.mostrar_erro(idioma::tf("renderizador recusou (código {})", &[&codigo]));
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
            self.busca_resumo.set_text(&idioma::tf(
                "Buscando ({}/{})… {} pág. ({} ocorr.)",
                &[&buscadas, &total_doc, &pags, &ocorrs],
            ));
        } else if pags == 0 {
            self.busca_resumo
                .set_text(idioma::t("Nenhuma página contém o termo"));
        } else {
            self.busca_resumo.set_text(&idioma::tf(
                "{} página(s) destacada(s) ({} ocorr.)",
                &[&pags, &ocorrs],
            ));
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
            let aviso = gtk::Label::new(Some(idioma::t("demais páginas não listadas")));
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

    fn atualizar_aviso(&self, javascript: bool, anexos: u32, midia: bool) {
        match conteudo_ativo::avisos(javascript, anexos > 0, midia) {
            Some((faixa, detalhe)) => {
                self.aviso.set_title(&faixa);
                *self.aviso_detalhe.borrow_mut() = detalhe;
                self.aviso.set_revealed(true);
            }
            None => self.aviso.set_revealed(false),
        }
    }

    /// "Saiba mais" da faixa: a explicação completa, com educação e sem sugerir outro programa.
    fn explicar_aviso(&self) {
        let dialogo = adw::AlertDialog::new(
            Some(idioma::t("Recursos indisponíveis por segurança")),
            Some(&self.aviso_detalhe.borrow()),
        );
        dialogo.add_response("ok", idioma::t("Entendi"));
        dialogo.set_default_response(Some("ok"));
        dialogo.present(Some(&self.janela));
    }

    fn abrir(self: &Rc<Self>, caminho: PathBuf) {
        self.abrir_com(caminho, None, 0);
    }

    /// Abre `caminho`; `senha` vem do diálogo de senha e `tentativa` conta quantas já foram.
    fn abrir_com(
        self: &Rc<Self>,
        caminho: PathBuf,
        senha: Option<protocolo::Senha>,
        tentativa: u32,
    ) {
        // Como administrador, nenhum documento é aberto: não é necessário e foi onde o leitor
        // travou ao ser aberto pelo fim do instalador (EP-CPS-47).
        #[cfg(windows)]
        if matches!(instalacao::estado(), instalacao::Estado::Elevado) {
            self.mostrar_erro(idioma::t(instalacao::RECUSA_ELEVADO).into());
            return;
        }
        if self.abrindo.get() {
            self.status
                .set_text(idioma::t("Aguarde: outro documento ainda está abrindo"));
            return;
        }
        let comeco = Instant::now();
        let base = caminho
            .file_name()
            .map(|b| b.to_string_lossy().into_owned())
            .unwrap_or_default();
        let pedido = self.abertura.get().wrapping_add(1);
        self.abertura.set(pedido);
        self.abrindo.set(true);
        // Um pedido de senha de outro documento perdeu o sentido. Fechar responde "cancelar", e a
        // resposta vê que `abertura` mudou e não mexe no documento novo.
        let antigo = self.dialogo_senha.take();
        if let Some(antigo) = antigo {
            antigo.close();
        }
        self.status.set_text(idioma::t("Abrindo o documento…"));
        // Logo depois de instalar ou atualizar, o Windows verifica os arquivos novos do leitor e a
        // primeira abertura leva alguns segundos (EP-CPS-51). Passado `AVISO_DEMORA`, a barra
        // explica que isso é esperado, para não parecer defeito.
        {
            let tela = Rc::downgrade(self);
            gtk::glib::timeout_add_local_once(AVISO_DEMORA, move || {
                if let Some(tela) = tela.upgrade()
                    && tela.abrindo.get()
                    && tela.abertura.get() == pedido
                {
                    tela.status.set_text(idioma::t(
                        "Abrindo o documento… A primeira abertura depois de instalar ou atualizar \
                         leva alguns segundos enquanto o Windows verifica os arquivos novos. \
                         É normal e não se repete.",
                    ));
                }
            });
        }
        // O renderizador sobe fora da thread da interface: logo depois de instalar isso passou
        // de 10 s com a janela congelada, e parecia que o leitor tinha travado (EP-CPS-51).
        let (tx, rx) = async_channel::bounded(1);
        let alvo = caminho.clone();
        // A mesma thread depois atende os pedidos do documento: no Linux o renderizador morre
        // quando a thread que o criou termina (PR_SET_PDEATHSIG; veja `Trabalho`).
        std::thread::spawn(move || match iniciar(&alvo, 1.0, senha) {
            Ok((doc, respostas, trabalho)) => {
                // Se a interface já não espera (janela fechada), o `Documento` volta no erro e o
                // Drop dele encerra o renderizador.
                if tx.send_blocking(Ok((doc, respostas))).is_ok() {
                    trabalho.servir();
                }
            }
            Err(e) => {
                let _ = tx.send_blocking(Err(e));
            }
        });
        let tela = self.clone();
        gtk::glib::spawn_future_local(async move {
            let recebido = rx.recv().await;
            tela.abrindo.set(false);
            let Ok(resultado) = recebido else {
                tela.status
                    .set_text(idioma::t("o renderizador terminou sem responder"));
                return;
            };
            // Outro documento foi pedido enquanto este abria: este é descartado, e o Drop do
            // Documento encerra o renderizador dele.
            if tela.abertura.get() == pedido {
                tela.concluir_abertura(caminho, base, comeco, tentativa, resultado);
            }
        });
    }

    fn concluir_abertura(
        self: &Rc<Self>,
        caminho: PathBuf,
        base: String,
        comeco: Instant,
        tentativa: u32,
        resultado: Result<(Documento, async_channel::Receiver<Resultado>), FalhaAbertura>,
    ) {
        match resultado {
            Ok((doc, respostas)) => {
                self.parar_leitura();
                *self.caminho.borrow_mut() = Some(caminho.clone());
                let (javascript, anexos, midia, paginas, bytes) = (
                    doc.javascript,
                    doc.anexos,
                    doc.midia,
                    doc.paginas,
                    doc.bytes,
                );
                self.vivo.set(true);
                self.geracao.set(self.geracao.get().wrapping_add(1));
                let geracao = self.geracao.get();
                *self.doc.borrow_mut() = Some(doc);
                self.cache.borrow_mut().limpar();
                self.texto_selecionado.borrow_mut().clear();
                self.termo_busca_ativo.borrow_mut().clear();
                self.id_selecao.set(0);
                self.busca_entrada.set_text("");
                self.busca_resumo
                    .set_text(idioma::t("Digite e pressione Enter"));
                self.pilha.set_visible_child_name("leitor");
                // Só o nome do arquivo: cabe na barra e identifica a janela no alternador.
                let titulo = if base.is_empty() {
                    "CountPDFSimple".to_string()
                } else {
                    base.clone()
                };
                self.janela.set_title(Some(&titulo));
                self.atualizar_aviso(javascript, anexos, midia);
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
            Err(FalhaAbertura::Senha) if tentativa < MAX_TENTATIVAS_SENHA => {
                self.status.set_text("");
                self.pedir_senha(caminho, base, tentativa, false);
            }
            Err(FalhaAbertura::SenhaNaoSuportada) if tentativa < MAX_TENTATIVAS_SENHA => {
                self.status.set_text("");
                self.pedir_senha(caminho, base, tentativa, true);
            }
            Err(FalhaAbertura::SenhaNaoSuportada) => {
                self.falhar_abertura(idioma::t("senha com caracteres não suportados").into());
            }
            Err(FalhaAbertura::Senha) => {
                self.falhar_abertura(idioma::t("senha incorreta").into());
            }
            Err(FalhaAbertura::Outra(e)) => self.falhar_abertura(e),
        }
    }

    fn falhar_abertura(&self, motivo: String) {
        *self.doc.borrow_mut() = None;
        *self.caminho.borrow_mut() = None;
        self.vivo.set(false);
        self.pilha.set_visible_child_name("vazio");
        self.janela.set_title(Some("CountPDFSimple"));
        self.aviso.set_revealed(false);
        self.limpar_painel();
        self.limpar_slots();
        self.pagina_rotulo.set_text("");
        self.mostrar_erro(idioma::tf("Não foi possível abrir: {}", &[&motivo]));
        self.atualizar_controles();
    }

    /// Diálogo de senha do documento. A senha fica num `GtkPasswordEntry` (memória segura do
    /// GTK, sem copiar nem recortar), é lida direto para uma [`protocolo::Senha`] e o campo é
    /// esvaziado em seguida. Ela nunca vai para o status, a telemetria, o relato nem o disco.
    fn pedir_senha(
        self: &Rc<Self>,
        caminho: PathBuf,
        base: String,
        tentativa: u32,
        nao_suportada: bool,
    ) {
        let corpo = if nao_suportada {
            idioma::t(
                "A senha tem caracteres que o leitor ainda não consegue usar (fora do alfabeto latino). Tente de novo.",
            )
            .to_owned()
        } else if tentativa == 0 {
            idioma::tf("“{}” é protegido por senha.", &[&base])
        } else {
            idioma::tf("Senha incorreta para “{}”. Tente de novo.", &[&base])
        };
        let dialogo = adw::AlertDialog::new(Some(idioma::t("Documento protegido")), Some(&corpo));
        // Antes da primeira tecla: enquanto se digita, a senha já está na memória da janela.
        #[cfg(target_os = "linux")]
        let zerando = {
            plataforma::proteger_memoria();
            Cell::new(liberacao::Zerando::novo())
        };
        #[cfg(windows)]
        let guarda = guarda_senha::Guarda::nova();
        let entrada = campo_de_senha();
        #[cfg(windows)]
        dialogo.set_extra_child(Some(&guarda.ligar(&entrada)));
        #[cfg(not(windows))]
        dialogo.set_extra_child(Some(&entrada));
        dialogo.add_response("cancelar", idioma::t("Cancelar"));
        dialogo.add_response("abrir", idioma::t("Abrir"));
        dialogo.set_response_appearance("abrir", adw::ResponseAppearance::Suggested);
        dialogo.set_default_response(Some("abrir"));
        dialogo.set_close_response("cancelar");
        dialogo.set_focus(Some(&entrada));
        let tela = self.clone();
        let campo = entrada.clone();
        let pedido = self.abertura.get();
        *self.dialogo_senha.borrow_mut() = Some(dialogo.clone());
        dialogo.connect_response(None, move |_, resposta| {
            #[cfg(windows)]
            guarda.completar();
            let senha = senha_do_campo(&campo);
            sobrescrever_campo(&campo);
            #[cfg(target_os = "linux")]
            soltar_depois(zerando.take());
            #[cfg(windows)]
            guarda.encerrar();
            if tela.abertura.get() != pedido {
                return;
            }
            tela.dialogo_senha.take();
            if resposta != "abrir" {
                drop(senha);
                tela.falhar_abertura(idioma::t("documento protegido por senha").into());
                return;
            }
            tela.abrir_com(caminho.clone(), Some(senha), tentativa + 1);
        });
        // Antes da primeira tecla: enquanto se digita, a senha já está na memória da janela.
        dialogo.present(Some(&self.janela));
    }

    /// Erro na barra de status, guardado para o relato e com o botão "Relatar problema" à vista.
    fn mostrar_erro(&self, mensagem: String) {
        self.status.set_text(&mensagem);
        *self.ultimo_erro.borrow_mut() = Some(mensagem);
        self.relatar.set_visible(true);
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
    let abrir = gtk::Button::with_label(idioma::t("Abrir"));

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
    pagina_entrada.set_placeholder_text(Some(idioma::t("pág.")));
    pagina_entrada.set_input_purpose(gtk::InputPurpose::Digits);
    pagina_entrada.update_property(&[gtk::accessible::Property::Label(idioma::t("Página"))]);

    let zoom_menos = gtk::Button::from_icon_name("zoom-out-symbolic");
    let zoom_mais = gtk::Button::from_icon_name("zoom-in-symbolic");
    let zoom_rotulo = gtk::Label::new(Some("100%"));
    let ajustar = gtk::Button::from_icon_name("zoom-fit-best-symbolic");

    let painel_botao = gtk::Button::from_icon_name("sidebar-show-symbolic");

    let menu = gtk::gio::Menu::new();
    let secao_doc = gtk::gio::Menu::new();
    secao_doc.append(
        Some(idioma::t("Apresentar em tela cheia (F5)")),
        Some("app.apresentar"),
    );
    secao_doc.append(Some(idioma::t("Imprimir… (Ctrl+P)")), Some("app.imprimir"));
    secao_doc.append(
        Some(idioma::t("Copiar seleção (Ctrl+C)")),
        Some("app.copiar"),
    );
    menu.append_section(None, &secao_doc);
    #[cfg(target_os = "linux")]
    menu.append_section(None, &menu_leitura());
    let menu_tema = gtk::gio::Menu::new();
    for t in tema::Tema::TODOS {
        menu_tema.append(Some(t.nome()), Some(&format!("app.tema::{}", t.id())));
    }
    let menu_visao = gtk::gio::Menu::new();
    for v in cores::Visao::TODAS {
        menu_visao.append(Some(v.nome()), Some(&format!("app.visao::{}", v.id())));
    }
    // Idioma: "automático" e cada idioma escrito nele mesmo, para quem não lê o atual.
    let menu_idioma = gtk::gio::Menu::new();
    menu_idioma.append(
        Some(idioma::t("Automático (do sistema)")),
        Some("app.idioma::auto"),
    );
    for i in idioma::Idioma::TODOS {
        menu_idioma.append(
            Some(i.nome_nativo()),
            Some(&format!("app.idioma::{}", i.id())),
        );
    }
    let secao_aparencia = gtk::gio::Menu::new();
    secao_aparencia.append_submenu(Some(idioma::t("Tema")), &menu_tema);
    secao_aparencia.append_submenu(Some(idioma::t("Ajuste de visão (página)")), &menu_visao);
    secao_aparencia.append_submenu(Some(idioma::t("Idioma")), &menu_idioma);
    secao_aparencia.append(
        Some(idioma::t("Dicas ao passar o mouse")),
        Some("app.dicas"),
    );
    menu.append_section(None, &secao_aparencia);
    // Botão próprio na barra: as mesmas escolhas, à vista, sem submenu.
    let menu_aparencia = gtk::gio::Menu::new();
    menu_aparencia.append_section(Some(idioma::t("Tema")), &menu_tema);
    menu_aparencia.append_section(
        Some(idioma::t("Ajuste de visão (só a página na tela)")),
        &menu_visao,
    );
    menu_aparencia.append_section(Some(idioma::t("Idioma")), &menu_idioma);
    let aparencia_botao = gtk::MenuButton::new();
    aparencia_botao.set_icon_name("preferences-desktop-appearance-symbolic");
    aparencia_botao.set_menu_model(Some(&menu_aparencia));
    aparencia_botao.set_tooltip_text(Some(idioma::t("Aparência: tema, ajuste de visão e idioma")));
    aparencia_botao.update_property(&[gtk::accessible::Property::Label(idioma::t("Aparência"))]);
    let imprimir_botao = gtk::Button::from_icon_name("document-print-symbolic");
    imprimir_botao.set_action_name(Some("app.imprimir"));
    imprimir_botao.set_tooltip_text(Some(idioma::t("Imprimir (Ctrl+P)")));
    imprimir_botao.update_property(&[gtk::accessible::Property::Label(idioma::t("Imprimir"))]);
    let apresentar_botao = gtk::Button::from_icon_name("view-fullscreen-symbolic");
    apresentar_botao.set_action_name(Some("app.apresentar"));
    apresentar_botao.set_tooltip_text(Some(idioma::t("Apresentar em tela cheia (F5)")));
    apresentar_botao.update_property(&[gtk::accessible::Property::Label(idioma::t("Apresentar"))]);
    let secao_ajuda = gtk::gio::Menu::new();
    secao_ajuda.append(Some(idioma::t("Atalhos")), Some("app.atalhos"));
    secao_ajuda.append(Some(idioma::t("Relatar problema")), Some("app.relatar"));
    secao_ajuda.append(Some(idioma::t("Sobre")), Some("app.sobre"));
    menu.append_section(None, &secao_ajuda);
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
    cabecalho.pack_end(&aparencia_botao);
    cabecalho.pack_end(&imprimir_botao);
    cabecalho.pack_end(&apresentar_botao);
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
    busca_entrada.set_placeholder_text(Some(idioma::t("Buscar no PDF…")));
    busca_entrada.set_primary_icon_name(Some("system-search-symbolic"));
    busca_entrada.set_secondary_icon_name(Some("edit-clear-symbolic"));
    busca_entrada.update_property(&[gtk::accessible::Property::Label(idioma::t(
        "Buscar no documento",
    ))]);

    let busca_resumo = gtk::Label::new(Some(idioma::t("Digite para buscar")));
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
    let botao_ctx_copiar = gtk::Button::with_label(idioma::t("Copiar (Ctrl+C)"));
    botao_ctx_copiar.add_css_class("flat");
    let botao_ctx_ler = gtk::Button::with_label(idioma::t("Ler em voz alta (Ctrl+Shift+U)"));
    botao_ctx_ler.add_css_class("flat");
    let botao_ctx_limpar = gtk::Button::with_label(idioma::t("Limpar seleção (Esc)"));
    botao_ctx_limpar.add_css_class("flat");
    let menu_contexto = gtk::Box::new(gtk::Orientation::Vertical, 2);
    menu_contexto.add_css_class("osd");
    menu_contexto.add_css_class("menu-contexto");
    menu_contexto.set_halign(gtk::Align::Start);
    menu_contexto.set_valign(gtk::Align::Start);
    menu_contexto.set_visible(false);
    menu_contexto.append(&botao_ctx_copiar);
    menu_contexto.append(&botao_ctx_ler);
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
    let relatar = gtk::Button::with_label(idioma::t("Relatar problema"));
    relatar.add_css_class("flat");
    relatar.set_visible(false);
    relatar.set_action_name(Some("app.relatar"));
    barra.append(&relatar);

    let abrir_vazio = gtk::Button::with_label(idioma::t("Abrir PDF"));
    abrir_vazio.add_css_class("pill");
    abrir_vazio.set_halign(gtk::Align::Center);
    abrir_vazio.add_css_class("suggested-action");
    let vazio = adw::StatusPage::builder()
        .icon_name("x-office-document-symbolic")
        .title(idioma::t("Nenhum documento aberto"))
        .description(idioma::t(
            "Abra um PDF para começar. O renderizador roda isolado e recebe apenas o descritor \
             do arquivo.",
        ))
        .child(&abrir_vazio)
        .build();

    let pilha = gtk::Stack::new();
    pilha.set_transition_type(gtk::StackTransitionType::Crossfade);
    pilha.add_named(&vazio, Some("vazio"));
    pilha.add_named(&conteudo, Some("leitor"));
    pilha.set_visible_child_name("vazio");

    let corpo = adw::ToolbarView::new();
    corpo.add_top_bar(&cabecalho);
    // Instalação alterável por outros programas ou proteção que não ligou: aviso permanente, sem
    // botão para dispensar.
    for texto in instalacao::avisos() {
        let aviso_instalacao = adw::Banner::new(texto);
        aviso_instalacao.add_css_class("cps-aviso-instalacao");
        let css = gtk::CssProvider::new();
        // Cores de alerta do próprio libadwaita (acompanham claro e escuro), texto legível.
        css.load_from_string(
            "banner.cps-aviso-instalacao > revealer > widget { \
               background-color: var(--warning-bg-color); color: var(--warning-fg-color); }",
        );
        if let Some(display) = gtk::gdk::Display::default() {
            gtk::style_context_add_provider_for_display(
                &display,
                &css,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
        aviso_instalacao.set_revealed(true);
        corpo.add_top_bar(&aviso_instalacao);
    }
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
    let prefs = preferencias::carregar();
    let display = gtk::gdk::Display::default().expect("sem display");
    gtk::style_context_add_provider_for_display(
        &display,
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    let aparencia = tema::aplicar(&display, prefs.tema);
    let filtro = Rc::new(cores::Filtro::novo(aparencia.pagina(), prefs.visao));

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
        relatar,
        ultimo_erro: RefCell::new(None),
        aparencia: aparencia.clone(),
        visao: Cell::new(prefs.visao),
        filtro: RefCell::new(filtro),
        caminho: RefCell::new(None),
        anterior,
        proxima,
        modo_arrastar: modo_arrastar.clone(),
        aviso,
        aviso_detalhe: RefCell::new(String::new()),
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
        selecao_respondida: Cell::new(false),
        ler_ao_chegar: Cell::new(false),
        voz: voz::Voz::nova(),
        lendo: Cell::new(false),
        #[cfg(target_os = "linux")]
        aviso_leitura: RefCell::new(None),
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
        abertura: Cell::new(0),
        dialogo_senha: RefCell::new(None),
        abrindo: Cell::new(false),
        proximo_id: Cell::new(0),
    });

    let t = tela.clone();
    abrir.connect_clicked(move |_| escolher_arquivo(&t));
    let t = tela.clone();
    abrir_vazio.connect_clicked(move |_| escolher_arquivo(&t));
    tela.aviso.set_button_label(Some(idioma::t("Saiba mais")));
    let t = tela.clone();
    tela.aviso
        .connect_button_clicked(move |_| t.explicar_aviso());
    let t = tela.clone();
    copiar_botao.connect_clicked(move |_| t.copiar_selecao("botao"));
    let t = tela.clone();
    modo_arrastar.connect_toggled(move |botao| {
        let c = if botao.is_active() {
            cursor::Cursor::Mao
        } else {
            cursor::Cursor::Texto
        };
        for slot in t.slots.borrow().iter() {
            cursor::aplicar(&slot.sobreposicao, c);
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
        botao_ctx_ler.connect_clicked(move |_| {
            menu.set_visible(false);
            t.ler_selecao();
        });
    }
    // Fim da leitura em voz alta (ou voz indisponível), avisado pela thread da voz.
    {
        let t = tela.clone();
        let terminou = tela.voz.terminou.clone();
        gtk::glib::spawn_future_local(async move {
            while let Ok(concluida) = terminou.recv().await {
                if !t.lendo.replace(false) && concluida {
                    continue;
                }
                #[cfg(target_os = "linux")]
                if let Some(aviso) = t.aviso_leitura.take().filter(|_| concluida) {
                    t.status
                        .set_text(&format!("{} — {aviso}", idioma::t("leitura concluída")));
                    continue;
                }
                t.status.set_text(if concluida {
                    idioma::t("leitura concluída")
                } else {
                    voz_indisponivel()
                });
            }
        });
    }
    // Linux: voz interna — escolha da voz e avisos (idioma que falta, processo parado, sem som).
    #[cfg(target_os = "linux")]
    {
        tela.voz.configurar(config_voz(&preferencias::carregar()));
        let t = tela.clone();
        let falhas = tela.voz.falhas.clone();
        gtk::glib::spawn_future_local(async move {
            while let Ok(falha) = falhas.recv().await {
                if !t.lendo.get() {
                    continue;
                }
                let msg = falha.mensagem();
                if falha.interrompe() {
                    t.lendo.set(false);
                } else {
                    t.aviso_leitura.replace(Some(msg.clone()));
                }
                t.status.set_text(&msg);
            }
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
        // Com um diálogo aberto, as teclas são dele: a captura engolia até o Esc que o fecha, e a
        // senha digitada ficava no campo.
        if t.janela.visible_dialog().is_some() {
            return gtk::glib::Propagation::Proceed;
        }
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
            gtk::gdk::Key::u | gtk::gdk::Key::U
                if ctrl && estado.contains(gtk::gdk::ModifierType::SHIFT_MASK) =>
            {
                t.ler_selecao();
                gtk::glib::Propagation::Stop
            }
            gtk::gdk::Key::Escape if !foco_no_campo && t.lendo.get() => {
                t.parar_leitura();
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
            gtk::gdk::Key::p | gtk::gdk::Key::P if ctrl => {
                t.imprimir();
                gtk::glib::Propagation::Stop
            }
            gtk::gdk::Key::F5 => {
                t.apresentar();
                gtk::glib::Propagation::Stop
            }
            _ => gtk::glib::Propagation::Proceed,
        }
    });
    tela.janela.add_controller(teclas);

    // Tema: troca pelo menu ou pelo sistema (automático) → repinta as páginas.
    let fraca = Rc::downgrade(&tela);
    tela.aparencia.ao_mudar(move || {
        if let Some(t) = fraca.upgrade() {
            t.recolorir();
        }
    });
    let acao_tema = gtk::gio::SimpleAction::new_stateful(
        "tema",
        Some(gtk::glib::VariantTy::STRING),
        &tela.aparencia.tema().id().to_variant(),
    );
    let t = tela.clone();
    acao_tema.connect_change_state(move |acao, estado| {
        let Some(novo) = estado
            .and_then(|v| v.get::<String>())
            .and_then(|id| tema::Tema::de_id(&id))
        else {
            return;
        };
        acao.set_state(&novo.id().to_variant());
        t.aparencia.definir(novo);
        t.salvar_preferencias();
    });
    app.add_action(&acao_tema);

    let acao_idioma = gtk::gio::SimpleAction::new_stateful(
        "idioma",
        Some(gtk::glib::VariantTy::STRING),
        &preferencias::carregar()
            .idioma
            .map_or("auto", idioma::Idioma::id)
            .to_variant(),
    );
    let t = tela.clone();
    acao_idioma.connect_change_state(move |acao, estado| {
        let Some(id) = estado.and_then(|v| v.get::<String>()) else {
            return;
        };
        let escolha = match id.as_str() {
            "auto" => None,
            outro => match idioma::Idioma::de_id(outro) {
                Some(i) => Some(i),
                None => return,
            },
        };
        acao.set_state(&id.to_variant());
        let mut p = preferencias::carregar();
        p.idioma = escolha;
        match preferencias::salvar(&p) {
            // Os textos já montados não mudam sozinhos: vale na próxima abertura, e o aviso vai
            // no idioma escolhido, que é o que a pessoa quer ler.
            Ok(()) => {
                let novo = idioma::resolver(escolha);
                t.status.set_text(&idioma::traduzir_em(
                    novo,
                    idioma::n_("O idioma muda quando o CountPDFSimple for aberto de novo."),
                ));
            }
            Err(e) => t.status.set_text(&idioma::tf(
                "Não foi possível guardar a preferência: {}",
                &[&e],
            )),
        }
    });
    app.add_action(&acao_idioma);
    #[cfg(target_os = "linux")]
    acoes_leitura(app, &tela);

    let acao_visao = gtk::gio::SimpleAction::new_stateful(
        "visao",
        Some(gtk::glib::VariantTy::STRING),
        &tela.visao.get().id().to_variant(),
    );
    let t = tela.clone();
    acao_visao.connect_change_state(move |acao, estado| {
        let Some(nova) = estado
            .and_then(|v| v.get::<String>())
            .and_then(|id| cores::Visao::de_id(&id))
        else {
            return;
        };
        acao.set_state(&nova.id().to_variant());
        t.visao.set(nova);
        t.recolorir();
        t.salvar_preferencias();
    });
    app.add_action(&acao_visao);

    let acao_imprimir = gtk::gio::SimpleAction::new("imprimir", None);
    let t = tela.clone();
    acao_imprimir.connect_activate(move |_, _| t.imprimir());
    app.add_action(&acao_imprimir);

    let acao_apresentar = gtk::gio::SimpleAction::new("apresentar", None);
    let t = tela.clone();
    acao_apresentar.connect_activate(move |_, _| t.apresentar());
    app.add_action(&acao_apresentar);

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
            Some(idioma::t("Atalhos")),
            Some(idioma::t(
                "Ctrl+O  abrir PDF\n\
                 Ctrl+P  imprimir\n\
                 F5  apresentar em tela cheia (na apresentação: → avança, ← volta, \
                 P pausa, + e − mudam o tempo, Esc sai)\n\
                 Ctrl+B / F9  painel lateral\n\
                 Ctrl+F  buscar texto no painel lateral\n\
                 Ctrl+C / botão direito → Copiar  copiar texto selecionado\n\
                 Ctrl+Shift+U / botão direito → Ler em voz alta  ler a seleção (de novo ou Esc para)\n\
                 arrastar com botão esquerdo  selecionar texto na página\n\
                 Shift+arrastar (ou modo mão / botão do meio)  mover documento\n\
                 Ctrl++ / Ctrl+- / Ctrl+0 / Ctrl+roda  zoom\n\
                 ↑ / ↓ / roda  rolar\n\
                 ← / →  página anterior/próxima\n\
                 PgUp / PgDn  rolar uma tela\n\
                 Home / End  primeira/última página",
            )),
        );
        dialogo.add_response("fechar", idioma::t("Fechar"));
        dialogo.set_default_response(Some("fechar"));
        dialogo.present(Some(&janela_atalhos));
    });
    app.add_action(&atalhos);

    let acao_relatar = gtk::gio::SimpleAction::new("relatar", None);
    let t = tela.clone();
    acao_relatar.connect_activate(move |_, _| crate::relatar(&t));
    app.add_action(&acao_relatar);

    let sobre = gtk::gio::SimpleAction::new("sobre", None);
    let janela_sobre = tela.janela.clone();
    sobre.connect_activate(move |_, _| {
        let descricao = idioma::t(
            "Leitor de PDF com o desenho das páginas feito num processo isolado, sem acesso \
             à rede nem aos seus arquivos.",
        );
        let pai = janela_sobre.clone();
        // Sobre mostra a doação (Pix); licença e créditos ficam no diálogo padrão.
        doacao::sobre(&janela_sobre, ID_APP, descricao, move || {
            adw::AboutDialog::builder()
                .application_name("CountPDFSimple")
                .application_icon(ID_APP)
                .developer_name("error")
                .version(env!("CARGO_PKG_VERSION"))
                .comments(descricao)
                .build()
                .present(Some(&pai));
        });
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
    // Primeira abertura: o pedido de doação aparece uma vez; depois, só em Sobre.
    {
        let mut p = preferencias::carregar();
        let desligado = std::env::var("CPS_SEM_DOACAO").ok();
        if doacao::mostrar_na_abertura(p.doacao_vista, desligado.as_deref()) {
            doacao::mostrar(&tela.janela);
            p.doacao_vista = true;
            let _ = preferencias::salvar(&p);
        }
    }
    tela
}

fn escolher_arquivo(tela: &Rc<Tela>) {
    let dialogo = gtk::FileDialog::new();
    dialogo.set_title(idioma::t("Abrir PDF"));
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

/// "Relatar problema": junta o diagnóstico (o teste do confinamento roda fora da thread da
/// interface), mostra o texto exato que vai sair e, se o usuário quiser, abre no navegador a
/// issue já preenchida. O leitor continua sem rede: quem envia é o usuário, no GitHub.
fn relatar(tela: &Rc<Tela>) {
    let modo = if adw::StyleManager::default().is_dark() {
        "escuro"
    } else {
        "claro"
    };
    let tema_nome = format!(
        "{} ({}), visão {}",
        tela.aparencia.tema().id(),
        if tema::fluent() {
            "Fluent"
        } else {
            "libadwaita"
        },
        tela.visao.get().id()
    );
    let mut dados = relato::Dados {
        versao: env!("CARGO_PKG_VERSION").into(),
        sistema: gtk::glib::os_info("PRETTY_NAME")
            .map(|s| s.to_string())
            .unwrap_or_else(|| std::env::consts::OS.to_string()),
        arquitetura: std::env::consts::ARCH.into(),
        gtk: format!(
            "{}.{}.{}",
            gtk::major_version(),
            gtk::minor_version(),
            gtk::micro_version()
        ),
        adwaita: format!(
            "{}.{}.{}",
            adw::major_version(),
            adw::minor_version(),
            adw::micro_version()
        ),
        tema: format!("{tema_nome}, {modo}"),
        escala: tela.janela.surface().map(|s| s.scale()),
        confinamento: String::new(),
        instalacao: instalacao::para_relato(),
        ultimo_erro: tela.ultimo_erro.borrow().clone(),
        eventos: telemetria::eventos_recentes(relato::MAX_EVENTOS),
        usuario: std::env::var("USERNAME")
            .or_else(|_| std::env::var("USER"))
            .ok(),
        computador: std::env::var("COMPUTERNAME")
            .or_else(|_| std::env::var("HOSTNAME"))
            .ok(),
    };
    tela.relatar.set_sensitive(false);
    tela.status
        .set_text(idioma::t("preparando o relato (testando o renderizador)…"));
    let (tx, rx) = async_channel::bounded(1);
    std::thread::spawn(move || {
        let resultado = match caminho_renderizador() {
            Ok(bin) => plataforma::testar_confinamento(&bin, Duration::from_secs(5)),
            Err(e) => format!("renderizador não encontrado: {e}"),
        };
        let _ = tx.send_blocking(resultado);
    });
    let tela = tela.clone();
    gtk::glib::spawn_future_local(async move {
        dados.confinamento = rx
            .recv()
            .await
            .unwrap_or_else(|_| "teste interrompido".into());
        tela.relatar.set_sensitive(true);
        let erro = tela.ultimo_erro.borrow().clone().unwrap_or_default();
        tela.status.set_text(&erro);
        mostrar_relato(&tela, &dados);
    });
}

fn mostrar_relato(tela: &Rc<Tela>, dados: &relato::Dados) {
    let (corpo, endereco) = relato::preparar(dados);
    let texto = gtk::TextView::new();
    texto.set_editable(false);
    texto.set_monospace(true);
    texto.set_wrap_mode(gtk::WrapMode::WordChar);
    texto.buffer().set_text(&corpo);
    let rolagem = gtk::ScrolledWindow::builder()
        .min_content_height(280)
        .min_content_width(560)
        .child(&texto)
        .build();
    let dialogo = adw::AlertDialog::new(
        Some(idioma::t("Relatar problema")),
        Some(idioma::t(
            "Este texto vai para uma issue pública no GitHub. Ele não leva conteúdo, nome nem \
             caminho do documento. Confira abaixo; no GitHub, basta clicar em \"Create\".",
        )),
    );
    dialogo.set_extra_child(Some(&rolagem));
    dialogo.add_response("cancelar", idioma::t("Cancelar"));
    dialogo.add_response("copiar", idioma::t("Copiar texto"));
    dialogo.add_response("github", idioma::t("Abrir no GitHub"));
    dialogo.set_response_appearance("github", adw::ResponseAppearance::Suggested);
    dialogo.set_default_response(Some("github"));
    dialogo.set_close_response("cancelar");
    let janela = tela.janela.clone();
    let status = tela.status.clone();
    dialogo.connect_response(None, move |_, resposta| match resposta {
        "github" => {
            let status = status.clone();
            gtk::UriLauncher::new(&endereco).launch(
                Some(&janela),
                gtk::gio::Cancellable::NONE,
                move |resultado| {
                    if let Err(e) = resultado {
                        status.set_text(&idioma::tf(
                            "não abriu o navegador ({}); use \"Copiar texto\" no relato",
                            &[&e],
                        ));
                    }
                },
            );
        }
        "copiar" => janela.clipboard().set_text(&corpo),
        _ => {}
    });
    dialogo.present(Some(&tela.janela));
}

thread_local! {
    /// Uma única janela por processo; `HANDLES_OPEN` reaproveita esta instância.
    static TELA: RefCell<Option<Rc<Tela>>> = const { RefCell::new(None) };
}

thread_local! {
    /// O que a sessão anterior deixou registrado, se terminou mal (ver `falha`).
    static FALHA_ANTERIOR: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn garantir_tela(app: &adw::Application, sombra: &telemetria::Telemetria) -> Rc<Tela> {
    TELA.with(|slot| {
        if let Some(tela) = slot.borrow().as_ref() {
            return tela.clone();
        }
        let tela = montar(app, sombra.clone());
        *slot.borrow_mut() = Some(tela.clone());
        if let Some(f) = FALHA_ANTERIOR.with(|f| f.borrow_mut().take()) {
            tela.mostrar_erro(idioma::tf(
                "O CountPDFSimple fechou inesperadamente da última vez ({}). Se quiser, use \
                 Relatar problema.",
                &[&f],
            ));
        }
        tela
    })
}

/// Campo dos dois diálogos de senha.
fn campo_de_senha() -> gtk::PasswordEntry {
    let campo = gtk::PasswordEntry::new();
    campo.set_show_peek_icon(true);
    campo.set_activates_default(true);
    campo.set_property("placeholder-text", idioma::t("Senha"));
    campo.update_property(&[gtk::accessible::Property::Label(idioma::t(
        "Senha do documento",
    ))]);
    // O histórico do desfazer guardaria o texto fora da memória segura do GTK.
    campo.set_enable_undo(false);
    // Reserva o buffer inteiro já aqui: crescendo durante a digitação, ele mudaria de lugar.
    sobrescrever_campo(&campo);
    campo
}

/// Segue zerando até o diálogo fechado ser destruído. Com a senha à mostra (o olho do campo), o GTK
/// a copia para o desenho do texto e a manda ao compositor Wayland, que a repassa ao teclado
/// virtual ou método de entrada (EP-CPS-68). Essa mensagem fica nos buffers circulares da conexão,
/// que vivem enquanto o leitor estiver aberto: cada `sync` põe 12 bytes na saída e recebe 24.
#[cfg(target_os = "linux")]
fn soltar_depois(zerando: Option<liberacao::Zerando>) {
    /// Tamanho de cada buffer da `libwayland` (`WL_BUFFER_DEFAULT_SIZE_POT`).
    const BUFFER: usize = 4096;
    gtk::glib::timeout_add_local_once(Duration::from_secs(1), move || {
        if let Some(tela) = gtk::gdk::Display::default() {
            for _ in 0..=BUFFER / 12 {
                tela.sync();
            }
        }
        drop(zerando);
    });
}

/// Apaga o texto do campo e o que ele já teve.
///
/// `set_text("")` sozinho só zera o primeiro byte: o `GtkPasswordEntryBuffer` não limpa o que fica
/// depois do terminador (o `GtkEntryBuffer` comum limpa), e a senha seguiria inteira na memória
/// enquanto o campo existisse (EP-CPS-67). O buffer dobra a partir de 16 bytes e nunca encolhe:
/// este enchimento ocupa os 2 KiB que comportam a maior senha aceita.
fn sobrescrever_campo(campo: &gtk::PasswordEntry) {
    const OCUPA: usize = 2 * protocolo::MAX_SENHA - 1;
    campo.set_text(&"*".repeat(OCUPA));
    campo.set_text("");
}

/// Copia a senha do campo direto para uma [`protocolo::Senha`].
///
/// `EditableExt::text()` faria uma cópia intermediária (um `GString` liberado sem zerar); aqui
/// o texto é lido no buffer do próprio campo e copiado uma vez, para o tipo que zera no `Drop`.
fn senha_do_campo(campo: &gtk::PasswordEntry) -> protocolo::Senha {
    use gtk::glib::translate::ToGlibPtr;
    let editavel: &gtk::Editable = campo.upcast_ref();
    // SAFETY: `gtk_editable_get_text` devolve um ponteiro para o texto interno do campo, uma
    // string C UTF-8 válida enquanto o texto não muda; ele é copiado antes de qualquer mudança.
    let texto = unsafe {
        let ptr = gtk::ffi::gtk_editable_get_text(editavel.to_glib_none().0);
        if ptr.is_null() {
            return protocolo::Senha::nova(String::new());
        }
        std::ffi::CStr::from_ptr(ptr)
    };
    let bytes = texto.to_bytes();
    let mut s = String::with_capacity(bytes.len());
    s.push_str(std::str::from_utf8(bytes).unwrap_or_default());
    protocolo::Senha::nova(s)
}

/// Caracteres do documento mostrados na barra de status ao selecionar texto.
const MAX_PREVIA: usize = 48;
/// Acentos combinantes seguidos que a prévia aceita sobre uma mesma letra.
const MAX_COMBINANTES: usize = 3;

/// Prévia do texto do documento para mostrar na janela (que não é confinada e desenha com
/// Pango/HarfBuzz): só os primeiros caracteres, quebras de linha viram espaço, sem caracteres de
/// controle nem de formatação (direção bidi, largura zero, que podem disfarçar o que se lê) e
/// com no máximo `MAX_COMBINANTES` acentos combinantes seguidos (texto "zalgo" faz o shaping
/// trabalhar muito por caractere). O texto copiado continua inteiro: isto vale só para a tela.
fn previa_segura(texto: &str, max: usize) -> String {
    let combinante = |c: char| matches!(c as u32, 0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F);
    let formatacao = |c: char| matches!(c as u32, 0x200B | 0x200E..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0xFEFF | 0xFFF9..=0xFFFB);
    let mut saida = String::new();
    let (mut n, mut seguidos) = (0, 0);
    for c in texto.chars() {
        if n >= max {
            saida.push('…');
            break;
        }
        let c = if c == '\n' || c == '\r' || c == '\t' {
            ' '
        } else {
            c
        };
        if c.is_control() || formatacao(c) {
            continue;
        }
        if combinante(c) {
            seguidos += 1;
            if seguidos > MAX_COMBINANTES {
                continue;
            }
        } else {
            seguidos = 0;
        }
        saida.push(c);
        n += 1;
    }
    saida
}

/// CSS com a lista de fontes da interface (`Idioma::fontes_windows`). Tamanho e peso continuam
/// os do tema.
#[cfg_attr(not(windows), allow(dead_code))]
fn css_dos_alfabetos(lista: &str) -> String {
    let familias = lista
        .split(',')
        .map(str::trim)
        .filter(|f| !f.is_empty())
        .map(|f| format!("\"{f}\""))
        .collect::<Vec<_>>()
        .join(", ");
    format!("window, popover, tooltip {{ font-family: {familias}; }}")
}

/// Faz o GTK, o GLib e o libadwaita usarem as traduções deles no mesmo idioma (botões dos
/// diálogos, direção da direita para a esquerda no árabe). Chamar antes de qualquer thread.
fn definir_idioma_do_gtk(lingua: idioma::Idioma) {
    // SAFETY: começo do `main`, nenhuma outra thread existe e nada lê o ambiente ao mesmo tempo.
    unsafe {
        // No Windows o GLib lê LC_ALL, LC_MESSAGES e LANG, nessa ordem.
        #[cfg(windows)]
        {
            std::env::remove_var("LC_ALL");
            std::env::remove_var("LC_MESSAGES");
            std::env::set_var("LANG", lingua.lang_posix());
        }
        // No Linux trocar LANG pode cair num locale que o sistema não tem (e o GTK voltaria ao
        // C); LANGUAGE só muda as traduções do gettext.
        #[cfg(not(windows))]
        std::env::set_var(
            "LANGUAGE",
            lingua.lang_posix().split('.').next().unwrap_or("en"),
        );
    }
}

/// Numa sessão Wayland a GUI não deve falar com o Xwayland: seria uma superfície a mais (cliente
/// X11 pode observar outros clientes X11). O GTK já escolhe Wayland, mas o ICD Vulkan da NVIDIA
/// (`libGLX_nvidia`, referenciado no `nvidia_icd.json`) abre conexão X11 sozinho se achar `DISPLAY`.
/// Sem `DISPLAY` o renderizador Vulkan do GTK continua funcionando (medido: `GskVulkanRenderer`
/// em `GdkWaylandToplevel`, sem socket X11). `CPS_PERMITIR_X11=1` desliga, para diagnóstico.
#[cfg(target_os = "linux")]
fn isolar_do_x11(
    wayland_display: Option<&std::ffi::OsStr>,
    permitir_x11: Option<&std::ffi::OsStr>,
) -> bool {
    let em_wayland = wayland_display.is_some_and(|valor| !valor.is_empty());
    let liberado = permitir_x11.is_some_and(|valor| valor == "1");
    em_wayland && !liberado
}

fn main() {
    // Antes de tudo (e de qualquer thread): DLL em tempo de execução só da pasta do programa ou do
    // System32, e nenhuma variável do usuário mudando de onde o GTK carrega módulos.
    #[cfg(windows)]
    let falha_dll = confinamento::instalacao::restringir_busca_de_dll().err();
    // Fecha a memória do leitor aos outros programas da conta e barra DLL injetada por gancho.
    #[cfg(windows)]
    for falha in confinamento::blindagem::blindar_processo_atual() {
        eprintln!("cps: proteção indisponível neste Windows: {falha}");
        instalacao::anotar_falha(falha);
    }
    #[cfg(windows)]
    instalacao::limpar_ambiente();
    #[cfg(windows)]
    instalacao::definir_estado(match falha_dll {
        Some(_) => instalacao::Estado::DllSemRestricao,
        None => instalacao::conferir(),
    });

    // Isolamento do X11 (EP-CPS-62): primeira coisa no Linux, antes de qualquer thread.
    #[cfg(target_os = "linux")]
    if isolar_do_x11(
        std::env::var_os("WAYLAND_DISPLAY").as_deref(),
        std::env::var_os("CPS_PERMITIR_X11").as_deref(),
    ) {
        // SAFETY: começo do processo, antes de a telemetria ou o GTK lerem o ambiente.
        unsafe {
            std::env::remove_var("DISPLAY");
            std::env::remove_var("XAUTHORITY");
            std::env::set_var("GDK_BACKEND", "wayland");
        }
    }

    // Idioma: a escolha do usuário ou o do sistema; sem tradução, inglês.
    let lingua = idioma::resolver(preferencias::carregar().idioma);
    idioma::ativar(lingua);
    definir_idioma_do_gtk(lingua);

    falha::instalar_gancho();
    falha::instalar_registro_glib();
    #[cfg(windows)]
    falha::instalar_filtro_nativo();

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
    // Só a instância principal passa por `startup` (uma segunda repassa o arquivo e sai): é ela
    // que confere e marca a sessão.
    let principal = Rc::new(Cell::new(false));
    let p = principal.clone();
    app.connect_startup(move |_| {
        gtk::Window::set_default_icon_name(ID_APP);
        #[cfg(windows)]
        if let Some(tela) = gtk::gdk::Display::default() {
            // Folha de estilo com prioridade de usuário: o `gtk-font-name` não basta, a do
            // libadwaita passa por cima dele.
            let estilo = gtk::CssProvider::new();
            estilo.load_from_string(&css_dos_alfabetos(lingua.fontes_windows()));
            gtk::style_context_add_provider_for_display(
                &tela,
                &estilo,
                gtk::STYLE_PROVIDER_PRIORITY_USER,
            );
        }
        p.set(true);
        if let Some(pasta) = falha::pasta() {
            let anterior = falha::recuperar_em(&pasta);
            FALHA_ANTERIOR.with(|f| *f.borrow_mut() = anterior);
            falha::marcar_sessao_em(&pasta);
        }
    });

    let sombra_ativar = sombra.clone();
    app.connect_activate(move |app| {
        let tela = garantir_tela(app, &sombra_ativar);
        tela.janela.present();
        aquecer_renderizador();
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

    // No Linux a voz é outro processo (speech-dispatcher) e seguiria lendo depois do fim.
    #[cfg(target_os = "linux")]
    TELA.with(|t| {
        if let Some(tela) = t.borrow().as_ref() {
            tela.voz.encerrar();
        }
    });

    if principal.get()
        && let Some(pasta) = falha::pasta()
    {
        falha::encerrar_sessao_em(&pasta);
    }
    sombra_fim.encerrar(telemetria::Evento::SessaoEncerrada);
}

#[cfg(test)]
mod tests {
    #[cfg(target_os = "linux")]
    #[test]
    fn sessao_wayland_isola_do_x11_salvo_liberacao_explicita() {
        use super::isolar_do_x11;
        let os = |s: &'static str| Some(std::ffi::OsStr::new(s));
        assert!(isolar_do_x11(os("wayland-1"), None));
        assert!(isolar_do_x11(os("wayland-1"), os("0")));
        assert!(isolar_do_x11(os("wayland-1"), os("")));
        assert!(!isolar_do_x11(os("wayland-1"), os("1")));
        // Sessão X11 pura: sem Wayland não há o que isolar; o app tem de abrir no X11.
        assert!(!isolar_do_x11(None, None));
        assert!(!isolar_do_x11(os(""), None));
    }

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
    fn previa_corta_e_tira_disfarces() {
        // Curta: inteira, com quebra de linha virando espaço.
        assert_eq!(previa_segura("linha 1\nlinha 2", 48), "linha 1 linha 2");
        // Longa: cortada com reticências.
        let p = previa_segura(&"a".repeat(100), 48);
        assert_eq!(p.chars().count(), 49);
        assert!(p.ends_with('…'));
        // Controle de direção (bidi) e largura zero saem: o texto não se disfarça.
        assert_eq!(
            previa_segura("abc\u{202E}fed\u{200B}\u{2066}x", 48),
            "abcfedx"
        );
        assert_eq!(previa_segura("a\u{0007}b\u{001B}[31m", 48), "ab[31m");
        // "Zalgo": no máximo três acentos combinantes por letra.
        let z = previa_segura(&format!("e{}", "\u{0301}".repeat(50)), 48);
        assert_eq!(z.chars().count(), 4);
        // Acentos normais e outros alfabetos ficam.
        assert_eq!(previa_segura("ação é 页面 हिन्दी", 48), "ação é 页面 हिन्दी");
    }

    #[test]
    fn css_traz_todos_os_alfabetos_na_ordem_do_idioma() {
        let h = css_dos_alfabetos(idioma::Idioma::Hi.fontes_windows());
        assert!(
            h.starts_with("window, popover, tooltip { font-family: \"Segoe UI\", \"Nirmala UI\""),
            "{h}"
        );
        for f in ["Microsoft YaHei UI", "Yu Gothic UI", "Malgun Gothic"] {
            assert!(h.contains(&format!("\"{f}\"")), "{h}");
        }
        // No chinês, a fonte chinesa vem antes da Segoe UI (que puxaria a japonesa).
        let z = css_dos_alfabetos(idioma::Idioma::ZhHans.fontes_windows());
        assert!(
            z.find("YaHei").unwrap() < z.find("Segoe UI").unwrap(),
            "{z}"
        );
        assert!(
            z.find("YaHei").unwrap() < z.find("Yu Gothic").unwrap(),
            "{z}"
        );
        // Folha de estilo válida para o GTK.
        assert!(
            z.ends_with("; }") && z.matches('"').count().is_multiple_of(2),
            "{z}"
        );
    }

    #[cfg(windows)]
    #[test]
    fn ambiente_do_renderizador_windows_so_tem_a_allowlist() {
        let origem = [
            ("SYSTEMROOT", "C:\\Windows"),
            ("Path", "C:\\Windows\\system32"),
            ("USERPROFILE", "C:\\Users\\x"),
            ("FONTCONFIG_FILE", "C:\\x\\fonts.conf"),
            ("GTK_MODULES", "mal"),
            ("GITHUB_TOKEN", "segredo"),
        ]
        .map(|(k, v)| (k.into(), v.into()));
        let mut nomes: Vec<String> = plataforma::ambiente_renderizador(origem)
            .into_iter()
            .map(|(k, _)| k.into_string().unwrap())
            .collect();
        nomes.sort();
        assert_eq!(nomes, ["Path", "SYSTEMROOT"]);
    }

    #[cfg(target_os = "linux")]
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
        let mut nomes: Vec<String> = plataforma::ambiente_renderizador(origem)
            .into_iter()
            .map(|(k, _)| k.into_string().unwrap())
            .collect();
        nomes.sort();
        assert_eq!(nomes, ["HOME", "LANG"]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn processo_do_renderizador_nasce_com_ambiente_limpo() {
        // Prova no processo real (não só na lista): o mesmo comando, executando `env`.
        let origem = [
            ("HOME", "/home/x"),
            ("SSH_AUTH_SOCK", "/run/user/1000/ssh"),
            ("GITHUB_TOKEN", "segredo"),
        ]
        .map(|(k, v)| (k.into(), v.into()));
        let mut cmd = plataforma::comando_renderizador(Path::new("/usr/bin/env"), origem);
        cmd.stdout(std::process::Stdio::piped());
        let saida = cmd.output().expect("executar env");
        let mut linhas: Vec<String> = String::from_utf8(saida.stdout)
            .unwrap()
            .lines()
            .map(str::to_string)
            .collect();
        linhas.sort();
        assert_eq!(linhas, ["HOME=/home/x", "PWD=/"]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn candidatos_do_renderizador_em_ordem() {
        let exe = Path::new("/usr/bin/cps");
        let home = Path::new("/home/ana");
        let lista = candidatos_renderizador(exe, None, Some(home));
        assert_eq!(
            lista,
            [
                PathBuf::from("/usr/bin/cps-render"),
                PathBuf::from("/usr/libexec/countpdfsimple/cps-render"),
                PathBuf::from("/home/ana/.local/libexec/countpdfsimple/cps-render"),
                PathBuf::from("/usr/local/libexec/countpdfsimple/cps-render"),
            ]
        );

        // Pacote binário extraído numa pasta qualquer: acha o renderizador no prefixo relativo.
        let extraido = candidatos_renderizador(
            Path::new("/home/ana/Downloads/countpdfsimple-0.2.0/bin/cps"),
            Some(Path::new("/usr/local/libexec/countpdfsimple")),
            None,
        );
        assert_eq!(
            extraido[1],
            PathBuf::from(
                "/home/ana/Downloads/countpdfsimple-0.2.0/libexec/countpdfsimple/cps-render"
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

    #[cfg(target_os = "linux")]
    #[test]
    fn libexec_de_pacote_vem_antes_do_usuario() {
        let home = Path::new("/home/ana");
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
                PathBuf::from("/home/ana/.local/libexec/countpdfsimple/cps-render"),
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

    #[cfg(target_os = "linux")]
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
