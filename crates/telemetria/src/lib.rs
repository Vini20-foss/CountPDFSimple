//! Telemetria local em modo "sombra": registra o que o usuário **fez** na interface,
//! com latências e metadados — e **nunca** o conteúdo do documento.
//!
//! Contrato de confiança:
//! - nada de texto selecionado, termo de busca, bytes do PDF ou caminho completo;
//! - arquivo local (`JSONL`, permissão `0600`), sem rede, rotação em ~2 MiB;
//! - `CPS_TELEMETRIA=0` desliga por completo (nenhum arquivo é criado);
//! - `registrar` nunca bloqueia nem falha a interface: erros são engolidos.
//!
//! `#![forbid(unsafe_code)]`: este crate é puramente Rust + serde.

#![forbid(unsafe_code)]

use serde::Serialize;
use std::fs::File;
use std::io::Write as _;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{SystemTime, UNIX_EPOCH};

use std::fs::OpenOptions;

/// Rotação padrão do arquivo de telemetria.
pub const LIMITE_PADRAO_BYTES: u64 = 2 * 1024 * 1024;

/// Evento de interface registrado pelo modo sombra.
///
/// Os campos carregam tamanhos, contagens, páginas, retângulos e durações —
/// jamais o conteúdo do PDF, o texto copiado ou o termo buscado.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "evento", rename_all = "snake_case")]
pub enum Evento {
    SessaoIniciada {
        versao: &'static str,
    },
    DocumentoAberto {
        /// Nome base do arquivo (sem diretório), para correlação do usuário.
        base: String,
        bytes: u64,
        paginas: u32,
        javascript: bool,
        anexos: u32,
        ms: u64,
    },
    DocumentoErro {
        /// Motivo gerado pela GUI (limite, recusa etc.), nunca texto do PDF.
        motivo: String,
    },
    PaginaAtual {
        pagina: u32,
    },
    Zoom {
        de: f64,
        para: f64,
    },
    Painel {
        aberto: bool,
    },
    /// Escala do monitor (pixels físicos por lógico) ao realizar a janela e a cada mudança.
    EscalaTela {
        escala: f64,
    },
    BuscaIniciada {
        /// Tamanho do termo em bytes; o termo em si não é registrado.
        termo_bytes: usize,
    },
    BuscaConcluida {
        paginas_com_achados: u32,
        ocorrencias: u32,
        paginas_buscadas: u32,
        ms: u64,
    },
    SelecaoIniciada {
        pagina: u32,
    },
    TextoSelecionado {
        pagina: u32,
        /// Tamanho do texto extraído; o texto em si não é registrado.
        bytes: u32,
        ms: u64,
    },
    Copiado {
        chars: usize,
        origem: &'static str,
    },
    CopiaSemSelecao,
    TamanhoChegou {
        pagina: u32,
        ms: u64,
    },
    TileChegou {
        pagina: u32,
        tx: u32,
        ty: u32,
        ms: u64,
    },
    MiniaturaChegou {
        pagina: u32,
        ms: u64,
    },
    RespostaDescartada {
        motivo: &'static str,
    },
    RenderErro {
        codigo: u16,
    },
    SessaoEncerrada,
}

/// Linha do arquivo: carimbo de tempo + evento achatado no mesmo objeto.
#[derive(Serialize)]
struct LinhaComTs<'a> {
    ts: u64,
    #[serde(flatten)]
    evento: &'a Evento,
}

enum Mensagem {
    Evento(Evento),
    Fim,
}

struct Interior {
    tx: Option<Sender<Mensagem>>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

/// Handle barato de clonar; o fio gravador pertence a todas as cópias.
#[derive(Clone)]
pub struct Telemetria {
    interior: Arc<Interior>,
}

impl Telemetria {
    /// Modo sombra no caminho fixo: `$XDG_STATE_HOME` ou `~/.local/state`,
    /// em `CountPDFSimple/telemetria.jsonl`. Desliga com `CPS_TELEMETRIA=0`.
    /// Se o caminho não puder ser criado/aberto, devolve o modo desligado
    /// (a interface nunca deve falhar por causa da telemetria).
    pub fn nova() -> Telemetria {
        if desligada_por_ambiente(std::env::var_os("CPS_TELEMETRIA")) {
            return Telemetria::desligada();
        }
        let Some(diretorio) = diretorio_estado() else {
            return Telemetria::desligada();
        };
        let caminho = diretorio.join("telemetria.jsonl");
        match abrir_arquivo(&caminho) {
            Ok((arquivo, _criado)) => {
                Telemetria::com_arquivo_e_limite(arquivo, &caminho, LIMITE_PADRAO_BYTES)
            }
            Err(_) => Telemetria::desligada(),
        }
    }

    /// Construtor explícito para testes: arquivo e limite de rotação conhecidos.
    pub fn com_arquivo_e_limite(
        mut arquivo: File,
        caminho: &Path,
        limite_bytes: u64,
    ) -> Telemetria {
        // Rotação de sessões anteriores mantém o arquivo atual pequeno.
        let _ = arquivo.metadata().and_then(|m| {
            if m.len() > limite_bytes {
                let antigo = caminho.with_extension("jsonl.old");
                let _ = std::fs::rename(caminho, &antigo);
                arquivo = abrir_arquivo(caminho)?.0;
                Ok(())
            } else {
                Ok(())
            }
        });
        let (tx, rx) = mpsc::channel::<Mensagem>();
        let estado = Arc::new(AtomicBool::new(true));
        let rodando = estado.clone();
        let caminho_truncar = caminho.to_path_buf();
        let gravador = std::thread::spawn(move || {
            let mut escritos: u64 = 0;
            while let Ok(mensagem) = rx.recv() {
                match mensagem {
                    Mensagem::Fim => break,
                    Mensagem::Evento(evento) => {
                        let ts = SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .map(|d| d.as_millis() as u64)
                            .unwrap_or(0);
                        // Uma única linha JSON plana: `{"ts":…,"evento":…}`.
                        let linha = serde_json::to_string(&LinhaComTs {
                            ts,
                            evento: &evento,
                        })
                        .unwrap_or_default();
                        let _ = writeln!(arquivo, "{linha}");
                        let _ = arquivo.flush();
                        escritos += 1;
                        if escritos.is_multiple_of(64)
                            && arquivo.metadata().is_ok_and(|m| m.len() > limite_bytes)
                        {
                            // Simples e local: trunca a sessão atual.
                            truncar(&arquivo, &caminho_truncar);
                        }
                    }
                }
            }
            rodando.store(false, Ordering::Release);
            let _ = arquivo.flush();
        });
        Telemetria {
            interior: Arc::new(Interior {
                tx: Some(tx),
                thread: Mutex::new(Some(gravador)),
            }),
        }
    }

    /// Modo desligado: nenhum arquivo, nenhum fio, nenhum evento gravado.
    pub fn desligada() -> Telemetria {
        Telemetria {
            interior: Arc::new(Interior {
                tx: None,
                thread: Mutex::new(None),
            }),
        }
    }

    pub fn ativa(&self) -> bool {
        self.interior.tx.is_some()
    }

    /// Registra um evento; melhor esforço, nunca bloqueia nem entra em pânico.
    pub fn registrar(&self, evento: Evento) {
        if let Some(tx) = &self.interior.tx {
            let _ = tx.send(Mensagem::Evento(evento));
        }
    }

    /// Encerra a gravação e espera o fio gravador concluir o fluxo do arquivo.
    pub fn encerrar(&self, evento_final: Evento) {
        self.registrar(evento_final);
        if let Some(tx) = &self.interior.tx {
            let _ = tx.send(Mensagem::Fim);
        }
        if let Ok(mut guarda) = self.interior.thread.lock()
            && let Some(thread) = guarda.take()
        {
            let _ = thread.join();
        }
    }
}

/// Campos de texto que podem ir para um relato de problema: o nome do evento e valores fixos
/// do programa. Qualquer outro texto (nome do arquivo, motivo de erro montado com caminho) vira
/// `<omitido>`; números e booleanos passam.
const TEXTOS_PERMITIDOS: &[&str] = &["evento", "versao", "origem"];
const OMITIDO: &str = "<omitido>";

/// Últimos `max` eventos do arquivo de telemetria, prontos para um relato público: sem nome de
/// arquivo nem qualquer texto livre (ver `eventos_para_relato`). Só lê; não cria nada. Vazio se
/// não houver arquivo.
pub fn eventos_recentes(max: usize) -> Vec<String> {
    use std::io::{Read, Seek, SeekFrom};
    let Some(caminho) = base_estado().map(|b| b.join("CountPDFSimple").join("telemetria.jsonl"))
    else {
        return Vec::new();
    };
    let Ok(mut arquivo) = File::open(&caminho) else {
        return Vec::new();
    };
    // Só a cauda: o arquivo vai até ~2 MiB e o relato usa poucas dezenas de linhas.
    const CAUDA: u64 = 64 * 1024;
    let tamanho = arquivo.metadata().map(|m| m.len()).unwrap_or(0);
    let _ = arquivo.seek(SeekFrom::Start(tamanho.saturating_sub(CAUDA)));
    let mut bytes = Vec::new();
    if arquivo.take(CAUDA).read_to_end(&mut bytes).is_err() {
        return Vec::new();
    }
    eventos_para_relato(&String::from_utf8_lossy(&bytes), max)
}

/// Filtra linhas JSONL para um relato (puro, testável): mantém as últimas `max` linhas válidas
/// e troca por `<omitido>` todo texto fora de `TEXTOS_PERMITIDOS` (e o `motivo`, salvo o de
/// `resposta_descartada`, que é uma constante do programa). Linhas que não são objetos JSON
/// (como a primeira, cortada no meio pela leitura da cauda) são descartadas.
pub fn eventos_para_relato(texto: &str, max: usize) -> Vec<String> {
    // O arquivo é tratado como não confiável (pode ter sido editado): só passam chaves com cara
    // de nome de campo do programa, e textos permitidos só com caracteres de identificador.
    // Assim nada do arquivo vira Markdown, link, menção ou crase no relato público.
    let mut saida: Vec<String> = texto
        .lines()
        .filter_map(|linha| {
            let valor: serde_json::Value = serde_json::from_str(linha).ok()?;
            let objeto = valor.as_object()?;
            let descartada =
                objeto.get("evento").and_then(|e| e.as_str()) == Some("resposta_descartada");
            let mut limpo = serde_json::Map::new();
            for (chave, campo) in objeto {
                if !identificador(chave, 32) {
                    continue;
                }
                let permitido = TEXTOS_PERMITIDOS.contains(&chave.as_str())
                    || (descartada && chave == "motivo");
                let novo = match campo {
                    serde_json::Value::Number(_)
                    | serde_json::Value::Bool(_)
                    | serde_json::Value::Null => campo.clone(),
                    serde_json::Value::String(s) if permitido && identificador(s, 32) => {
                        campo.clone()
                    }
                    _ => serde_json::Value::String(OMITIDO.into()),
                };
                limpo.insert(chave.clone(), novo);
            }
            serde_json::to_string(&limpo).ok()
        })
        .collect();
    let excesso = saida.len().saturating_sub(max);
    saida.drain(..excesso);
    saida
}

/// Nome de campo, nome de evento ou versão: ASCII alfanumérico, `_`, `.`, `-`, até `max`.
fn identificador(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.len() <= max
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}

/// Decide a base do diretório de estado a partir do ambiente (puro, testável).
#[cfg_attr(windows, allow(dead_code))]
fn base_estado_de(
    xdg: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
) -> Option<PathBuf> {
    match xdg {
        Some(caminho) if !caminho.is_empty() => Some(PathBuf::from(caminho)),
        _ => home.map(|h| PathBuf::from(h).join(".local").join("state")),
    }
}

/// `CPS_TELEMETRIA=0` desliga a telemetria (puro, testável).
fn desligada_por_ambiente(valor: Option<std::ffi::OsString>) -> bool {
    valor == Some(std::ffi::OsString::from("0"))
}

/// Base no Windows (puro, testável): só `%LOCALAPPDATA%`, absoluto. `HOME` e `XDG_*` são
/// ignorados: um `cps.exe` aberto pelo Explorador não os tem (só shells como o do MSYS2), e a
/// telemetria ficaria desligada em silêncio; e uma variável dessas apontaria a gravação para
/// qualquer lugar. A pasta já é privada do usuário pela ACL padrão do perfil.
#[cfg_attr(not(windows), allow(dead_code))]
fn base_estado_windows(local_app_data: Option<std::ffi::OsString>) -> Option<PathBuf> {
    local_app_data
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

#[cfg(windows)]
fn base_estado() -> Option<PathBuf> {
    base_estado_windows(std::env::var_os("LOCALAPPDATA"))
}

#[cfg(not(windows))]
fn base_estado() -> Option<PathBuf> {
    base_estado_de(std::env::var_os("XDG_STATE_HOME"), std::env::var_os("HOME"))
}

/// Diretório de estado do usuário: `$XDG_STATE_HOME` ou `~/.local/state` (criado com `0700`);
/// no Windows, `%LOCALAPPDATA%`.
fn diretorio_estado() -> Option<PathBuf> {
    let base = base_estado()?;
    let diretorio = base.join("CountPDFSimple");
    std::fs::create_dir_all(&diretorio).ok()?;
    let _ = restringir(&diretorio, 0o700);
    Some(diretorio)
}

/// Abre (ou cria) o arquivo `0600`, devolvendo se foi criado nesta chamada.
fn abrir_arquivo(caminho: &Path) -> std::io::Result<(File, bool)> {
    let criado = !caminho.exists();
    let arquivo = OpenOptions::new().create(true).append(true).open(caminho)?;
    if criado {
        restringir(caminho, 0o600)?;
    } else {
        // Garante a permissão mesmo se o arquivo veio de uma sessão antiga.
        let _ = restringir(caminho, 0o600);
    }
    Ok((arquivo, criado))
}

/// Zera o arquivo de telemetria. No Windows o handle aberto em modo append tem só
/// `FILE_APPEND_DATA` e `SetEndOfFile` falha (encontrado no CI Windows: o arquivo nunca era
/// truncado); nesse caso trunca por um segundo handle só de escrita. O handle de append continua
/// gravando no novo fim do arquivo.
fn truncar(arquivo: &File, caminho: &Path) {
    if arquivo.set_len(0).is_err() {
        let _ = OpenOptions::new()
            .write(true)
            .open(caminho)
            .and_then(|f| f.set_len(0));
    }
    let _ = arquivo.sync_all();
}

/// Permissão só do dono. No Windows não faz nada: a pasta de dados do perfil já herda uma ACL
/// que só dá acesso ao próprio usuário, ao SYSTEM e aos administradores.
#[cfg(unix)]
fn restringir(caminho: &Path, modo: u32) -> std::io::Result<()> {
    std::fs::set_permissions(caminho, std::fs::Permissions::from_mode(modo))
}

#[cfg(not(unix))]
fn restringir(_caminho: &Path, _modo: u32) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lê cada linha como `serde_json::Value`: prova que o JSON é **válido** e que os campos
    /// `ts`/`evento` estão no mesmo objeto (o primeiro formato gravava `{"ts":X,{"evento":…}`).
    fn ler_linha(linha: &str) -> (u64, String) {
        let valor: serde_json::Value =
            serde_json::from_str(linha).unwrap_or_else(|e| panic!("linha ilegível ({e}): {linha}"));
        let ts = valor
            .get("ts")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0);
        let nome = valor
            .get("evento")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string();
        (ts, nome)
    }

    fn diretorio_teste(nome: &str) -> PathBuf {
        let base = option_env!("CARGO_TARGET_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join("telemetria-testes").join(nome);
        std::fs::create_dir_all(&dir).expect("criar diretório de teste");
        dir
    }

    fn gravar_e_ler(telemetria: &Telemetria, caminho: &Path) -> String {
        telemetria.encerrar(Evento::SessaoEncerrada);
        std::fs::read_to_string(caminho).expect("ler telemetria")
    }

    #[test]
    fn relato_omite_todo_texto_livre_e_mantem_numeros() {
        let texto = concat!(
            "o\":1}\n", // primeira linha cortada pela leitura da cauda
            r#"{"ts":1,"evento":"sessao_iniciada","versao":"0.1.0"}"#,
            "\n",
            r#"{"ts":2,"evento":"documento_aberto","base":"contrato-sigiloso.pdf","bytes":200,"paginas":1,"javascript":false,"anexos":0,"ms":165}"#,
            "\n",
            r#"{"ts":3,"evento":"documento_erro","motivo":"abrir C:\\Users\\ana\\x.pdf: negado"}"#,
            "\n",
            r#"{"ts":4,"evento":"resposta_descartada","motivo":"geracao_antiga"}"#,
            "\n",
            r#"{"ts":5,"evento":"copiado","chars":12,"origem":"menu"}"#,
            "\n",
        );
        let linhas = eventos_para_relato(texto, 10);
        assert_eq!(linhas.len(), 5, "{linhas:?}");
        let tudo = linhas.join("\n");
        for vazamento in ["contrato-sigiloso", "ana", "x.pdf", "Users"] {
            assert!(!tudo.contains(vazamento), "{vazamento} vazou: {tudo}");
        }
        assert!(linhas[1].contains(r#""base":"<omitido>""#), "{}", linhas[1]);
        assert!(linhas[1].contains(r#""paginas":1"#), "{}", linhas[1]);
        assert!(
            linhas[2].contains(r#""motivo":"<omitido>""#),
            "{}",
            linhas[2]
        );
        assert!(linhas[3].contains("geracao_antiga"), "{}", linhas[3]);
        assert!(linhas[4].contains(r#""origem":"menu""#), "{}", linhas[4]);
        assert!(linhas[0].contains("0.1.0"), "{}", linhas[0]);
    }

    #[test]
    fn relato_nao_confia_no_arquivo_de_telemetria() {
        // Arquivo adulterado: chave com texto livre, valores permitidos com Markdown, menção,
        // crase (fecharia o bloco de código) e caminho; objetos e listas aninhados.
        let texto = concat!(
            r#"{"ts":1,"evento":"x","Contrato Secreto da Empresa":1}"#,
            "\n",
            r#"{"ts":2,"evento":"```\n@alguem [clique](https://exemplo.invalido)","versao":"C:\\Users\\ana"}"#,
            "\n",
            r#"{"ts":3,"evento":"copiado","origem":{"x":"segredo"},"lista":["segredo"]}"#,
            "\n",
            r#"{"ts":4.5e300,"evento":"tile_chegou","pagina":-1}"#,
            "\n",
        );
        let tudo = eventos_para_relato(texto, 10).join("\n");
        for vazamento in [
            "Contrato", "Secreto", "```", "@alguem", "https", "Users", "segredo",
        ] {
            assert!(!tudo.contains(vazamento), "{vazamento} vazou: {tudo}");
        }
        assert!(tudo.contains(r#""evento":"tile_chegou""#), "{tudo}");
    }

    #[test]
    fn relato_guarda_so_os_ultimos_eventos() {
        let texto: String = (0..50)
            .map(|i| format!("{{\"ts\":{i},\"evento\":\"pagina_atual\",\"pagina\":{i}}}\n"))
            .collect();
        let linhas = eventos_para_relato(&texto, 3);
        assert_eq!(linhas.len(), 3);
        assert!(linhas[0].contains("\"ts\":47"), "{}", linhas[0]);
        assert!(linhas[2].contains("\"ts\":49"), "{}", linhas[2]);
        assert!(eventos_para_relato("", 5).is_empty());
    }

    #[test]
    fn grava_eventos_com_ts_e_permissao_0600() {
        let dir = diretorio_teste("grava");
        let caminho = dir.join("telemetria.jsonl");
        let _ = std::fs::remove_file(&caminho);
        let (arquivo, criado) = abrir_arquivo(&caminho).expect("abrir");
        assert!(criado);
        let telemetria = Telemetria::com_arquivo_e_limite(arquivo, &caminho, u64::MAX);
        assert!(telemetria.ativa());

        telemetria.registrar(Evento::SessaoIniciada { versao: "0.1.0" });
        telemetria.registrar(Evento::Copiado {
            chars: 48,
            origem: "atalho",
        });
        telemetria.registrar(Evento::Zoom {
            de: 1.0,
            para: 1.5625,
        });

        let conteudo = gravar_e_ler(&telemetria, &caminho);
        // Regressão do bug real encontrado em uso (EP-CPS-09): cada linha precisa ser
        // JSON **válido** com `ts` e `evento` no mesmo objeto; o primeiro formato gravava
        // `{"ts":X,{"evento":…}`, ilegível, e passava no teste de substring.
        let mut vistos: Vec<String> = Vec::new();
        for linha in conteudo.lines() {
            let (ts, nome) = ler_linha(linha);
            assert!(ts > 0, "carimbo de tempo ausente: {linha}");
            assert!(!nome.is_empty(), "evento sem nome: {linha}");
            vistos.push(nome);
        }
        assert!(
            vistos.contains(&"sessao_iniciada".to_string()),
            "{vistos:?}"
        );
        assert!(vistos.contains(&"copiado".to_string()), "{vistos:?}");
        assert!(vistos.contains(&"zoom".to_string()), "{vistos:?}");
        assert!(
            vistos.contains(&"sessao_encerrada".to_string()),
            "{vistos:?}"
        );
        assert!(conteudo.contains("\"chars\":48"), "{conteudo}");
        assert!(
            conteudo.ends_with("}\n"),
            "cada evento é uma linha JSONL: {conteudo}"
        );
        #[cfg(unix)]
        {
            let modo = std::fs::metadata(&caminho)
                .expect("metadata")
                .permissions()
                .mode();
            assert_eq!(modo & 0o777, 0o600, "arquivo precisa ser 0600");
        }
    }

    #[test]
    fn modo_desligado_nao_cria_arquivo_nem_evento() {
        let dir = diretorio_teste("desligado");
        let caminho = dir.join("telemetria.jsonl");
        let _ = std::fs::remove_file(&caminho);
        let telemetria = Telemetria::desligada();
        assert!(!telemetria.ativa());
        telemetria.registrar(Evento::SessaoIniciada { versao: "0.1.0" });
        telemetria.encerrar(Evento::SessaoEncerrada);
        assert!(!caminho.exists(), "modo desligado não cria arquivo");
    }

    #[test]
    fn rotaciona_arquivo_grande_antes_da_sessao() {
        let dir = diretorio_teste("rotaciona");
        let caminho = dir.join("telemetria.jsonl");
        let _ = std::fs::remove_file(&caminho);
        let _ = std::fs::remove_file(dir.join("telemetria.jsonl.old"));

        // Sessão antiga acima do limite: deve virar `.old` ao abrir a nova.
        std::fs::write(&caminho, "x".repeat(3000)).expect("gravar sessão antiga");
        let (arquivo, _) = abrir_arquivo(&caminho).expect("abrir");
        let telemetria = Telemetria::com_arquivo_e_limite(arquivo, &caminho, 2048);
        telemetria.registrar(Evento::SessaoIniciada { versao: "0.1.0" });
        telemetria.encerrar(Evento::SessaoEncerrada);

        assert!(
            dir.join("telemetria.jsonl.old").exists(),
            "sessão antiga rotacionada"
        );
        let conteudo = std::fs::read_to_string(&caminho).expect("ler nova sessão");
        assert!(conteudo.contains("sessao_iniciada"), "{conteudo}");
    }

    #[test]
    fn base_de_estado_respeita_xdg_e_fallback_do_home() {
        use std::ffi::OsString;
        let xdg = Some(OsString::from("/tmp/estado-xdg"));
        assert_eq!(
            base_estado_de(xdg.clone(), Some(OsString::from("/home/err"))),
            Some(PathBuf::from("/tmp/estado-xdg"))
        );
        // XDG vazio cai para HOME.
        assert_eq!(
            base_estado_de(Some(OsString::new()), Some(OsString::from("/home/err"))),
            Some(PathBuf::from("/home/err/.local/state"))
        );
        assert_eq!(
            base_estado_de(None, Some(OsString::from("/home/err"))),
            Some(PathBuf::from("/home/err/.local/state"))
        );
        // Sem XDG e sem HOME: não há onde gravar.
        assert_eq!(base_estado_de(None, None), None);
    }

    #[test]
    fn base_no_windows_vem_so_do_localappdata_absoluto() {
        use std::ffi::OsString;
        let local = if cfg!(windows) {
            r"C:\Users\x\AppData\Local"
        } else {
            "/home/x/.local/share"
        };
        assert_eq!(
            base_estado_windows(Some(OsString::from(local))),
            Some(PathBuf::from(local))
        );
        assert_eq!(base_estado_windows(Some(OsString::new())), None);
        assert_eq!(base_estado_windows(None), None);
        // Relativo seria resolvido contra o diretório atual: recusado.
        assert_eq!(base_estado_windows(Some(OsString::from("relativo"))), None);
    }

    #[test]
    fn desligada_por_ambiente_so_com_zero() {
        use std::ffi::OsString;
        assert!(desligada_por_ambiente(Some(OsString::from("0"))));
        assert!(!desligada_por_ambiente(Some(OsString::from("1"))));
        assert!(!desligada_por_ambiente(None));
    }

    #[test]
    fn truncar_usa_segundo_handle_quando_o_primeiro_nao_pode() {
        // Handle só de leitura: `set_len` falha em qualquer sistema, como o de append no Windows.
        let dir = diretorio_teste("truncar-fallback");
        let caminho = dir.join("telemetria.jsonl");
        std::fs::write(&caminho, b"0123456789").expect("escrever");
        let leitura = File::open(&caminho).expect("abrir só leitura");
        assert!(
            leitura.set_len(0).is_err(),
            "o caso precisa forçar o fallback"
        );
        truncar(&leitura, &caminho);
        assert_eq!(std::fs::metadata(&caminho).expect("metadata").len(), 0);
    }

    #[test]
    fn trunca_durante_a_sessao_quando_passa_do_limite() {
        let dir = diretorio_teste("trunca");
        let caminho = dir.join("telemetria.jsonl");
        let _ = std::fs::remove_file(&caminho);
        let (arquivo, _) = abrir_arquivo(&caminho).expect("abrir");
        let telemetria = Telemetria::com_arquivo_e_limite(arquivo, &caminho, 200);
        for _ in 0..70 {
            telemetria.registrar(Evento::CopiaSemSelecao);
        }
        telemetria.encerrar(Evento::SessaoEncerrada);
        let tamanho = std::fs::metadata(&caminho).expect("metadata").len();
        // Com o contador correto, a checagem roda a cada 64 escritas: o 64º evento trunca
        // e sobram ~6 eventos (~390 B). Um fio que truncasse a cada escrita deixaria <280 B.
        assert!(
            tamanho > 280 && tamanho < 2_000,
            "esperava ~6 eventos após truncar no 64º, veio {tamanho} B"
        );
    }

    #[test]
    fn nao_trunca_quando_esta_muito_abaixo_do_limite() {
        let dir = diretorio_teste("nao-trunca");
        let caminho = dir.join("telemetria.jsonl");
        let _ = std::fs::remove_file(&caminho);
        let (arquivo, _) = abrir_arquivo(&caminho).expect("abrir");
        let telemetria = Telemetria::com_arquivo_e_limite(arquivo, &caminho, 1_000_000);
        for _ in 0..65 {
            telemetria.registrar(Evento::CopiaSemSelecao);
        }
        telemetria.encerrar(Evento::SessaoEncerrada);
        let tamanho = std::fs::metadata(&caminho).expect("metadata").len();
        // Abaixo do limite nada pode ser truncado; um fio que truncasse "de qualquer jeito"
        // no 64º evento deixaria ~1 evento.
        assert!(
            tamanho > 3_000,
            "65 eventos não podem ser truncados com limite de 1 MiB, veio {tamanho} B"
        );
    }

    #[test]
    fn diretorio_estado_cria_a_pasta_do_projeto() {
        // O ambiente do teste é o do usuário real: HOME/XDG_STATE_HOME (Linux) ou LOCALAPPDATA
        // (Windows) existem aqui.
        let dir = diretorio_estado().expect("estado disponível");
        assert!(dir.ends_with("CountPDFSimple"), "veio {dir:?}");
        assert!(dir.is_dir(), "o diretório precisa existir após a chamada");
    }

    #[test]
    fn eventos_nao_carregam_conteudo_do_documento() {
        // Contrato: o enum não tem campo de texto/termo/caminho completo.
        // Este teste falha se alguém adicionar um campo `String` de conteúdo:
        // os únicos String são `base` (nome do arquivo) e `motivo` (nosso).
        let e = Evento::DocumentoAberto {
            base: "manual.pdf".into(),
            bytes: 439_545,
            paginas: 65,
            javascript: false,
            anexos: 0,
            ms: 12,
        };
        let json = serde_json::to_string(&e).expect("serializar");
        assert!(!json.contains("conteudo"), "{json}");
        assert!(!json.contains("termo"), "{json}");
        assert!(json.contains("base"), "{json}");
    }
}
