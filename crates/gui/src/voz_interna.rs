//! Voz própria do Linux (camada 2): o `cps-voz` confinado sintetiza, a interface toca.
//!
//! Usada quando o speech-dispatcher não responde, quando a preferência "usar sempre a voz
//! interna" está ligada e sempre no Flatpak (lá o texto do PDF não sai do sandbox).
//! Plano: `docs/opencode/plano-voz-camada2.md`.
//!
//! - A thread da voz ([`crate::voz`]) corta o texto em trechos, escolhe o idioma de cada um pela
//!   escrita e pede ao `cps-voz` um trecho por vez, no máximo [`ADIANTADOS`] à frente do que
//!   está tocando (cada trecho tem até ~3 MiB de áudio).
//! - O [`Tocador`] vive na thread da interface: confere nada além do que já veio conferido
//!   (`voz::audio`), põe o WAV num memfd selado e toca com `GtkMediaFile` pelo caminho
//!   `/proc/self/fd/N`. Nunca por `GInputStream`: no GTK 4.14 isso aborta o processo (fase 0).
//! - Cada leitura tem uma geração; parar ou ler outra coisa troca a geração e tudo da anterior
//!   é descartado, na thread e no tocador.
//! - Idiomas baixados à parte (`.cpsvoz`) ficam em [`pasta_pacotes`]; a thread da voz junta a
//!   base com os pacotes conferidos ([`com_pacotes`], `voz::instalacao::montar`) antes de
//!   iniciar o `cps-voz`.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::os::fd::{AsRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use gtk::prelude::*;
use gtk4 as gtk;
use voz::cliente::{Cliente, ErroVoz};
use voz::protocolo::{CodigoErro, Idioma as VozIdioma, MAX_TEXTO};

use crate::idioma;

/// Trechos já sintetizados à espera de tocar, no máximo.
pub const ADIANTADOS: usize = 3;
/// Prazo de uma resposta do `cps-voz` (a fase 0 mediu ~55 ms para 1 KiB).
const PRAZO: Duration = Duration::from_secs(10);

/// Como ler, decidido pela interface (preferências e ambiente).
#[derive(Clone, Debug)]
pub struct Config {
    /// Pular o speech-dispatcher mesmo que ele exista.
    pub interna_sempre: bool,
    /// Flatpak: só a voz interna (o sandbox não fala com o speech-dispatcher).
    pub flatpak: bool,
    /// `None` = idioma de cada trecho pela escrita.
    pub idioma_fixo: Option<VozIdioma>,
    /// Idioma para escrita latina quando automático.
    pub latino: VozIdioma,
    /// Interface em japonês: ideogramas sem kana são lidos em japonês.
    pub interface_ja: bool,
    pub bin: Option<PathBuf>,
    /// A `espeak-ng-data` instalada com o leitor (base: núcleo, pt e en).
    pub dados: Option<PathBuf>,
    /// Onde o usuário põe os pacotes de idioma e onde a montagem fica.
    pub pacotes: Option<PathBuf>,
    pub cache: Option<PathBuf>,
}

impl Config {
    pub fn usa_sistema(&self) -> bool {
        !self.interna_sempre && !self.flatpak
    }

    fn motor(&self) -> Option<(&Path, &Path)> {
        Some((self.bin.as_deref()?, self.dados.as_deref()?))
    }
}

/// Por que a voz interna não leu (ou não leu tudo).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Falha {
    /// `cps-voz` ou a pasta da voz não foram encontrados.
    SemMotor,
    /// Falta o idioma de um trecho; a leitura segue nos outros.
    IdiomaAusente(VozIdioma),
    /// O `cps-voz` parou, demorou ou respondeu fora do protocolo.
    Parou,
    /// O GTK não conseguiu tocar (módulo de mídia ausente).
    SemSom,
}

impl Falha {
    /// Só a falta de idioma deixa a leitura continuar.
    pub fn interrompe(self) -> bool {
        !matches!(self, Falha::IdiomaAusente(_))
    }

    /// Texto da barra de status, já traduzido.
    pub fn mensagem(self) -> String {
        match self {
            Falha::SemMotor => idioma::t(
                "a voz interna não está instalada (veja Ler em voz alta no Linux, no manual)",
            )
            .to_string(),
            Falha::IdiomaAusente(i) => idioma::tf(
                "falta o idioma {} para a voz interna — trecho pulado (veja o manual)",
                &[&nome(i)],
            ),
            Falha::Parou => idioma::t("a voz interna parou").to_string(),
            Falha::SemSom => idioma::t(
                "não foi possível tocar o áudio (instale libgtk-4-media-gstreamer e gstreamer1.0-plugins-good)",
            )
            .to_string(),
        }
    }
}

/// Nome do idioma escrito nele mesmo, como no menu de idioma da interface.
pub fn nome(i: VozIdioma) -> &'static str {
    para_interface(i).nome_nativo()
}

fn para_interface(i: VozIdioma) -> idioma::Idioma {
    match i {
        VozIdioma::Pt => idioma::Idioma::PtBr,
        VozIdioma::En => idioma::Idioma::En,
        VozIdioma::Es => idioma::Idioma::Es,
        VozIdioma::Ru => idioma::Idioma::Ru,
        VozIdioma::Zh => idioma::Idioma::ZhHans,
        VozIdioma::Ar => idioma::Idioma::Ar,
        VozIdioma::Hi => idioma::Idioma::Hi,
        VozIdioma::Ko => idioma::Idioma::Ko,
        VozIdioma::Ja => idioma::Idioma::Ja,
    }
}

/// Da thread da voz para o tocador.
#[derive(Debug)]
pub enum Som {
    Trecho { geracao: u64, wav: Vec<u8> },
    Fim { geracao: u64 },
    Falha { geracao: u64, falha: Falha },
}

/// Estado compartilhado entre a interface e a thread da voz.
#[derive(Clone, Default)]
pub struct Compartilhado {
    /// Leitura atual; trocada pela interface a cada falar/parar.
    pub geracao: Arc<AtomicU64>,
    /// Trechos enviados ao tocador e ainda não terminados.
    pub pendentes: Arc<AtomicUsize>,
}

/// Uma leitura em andamento na thread da voz.
pub struct Leitura {
    geracao: u64,
    trechos: VecDeque<(VozIdioma, String)>,
}

impl Leitura {
    pub fn nova(texto: &str, geracao: u64, cfg: &Config) -> Leitura {
        // Idioma por frase; frases seguidas do mesmo idioma vão juntas, até caber num pedido.
        let limpo = voz::texto::limpar(texto);
        let mut trechos: VecDeque<(VozIdioma, String)> = VecDeque::new();
        for frase in voz::texto::frases(&limpo, MAX_TEXTO) {
            let i = cfg.idioma_fixo.unwrap_or_else(|| {
                voz::escrita::idioma_do_trecho(&frase, cfg.latino, cfg.interface_ja)
            });
            match trechos.back_mut() {
                Some((j, t)) if *j == i && t.len() + 1 + frase.len() <= MAX_TEXTO => {
                    t.push(' ');
                    t.push_str(&frase);
                }
                _ => trechos.push_back((i, frase)),
            }
        }
        Leitura { geracao, trechos }
    }

    #[cfg(test)]
    fn idiomas(&self) -> Vec<VozIdioma> {
        self.trechos.iter().map(|(i, _)| *i).collect()
    }
}

/// Um passo da leitura: sintetiza o próximo trecho se houver espaço na fila do tocador.
/// Devolve `false` quando a leitura acabou (terminou, foi trocada ou falhou).
pub fn passo(
    leitura: &mut Leitura,
    cliente: &mut Option<Cliente>,
    cfg: &Config,
    comp: &Compartilhado,
    som: &async_channel::Sender<Som>,
) -> bool {
    let g = leitura.geracao;
    if comp.geracao.load(Ordering::SeqCst) != g {
        return false;
    }
    if comp.pendentes.load(Ordering::SeqCst) >= ADIANTADOS {
        return true;
    }
    let Some((idioma, trecho)) = leitura.trechos.pop_front() else {
        let _ = som.send_blocking(Som::Fim { geracao: g });
        return false;
    };
    let falha = |falha| {
        let _ = som.send_blocking(Som::Falha { geracao: g, falha });
    };
    let Some((bin, dados)) = cfg.motor() else {
        falha(Falha::SemMotor);
        return false;
    };
    if cliente.is_none() {
        match Cliente::iniciar(bin, dados, PRAZO) {
            Ok(c) => *cliente = Some(c),
            Err(_) => {
                falha(Falha::SemMotor);
                return false;
            }
        }
    }
    let c = cliente.as_mut().expect("cliente iniciado acima");
    match c.falar(idioma, &trecho) {
        Ok(pcm) if pcm.is_empty() => true,
        Ok(pcm) => {
            comp.pendentes.fetch_add(1, Ordering::SeqCst);
            let wav = voz::audio::wav(&pcm);
            if som.send_blocking(Som::Trecho { geracao: g, wav }).is_err() {
                comp.pendentes.fetch_sub(1, Ordering::SeqCst);
                return false;
            }
            true
        }
        Err(ErroVoz::Recusado(CodigoErro::IdiomaAusente)) => {
            falha(Falha::IdiomaAusente(idioma));
            // não repetir o aviso a cada trecho do mesmo idioma
            leitura.trechos.retain(|(i, _)| *i != idioma);
            true
        }
        // Trecho recusado por outro motivo: pula só ele.
        Err(ErroVoz::Recusado(_)) => true,
        Err(ErroVoz::Falhou(_)) => {
            *cliente = None;
            falha(Falha::Parou);
            false
        }
    }
}

/// Toca os trechos na ordem, na thread da interface.
pub struct Tocador {
    fila: RefCell<VecDeque<Vec<u8>>>,
    /// Mídia tocando e o memfd que ela lê (vivo até ela acabar).
    atual: RefCell<Option<(gtk::MediaFile, OwnedFd)>>,
    geracao: Cell<u64>,
    fim: Cell<bool>,
    comp: Compartilhado,
    /// `true` quando a leitura acaba sozinha (o mesmo canal da camada 1 e do Windows).
    terminou: async_channel::Sender<bool>,
    falhas: async_channel::Sender<Falha>,
    eu: RefCell<Weak<Tocador>>,
}

impl Tocador {
    pub fn novo(
        comp: Compartilhado,
        som: async_channel::Receiver<Som>,
        terminou: async_channel::Sender<bool>,
        falhas: async_channel::Sender<Falha>,
    ) -> Rc<Tocador> {
        let t = Rc::new(Tocador {
            fila: RefCell::default(),
            atual: RefCell::default(),
            geracao: Cell::new(comp.geracao.load(Ordering::SeqCst)),
            fim: Cell::new(false),
            comp,
            terminou,
            falhas,
            eu: RefCell::default(),
        });
        *t.eu.borrow_mut() = Rc::downgrade(&t);
        let fraco = Rc::downgrade(&t);
        gtk::glib::spawn_future_local(async move {
            while let Ok(s) = som.recv().await {
                let Some(t) = fraco.upgrade() else { break };
                t.receber(s);
            }
        });
        t
    }

    /// Começa uma leitura nova (geração já trocada por quem chama).
    pub fn reiniciar(&self, geracao: u64) {
        self.parar();
        self.geracao.set(geracao);
        self.fim.set(false);
    }

    /// Para o que está tocando e descarta a fila.
    pub fn parar(&self) {
        let descartados = self.fila.borrow_mut().drain(..).count();
        self.liberar(descartados);
        if let Some((m, _fd)) = self.atual.borrow_mut().take() {
            m.set_playing(false);
            self.liberar(1);
        }
    }

    fn liberar(&self, n: usize) {
        if n > 0 {
            let _ = self
                .comp
                .pendentes
                .try_update(Ordering::SeqCst, Ordering::SeqCst, |p| {
                    Some(p.saturating_sub(n))
                });
        }
    }

    fn receber(&self, s: Som) {
        match s {
            Som::Trecho { geracao, wav } => {
                if geracao != self.geracao.get() {
                    self.liberar(1);
                    return;
                }
                self.fila.borrow_mut().push_back(wav);
                self.tocar_proximo();
            }
            Som::Fim { geracao } if geracao == self.geracao.get() => {
                self.fim.set(true);
                self.talvez_concluir();
            }
            Som::Falha { geracao, falha } if geracao == self.geracao.get() => {
                if falha.interrompe() {
                    self.parar();
                }
                let _ = self.falhas.try_send(falha);
            }
            _ => {}
        }
    }

    fn talvez_concluir(&self) {
        if self.fim.get() && self.atual.borrow().is_none() && self.fila.borrow().is_empty() {
            self.fim.set(false);
            let _ = self.terminou.try_send(true);
        }
    }

    fn tocar_proximo(&self) {
        if self.atual.borrow().is_some() {
            return;
        }
        let Some(wav) = self.fila.borrow_mut().pop_front() else {
            self.talvez_concluir();
            return;
        };
        let fd = match memfd_com(&wav) {
            Ok(fd) => fd,
            Err(_) => {
                self.liberar(1);
                self.falhar_som();
                return;
            }
        };
        let m = gtk::MediaFile::for_filename(format!("/proc/self/fd/{}", fd.as_raw_fd()));
        let fraco = self.eu.borrow().clone();
        m.connect_ended_notify(move |m| {
            if m.is_ended()
                && let Some(t) = fraco.upgrade()
            {
                t.acabou(m);
            }
        });
        let fraco = self.eu.borrow().clone();
        m.connect_error_notify(move |m| {
            if m.error().is_some()
                && let Some(t) = fraco.upgrade()
            {
                t.falhar_som();
            }
        });
        m.play();
        // Sem módulo de mídia o erro já vem marcado na criação, sem notificação.
        let erro = m.error().is_some();
        *self.atual.borrow_mut() = Some((m, fd));
        if erro {
            self.falhar_som();
        }
    }

    fn acabou(&self, m: &gtk::MediaFile) {
        let era_atual = self.atual.borrow().as_ref().is_some_and(|(a, _)| a == m);
        if !era_atual {
            return;
        }
        self.atual.borrow_mut().take();
        self.liberar(1);
        self.tocar_proximo();
    }

    fn falhar_som(&self) {
        if self.atual.borrow().is_none() && self.fila.borrow().is_empty() {
            return;
        }
        self.parar();
        // a leitura acabou: a thread vê a geração nova e para de sintetizar
        self.comp.geracao.fetch_add(1, Ordering::SeqCst);
        self.geracao.set(self.comp.geracao.load(Ordering::SeqCst));
        let _ = self.falhas.try_send(Falha::SemSom);
    }
}

/// WAV num memfd selado, para o GTK abrir por `/proc/self/fd/N` sem tocar no disco.
fn memfd_com(wav: &[u8]) -> std::io::Result<OwnedFd> {
    use std::os::fd::AsFd;
    let m = transporte::Memfd::criar(c"cps-voz-wav", wav.len())?;
    {
        let mut mapa = m.mapear_para_escrita()?;
        mapa.as_mut_slice()
            .ok_or_else(|| std::io::Error::other("mapeamento só de leitura"))?
            .copy_from_slice(wav);
    }
    m.selar()?;
    m.fd().as_fd().try_clone_to_owned()
}

/// Pastas onde procurar a `espeak-ng-data` da voz interna, em ordem: a do build de
/// desenvolvimento (`target/espeak-ng`), a do prefixo do próprio executável (pacotes .deb e
/// .tar.gz, Flatpak em `/app`), a de usuário e a do sistema.
pub fn candidatos_dados(exe: &Path, home: Option<&Path>) -> Vec<PathBuf> {
    const SUB: &str = "share/countpdfsimple/voz/espeak-ng-data";
    let mut v = Vec::new();
    // <target>/debug/cps → <target>/espeak-ng; <prefixo>/bin/cps → <prefixo>/share/…
    if let Some(acima) = exe.parent().and_then(Path::parent) {
        v.push(acima.join("espeak-ng/espeak-ng-data"));
        v.push(acima.join(SUB));
    }
    if let Some(h) = home {
        v.push(h.join(".local").join(SUB));
    }
    v.push(Path::new("/usr/local").join(SUB));
    v.dedup();
    v
}

/// Primeira pasta candidata que tem o núcleo do motor, como caminho absoluto canônico
/// (o `cps-voz` exige caminho absoluto e o Landlock libera exatamente esse).
pub fn localizar_dados() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let home = std::env::var_os("HOME").map(PathBuf::from);
    candidatos_dados(&exe, home.as_deref())
        .into_iter()
        .filter(|d| d.join("phontab").is_file())
        .find_map(|d| std::fs::canonicalize(d).ok())
}

/// Pasta XDG do usuário (`XDG_DATA_HOME` ou `~/.local/share`, etc.) + `CountPDFSimple/vozes`.
fn pasta_xdg(var: &str, padrao: &str) -> Option<PathBuf> {
    let base = std::env::var_os(var)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|v| !v.is_empty())
                .map(|h| PathBuf::from(h).join(padrao))
        })?;
    Some(base.join("CountPDFSimple").join("vozes"))
}

/// Onde ficam os `.cpsvoz`: `~/.local/share/CountPDFSimple/vozes` (no Flatpak, o XDG já aponta
/// para `~/.var/app/<id>/data`).
pub fn pasta_pacotes() -> Option<PathBuf> {
    pasta_xdg("XDG_DATA_HOME", ".local/share")
}

/// Onde a base e os pacotes são juntados: `~/.cache/CountPDFSimple/vozes/<chave>`.
pub fn pasta_cache() -> Option<PathBuf> {
    pasta_xdg("XDG_CACHE_HOME", ".cache")
}

/// A configuração com `dados` trocado pela pasta montada (base + pacotes válidos). Monta uma
/// vez e guarda em `montada`; sem pacote, ou se a montagem falhar, fica a base (o idioma que
/// faltar é avisado trecho a trecho, como sem pacote nenhum).
pub fn com_pacotes(c: &Config, montada: &mut Option<PathBuf>) -> Config {
    let mut c = c.clone();
    if let (Some(base), Some(pacotes), Some(cache)) = (&c.dados, &c.pacotes, &c.cache) {
        let pasta = montada.get_or_insert_with(|| {
            voz::instalacao::montar(base, pacotes, cache, &voz::manifesto::OFICIAL)
                .map(|m| m.pasta)
                .unwrap_or_else(|_| base.clone())
        });
        c.dados = Some(pasta.clone());
    }
    c
}

/// Confere e copia um pacote escolhido pelo usuário; a mensagem já vem traduzida.
pub fn instalar(origem: &Path) -> Result<VozIdioma, String> {
    let Some(pasta) = pasta_pacotes() else {
        return Err(idioma::t("não há pasta de dados do usuário (HOME)").to_string());
    };
    voz::instalacao::instalar(origem, &pasta, &voz::manifesto::OFICIAL).map_err(|r| recusa(&r))
}

/// Motivo da recusa de um pacote, para quem usa.
pub fn recusa(r: &voz::instalacao::Recusa) -> String {
    use voz::instalacao::Recusa;
    let versao = voz::manifesto::OFICIAL.versao_texto();
    match r {
        Recusa::Grande => idioma::t("arquivo grande demais para um pacote de idioma").to_string(),
        Recusa::Ilegivel(_) => idioma::t("não foi possível ler o arquivo").to_string(),
        Recusa::OutraVersao {
            idioma: i,
            versao: dele,
        } => idioma::tf(
            "o pacote {} é da versão {} da voz; este leitor usa a {} — baixe o pacote novo",
            &[&nome(*i), dele, &versao],
        ),
        Recusa::NaoConfere | Recusa::Formato(_) => idioma::tf(
            "não é um pacote de idioma da versão {} (arquivo corrompido, adulterado ou de outro programa)",
            &[&versao],
        ),
    }
}

/// Texto da janela "Vozes da leitura": voz em uso, idiomas da voz interna, pacotes recusados e
/// onde baixar.
pub fn resumo(base: Option<&Path>, pacotes: Option<&Path>, usa_sistema: bool) -> String {
    let m = &voz::manifesto::OFICIAL;
    let mut linhas = vec![
        if usa_sistema {
            idioma::t("Voz em uso: a do sistema (speech-dispatcher); sem ela, a voz interna.")
        } else {
            idioma::t("Voz em uso: só a voz interna.")
        }
        .to_string(),
        String::new(),
    ];
    let Some(base) = base else {
        linhas.push(
            idioma::t(
                "A voz interna não está instalada (veja Ler em voz alta no Linux, no manual).",
            )
            .to_string(),
        );
        return linhas.join("\n");
    };
    let inv = pacotes
        .map(|p| voz::instalacao::inventario(p, m))
        .unwrap_or_default();
    let tem = |i: VozIdioma| base.join(i.dicionario()).is_file() || inv.idiomas().contains(&i);
    let lista = |v: Vec<VozIdioma>| v.into_iter().map(nome).collect::<Vec<_>>().join(", ");
    let (com, sem): (Vec<_>, Vec<_>) = VozIdioma::TODOS.into_iter().partition(|i| tem(*i));
    linhas.push(idioma::tf("Idiomas da voz interna: {}", &[&lista(com)]));
    if !sem.is_empty() {
        linhas.push(idioma::tf("Faltam (pacote à parte): {}", &[&lista(sem)]));
    }
    if !inv.recusados.is_empty() {
        linhas.push(String::new());
        linhas.push(idioma::t("Pacotes recusados:").to_string());
        for (arquivo, r) in &inv.recusados {
            linhas.push(format!("  {arquivo} — {}", recusa(r)));
        }
    }
    linhas.push(String::new());
    if let Some(p) = pacotes {
        linhas.push(idioma::tf("Pasta dos pacotes: {}", &[&p.display()]));
    }
    linhas.push(idioma::tf(
        "Pacotes da versão {} da voz: {}",
        &[
            &m.versao_texto(),
            &format!("https://github.com/{}/releases", crate::relato::REPOSITORIO),
        ],
    ));
    linhas.join("\n")
}

/// Flatpak: o próprio sandbox avisa com este arquivo.
pub fn em_flatpak() -> bool {
    Path::new("/.flatpak-info").exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Config {
        Config {
            interna_sempre: false,
            flatpak: false,
            idioma_fixo: None,
            latino: VozIdioma::Pt,
            interface_ja: false,
            bin: None,
            dados: None,
            pacotes: None,
            cache: None,
        }
    }

    #[test]
    fn leitura_divide_e_escolhe_idioma_por_trecho() {
        let texto = format!(
            "{} Привет, как дела? 你好。",
            "Frase em português. ".repeat(60)
        );
        let l = Leitura::nova(&texto, 1, &cfg());
        // 1200 bytes de português viram 2 pedidos; depois russo e chinês, cada um no seu.
        assert_eq!(
            l.idiomas(),
            [VozIdioma::Pt, VozIdioma::Pt, VozIdioma::Ru, VozIdioma::Zh]
        );
        assert!(l.trechos.iter().all(|(_, t)| t.len() <= MAX_TEXTO));
        let fixo = Leitura::nova(
            &texto,
            1,
            &Config {
                idioma_fixo: Some(VozIdioma::En),
                ..cfg()
            },
        );
        assert!(fixo.idiomas().iter().all(|i| *i == VozIdioma::En));
    }

    #[test]
    fn sem_motor_avisa_e_encerra() {
        let comp = Compartilhado::default();
        comp.geracao.store(7, Ordering::SeqCst);
        let (tx, rx) = async_channel::unbounded();
        let mut l = Leitura::nova("Olá.", 7, &cfg());
        let mut c = None;
        assert!(!passo(&mut l, &mut c, &cfg(), &comp, &tx));
        assert!(matches!(
            rx.try_recv(),
            Ok(Som::Falha {
                geracao: 7,
                falha: Falha::SemMotor
            })
        ));
    }

    #[test]
    fn geracao_trocada_ou_fila_cheia_nao_sintetizam() {
        let comp = Compartilhado::default();
        let (tx, rx) = async_channel::unbounded();
        let mut l = Leitura::nova("Olá.", 1, &cfg());
        let mut c = None;
        comp.geracao.store(2, Ordering::SeqCst);
        assert!(!passo(&mut l, &mut c, &cfg(), &comp, &tx));
        comp.geracao.store(1, Ordering::SeqCst);
        comp.pendentes.store(ADIANTADOS, Ordering::SeqCst);
        assert!(passo(&mut l, &mut c, &cfg(), &comp, &tx));
        assert!(rx.try_recv().is_err(), "nada enviado");
    }

    #[test]
    fn fim_da_leitura_e_avisado() {
        let comp = Compartilhado::default();
        let (tx, rx) = async_channel::unbounded();
        let mut l = Leitura::nova("   ", 0, &cfg());
        let mut c = None;
        assert!(!passo(&mut l, &mut c, &cfg(), &comp, &tx));
        assert!(matches!(rx.try_recv(), Ok(Som::Fim { geracao: 0 })));
    }

    #[test]
    fn candidatos_cobrem_desenvolvimento_pacote_e_usuario() {
        let v = candidatos_dados(
            Path::new("/home/u/proj/target/debug/cps"),
            Some(Path::new("/home/u")),
        );
        assert_eq!(
            v[0],
            PathBuf::from("/home/u/proj/target/espeak-ng/espeak-ng-data")
        );
        let v = candidatos_dados(Path::new("/usr/bin/cps"), Some(Path::new("/home/u")));
        assert!(v.contains(&PathBuf::from(
            "/usr/share/countpdfsimple/voz/espeak-ng-data"
        )));
        assert!(v.contains(&PathBuf::from(
            "/home/u/.local/share/countpdfsimple/voz/espeak-ng-data"
        )));
        let v = candidatos_dados(Path::new("/app/bin/cps"), None);
        assert!(v.contains(&PathBuf::from(
            "/app/share/countpdfsimple/voz/espeak-ng-data"
        )));
    }

    #[test]
    fn so_falta_de_idioma_deixa_continuar() {
        assert!(!Falha::IdiomaAusente(VozIdioma::Ru).interrompe());
        assert!(Falha::Parou.interrompe());
        assert!(Falha::SemSom.interrompe());
        assert!(Falha::SemMotor.interrompe());
    }

    #[test]
    fn resumo_lista_o_que_tem_o_que_falta_e_o_que_foi_recusado() {
        let raiz = std::env::temp_dir().join(format!("cps-resumo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&raiz);
        let base = raiz.join("base");
        let vozes = raiz.join("vozes");
        std::fs::create_dir_all(&base).unwrap();
        std::fs::create_dir_all(&vozes).unwrap();
        std::fs::write(base.join("pt_dict"), "").unwrap();
        std::fs::write(base.join("en_dict"), "").unwrap();
        std::fs::write(vozes.join("cps-voz-ru-1.51.0.cpsvoz"), "velho").unwrap();
        let r = resumo(Some(&base), Some(&vozes), true);
        let linha = |prefixo: &str| {
            r.lines()
                .find(|l| l.starts_with(prefixo))
                .unwrap_or_else(|| panic!("{prefixo:?} em {r}"))
                .to_string()
        };
        let tem = linha("Idiomas da voz interna:");
        assert!(tem.contains("English") && !tem.contains("Русский"), "{tem}");
        assert!(linha("Faltam").contains("Русский"));
        assert!(linha("  cps-voz-ru-1.51.0.cpsvoz").contains("1.51.0"));
        assert!(r.contains("/releases"));
        assert!(resumo(None, None, false).contains("não está instalada"));
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn com_pacotes_sem_pastas_deixa_a_base() {
        let mut c = cfg();
        c.dados = Some(PathBuf::from("/base"));
        let mut montada = None;
        assert_eq!(com_pacotes(&c, &mut montada).dados, c.dados);
        assert!(montada.is_none());
    }
}
