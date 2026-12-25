//! Cliente mínimo do SSIP, o protocolo do speech-dispatcher: a voz do próprio Linux.
//!
//! Só o Linux usa (`voz.rs`); o Windows fala pelo SAPI e não compila este arquivo.
//!
//! O speech-dispatcher é o serviço de voz do desktop Linux (o mesmo do leitor de tela Orca): local,
//! sem rede, com a voz e o idioma que o usuário escolheu. O leitor conversa com ele por um socket
//! Unix do próprio usuário, sem biblioteca nova. Cuidados, porque o texto vem de um PDF que pode
//! ser hostil e o serviço não é confinado:
//!
//! - **Texto puro**: `SSML_MODE off` é pedido e **conferido** antes de qualquer leitura; sem a
//!   confirmação, nada é lido. Marcações (`<audio src=…>`) são lidas como texto, como no SAPI com
//!   `SPF_IS_NOT_XML`.
//! - **Sem sair da máquina**: só socket Unix. Um `SPEECHD_ADDRESS` apontando para TCP é recusado.
//! - **Só o próprio usuário**: o processo do outro lado do socket tem de ser do mesmo usuário
//!   (`SO_PEERCRED`); um socket plantado por outro usuário não recebe o texto do documento.
//! - **Só a nossa fala**: parar usa `CANCEL self`. Cancelar tudo calaria também o leitor de tela
//!   de quem depende dele.
//! - **Linha a linha seguro**: o fim da mensagem no SSIP é uma linha com `.`; toda linha que
//!   começa com `.` vai com outro `.` na frente, e `\r`/`\n` do texto nunca chegam crus.
//! - **Limites**: prazo em toda espera e linha de resposta de no máximo [`MAX_LINHA`] bytes.
//!
//! Se o serviço não está rodando, ele é iniciado como as bibliotecas dele fazem
//! (`speech-dispatcher --spawn`), só pelo caminho fixo [`DAEMON`]; com o autospawn desligado na
//! configuração do usuário, ele não sobe, e o leitor avisa que não há voz.

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Executável do serviço, sempre por caminho absoluto de sistema (nunca pelo `PATH`).
pub const DAEMON: &str = "/usr/bin/speech-dispatcher";
/// Prazo de cada resposta do serviço.
const PRAZO_RESPOSTA: Duration = Duration::from_secs(3);
/// Prazo para o serviço subir quando o leitor precisa iniciá-lo.
const PRAZO_SUBIR: Duration = Duration::from_secs(5);
/// Maior linha de resposta aceita (as reais têm algumas dezenas de bytes).
pub const MAX_LINHA: usize = 4096;

/// Evento assíncrono do serviço sobre uma mensagem nossa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Evento {
    /// A mensagem foi lida até o fim (702).
    Fim(u64),
    /// A mensagem foi cancelada, por nós ou por outra fala de prioridade maior (703).
    Cancelada(u64),
}

/// Onde está o socket do serviço, se houver um que o leitor aceite usar.
///
/// `SPEECHD_ADDRESS` (o mesmo das bibliotecas do speech-dispatcher) só vale como
/// `unix_socket:<caminho absoluto>`; qualquer outra forma, como `inet_socket:…`, é recusada.
/// Sem ela, o padrão é `$XDG_RUNTIME_DIR/speech-dispatcher/speechd.sock`.
pub fn endereco(speechd_address: Option<&str>, xdg_runtime_dir: Option<&Path>) -> Option<PathBuf> {
    if let Some(valor) = speechd_address.map(str::trim).filter(|v| !v.is_empty()) {
        let caminho = Path::new(valor.strip_prefix("unix_socket:")?);
        return caminho.is_absolute().then(|| caminho.to_path_buf());
    }
    let base = xdg_runtime_dir.filter(|d| d.is_absolute())?;
    Some(base.join("speech-dispatcher").join("speechd.sock"))
}

/// Endereço a partir do ambiente do processo.
pub fn endereco_do_ambiente() -> Option<PathBuf> {
    let speechd = std::env::var("SPEECHD_ADDRESS").ok();
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    endereco(speechd.as_deref(), runtime.as_deref())
}

/// Corpo de um `SPEAK`: linhas terminadas em CRLF, `.` duplicado no começo de linha e o
/// terminador `.` no fim. `None` se não sobra nada para ler.
pub fn dados_para_falar(texto: &str) -> Option<String> {
    let mut corpo = String::with_capacity(texto.len() + 8);
    for linha in texto.split(['\r', '\n']).filter(|l| !l.trim().is_empty()) {
        if linha.starts_with('.') {
            corpo.push('.');
        }
        corpo.push_str(linha);
        corpo.push_str("\r\n");
    }
    if corpo.is_empty() {
        return None;
    }
    corpo.push_str(".\r\n");
    Some(corpo)
}

/// Bloco do protocolo: uma resposta a um comando ou um evento assíncrono.
#[derive(Debug, PartialEq, Eq)]
enum Bloco {
    Resposta { codigo: u16, linhas: Vec<String> },
    Evento(Option<Evento>),
}

/// Conexão aberta e configurada com o serviço.
pub struct Cliente {
    sock: UnixStream,
    buf: Vec<u8>,
    /// Linhas `NNN-…` do bloco em leitura (sobrevivem a um prazo vencido no meio do bloco).
    parcial: Vec<String>,
    eventos: VecDeque<Evento>,
}

impl Cliente {
    /// Conecta (subindo o serviço se preciso) e configura a conexão.
    pub fn conectar() -> io::Result<Cliente> {
        let caminho = endereco_do_ambiente()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "sem endereço do serviço"))?;
        let sock = match UnixStream::connect(&caminho) {
            Ok(s) => s,
            Err(_) => {
                subir_servico(&caminho)?;
                conectar_com_espera(&caminho)?
            }
        };
        Cliente::configurar(sock)
    }

    /// Confere quem está do outro lado e faz a configuração obrigatória.
    pub fn configurar(sock: UnixStream) -> io::Result<Cliente> {
        conferir_mesmo_usuario(&sock)?;
        sock.set_write_timeout(Some(PRAZO_RESPOSTA))?;
        let mut c = Cliente {
            sock,
            buf: Vec::new(),
            parcial: Vec::new(),
            eventos: VecDeque::new(),
        };
        c.comando("SET self CLIENT_NAME user:countpdfsimple:leitura", 208)?;
        // Sem esta confirmação, nada do documento vai para a voz.
        c.comando("SET self SSML_MODE off", 219)?;
        c.comando("SET self NOTIFICATION end on", 220)?;
        c.comando("SET self NOTIFICATION cancel on", 220)?;
        Ok(c)
    }

    /// Manda ler o texto; devolve o número da mensagem no serviço.
    pub fn falar(&mut self, texto: &str) -> io::Result<u64> {
        let corpo = dados_para_falar(texto)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "texto vazio"))?;
        self.comando("SPEAK", 230)?;
        self.sock.write_all(corpo.as_bytes())?;
        let linhas = self.esperar_resposta(225)?;
        linhas
            .first()
            .and_then(|l| l.trim().parse().ok())
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "mensagem sem número"))
    }

    /// Para a nossa fala (só a nossa: `CANCEL self`).
    pub fn cancelar(&mut self) -> io::Result<()> {
        self.comando("CANCEL self", 213).map(|_| ())
    }

    /// Eventos que chegaram até `espera` passar (ou os que já estavam guardados).
    pub fn eventos(&mut self, espera: Duration) -> io::Result<Vec<Evento>> {
        let ate = Instant::now() + espera;
        while self.eventos.is_empty() {
            match self.ler_bloco(ate)? {
                None => break,
                Some(Bloco::Evento(Some(e))) => self.eventos.push_back(e),
                // Respostas fora de hora e eventos que não interessam são ignorados.
                Some(_) => {}
            }
        }
        // O que já chegou inteiro no buffer também vale, sem esperar mais.
        while let Some(bloco) = self.ler_bloco(Instant::now())? {
            if let Bloco::Evento(Some(e)) = bloco {
                self.eventos.push_back(e);
            }
        }
        Ok(self.eventos.drain(..).collect())
    }

    /// Encerra a conversa com educação; erros não importam aqui.
    pub fn sair(mut self) {
        let _ = self.comando("QUIT", 231);
    }

    fn comando(&mut self, linha: &str, esperado: u16) -> io::Result<Vec<String>> {
        self.sock.write_all(linha.as_bytes())?;
        self.sock.write_all(b"\r\n")?;
        self.esperar_resposta(esperado)
    }

    fn esperar_resposta(&mut self, esperado: u16) -> io::Result<Vec<String>> {
        let ate = Instant::now() + PRAZO_RESPOSTA;
        loop {
            match self.ler_bloco(ate)? {
                None => return Err(io::Error::new(io::ErrorKind::TimedOut, "sem resposta")),
                Some(Bloco::Evento(Some(e))) => self.eventos.push_back(e),
                Some(Bloco::Evento(None)) => {}
                Some(Bloco::Resposta { codigo, linhas }) if codigo == esperado => {
                    return Ok(linhas);
                }
                Some(Bloco::Resposta { codigo, .. }) => {
                    return Err(io::Error::other(format!(
                        "o serviço respondeu {codigo}, esperado {esperado}"
                    )));
                }
            }
        }
    }

    /// Lê um bloco inteiro (`NNN-…` até `NNN …`). `None` se o prazo venceu antes.
    fn ler_bloco(&mut self, ate: Instant) -> io::Result<Option<Bloco>> {
        loop {
            let Some(linha) = self.ler_linha(ate)? else {
                return Ok(None);
            };
            let (codigo, separador, resto) = dividir(&linha)
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "linha fora do SSIP"))?;
            if separador == '-' {
                if self.parcial.len() >= 16 {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "bloco longo demais",
                    ));
                }
                self.parcial.push(resto.to_string());
                continue;
            }
            let linhas = std::mem::take(&mut self.parcial);
            if (700..800).contains(&codigo) {
                let msg = linhas.first().and_then(|l| l.trim().parse().ok());
                let evento = match (codigo, msg) {
                    (702, Some(m)) => Some(Evento::Fim(m)),
                    (703, Some(m)) => Some(Evento::Cancelada(m)),
                    _ => None,
                };
                return Ok(Some(Bloco::Evento(evento)));
            }
            return Ok(Some(Bloco::Resposta { codigo, linhas }));
        }
    }

    fn ler_linha(&mut self, ate: Instant) -> io::Result<Option<String>> {
        loop {
            if let Some(fim) = self.buf.iter().position(|&b| b == b'\n') {
                if fim > MAX_LINHA {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "linha longa demais",
                    ));
                }
                let bruta: Vec<u8> = self.buf.drain(..=fim).collect();
                let linha = String::from_utf8_lossy(&bruta[..fim]);
                return Ok(Some(linha.trim_end_matches('\r').to_string()));
            }
            if self.buf.len() > MAX_LINHA {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "linha longa demais",
                ));
            }
            let agora = Instant::now();
            if agora >= ate {
                return Ok(None);
            }
            self.sock
                .set_read_timeout(Some((ate - agora).max(Duration::from_millis(1))))?;
            let mut pedaco = [0u8; 1024];
            match self.sock.read(&mut pedaco) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(n) => self.buf.extend_from_slice(&pedaco[..n]),
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    return Ok(None);
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
    }
}

/// `"225-12"` → `(225, '-', "12")`; `"702 END"` → `(702, ' ', "END")`.
fn dividir(linha: &str) -> Option<(u16, char, &str)> {
    let codigo = linha.get(..3)?;
    if !codigo.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let separador = linha.get(3..4)?.chars().next()?;
    if separador != '-' && separador != ' ' {
        return None;
    }
    Some((codigo.parse().ok()?, separador, &linha[4..]))
}

/// O processo do outro lado do socket é do mesmo usuário?
fn conferir_mesmo_usuario(sock: &UnixStream) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    let mut cred = libc::ucred {
        pid: 0,
        uid: u32::MAX,
        gid: u32::MAX,
    };
    let mut tamanho = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: descritor válido de `sock`; `cred` e `tamanho` são variáveis vivas com o tamanho
    // informado; SO_PEERCRED escreve no máximo `tamanho` bytes.
    let rc = unsafe {
        libc::getsockopt(
            sock.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&raw mut cred).cast(),
            &mut tamanho,
        )
    };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: getuid não falha nem tem efeito colateral.
    let eu = unsafe { libc::getuid() };
    if cred.uid != eu {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "o serviço de voz é de outro usuário",
        ));
    }
    Ok(())
}

/// Sobe o serviço como as bibliotecas dele fazem (`--spawn` respeita o autospawn desligado).
fn subir_servico(caminho: &Path) -> io::Result<()> {
    if !Path::new(DAEMON).is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "speech-dispatcher ausente",
        ));
    }
    let mut filho = std::process::Command::new(DAEMON)
        .args([
            "--spawn",
            "--communication-method",
            "unix_socket",
            "--socket-path",
        ])
        .arg(caminho)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    // Com `--spawn` ele se separa e o processo chamado sai assim que o serviço está pronto.
    let ate = Instant::now() + PRAZO_SUBIR;
    loop {
        if filho.try_wait()?.is_some() {
            return Ok(());
        }
        if Instant::now() >= ate {
            let _ = filho.kill();
            let _ = filho.wait();
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "o serviço não subiu",
            ));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn conectar_com_espera(caminho: &Path) -> io::Result<UnixStream> {
    let ate = Instant::now() + Duration::from_secs(2);
    loop {
        match UnixStream::connect(caminho) {
            Ok(s) => return Ok(s),
            Err(e) if Instant::now() >= ate => return Err(e),
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::io::BufRead;
    use std::os::unix::net::UnixListener;
    use std::sync::atomic::{AtomicU32, Ordering};

    #[test]
    fn endereco_so_aceita_socket_unix_absoluto() {
        let run = Path::new("/run/user/1000");
        assert_eq!(
            endereco(None, Some(run)),
            Some(PathBuf::from(
                "/run/user/1000/speech-dispatcher/speechd.sock"
            ))
        );
        assert_eq!(
            endereco(Some("unix_socket:/tmp/x.sock"), Some(run)),
            Some(PathBuf::from("/tmp/x.sock"))
        );
        // Rede, caminho relativo e lixo: recusados, sem cair no padrão.
        assert_eq!(
            endereco(Some("inet_socket:127.0.0.1:6560"), Some(run)),
            None
        );
        assert_eq!(endereco(Some("unix_socket:rel.sock"), Some(run)), None);
        assert_eq!(endereco(Some("qualquer"), Some(run)), None);
        // Variável vazia vale como ausente; runtime relativo ou ausente: sem endereço.
        assert!(endereco(Some(""), Some(run)).is_some());
        assert_eq!(endereco(None, Some(Path::new("rel"))), None);
        assert_eq!(endereco(None, None), None);
    }

    #[test]
    fn dados_escapam_ponto_e_quebras() {
        assert_eq!(
            dados_para_falar("Olá mundo").as_deref(),
            Some("Olá mundo\r\n.\r\n")
        );
        // Um "." sozinho encerraria a mensagem e o resto viraria comando: vai como "..".
        assert_eq!(
            dados_para_falar(".\nQUIT\r\n.x").as_deref(),
            Some("..\r\nQUIT\r\n..x\r\n.\r\n")
        );
        assert_eq!(dados_para_falar(" \r\n \n"), None);
        assert_eq!(dados_para_falar(""), None);
        // Marcação segue como texto (o serviço está em SSML_MODE off).
        assert_eq!(
            dados_para_falar("<audio src=\"x\"/>").as_deref(),
            Some("<audio src=\"x\"/>\r\n.\r\n")
        );
    }

    #[test]
    fn divide_linhas_do_protocolo() {
        assert_eq!(dividir("225-12"), Some((225, '-', "12")));
        assert_eq!(dividir("702 END"), Some((702, ' ', "END")));
        assert_eq!(dividir("70 x"), None);
        assert_eq!(dividir("abc def"), None);
        assert_eq!(dividir("2250"), None);
    }

    /// Servidor de mentira com o roteiro dado: para cada linha recebida que começa com a chave,
    /// manda a resposta. O que recebeu volta pelo canal no fim.
    fn servidor(
        roteiro: Vec<(&'static str, &'static str)>,
    ) -> (UnixStream, std::thread::JoinHandle<Vec<String>>) {
        // Um número por chamada: o servidor anterior do mesmo teste ainda pode estar apagando a
        // pasta dele quando o seguinte cria a sua.
        static CHAMADA: AtomicU32 = AtomicU32::new(0);
        let pasta = std::env::temp_dir().join(format!(
            "cps-ssip-{}-{}",
            std::process::id(),
            CHAMADA.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&pasta);
        std::fs::create_dir_all(&pasta).unwrap();
        let caminho = pasta.join("s.sock");
        let escuta = UnixListener::bind(&caminho).unwrap();
        let cliente = UnixStream::connect(&caminho).unwrap();
        let t = std::thread::spawn(move || {
            let (conexao, _) = escuta.accept().unwrap();
            let mut escrita = conexao.try_clone().unwrap();
            let mut leitura = std::io::BufReader::new(conexao);
            let mut recebido = Vec::new();
            let mut roteiro = VecDeque::from(roteiro);
            let mut linha = String::new();
            while let Some((chave, resposta)) = roteiro.front().copied() {
                linha.clear();
                if leitura.read_line(&mut linha).unwrap_or(0) == 0 {
                    break;
                }
                recebido.push(linha.clone());
                if linha.starts_with(chave) {
                    roteiro.pop_front();
                    escrita.write_all(resposta.as_bytes()).unwrap();
                }
            }
            let _ = std::fs::remove_dir_all(&pasta);
            recebido
        });
        (cliente, t)
    }

    const CONFIGURACAO: [(&str, &str); 4] = [
        ("SET self CLIENT_NAME", "208 OK CLIENT NAME SET\r\n"),
        ("SET self SSML_MODE off", "219 OK SSML MODE SET\r\n"),
        ("SET self NOTIFICATION end", "220 OK NOTIFICATION SET\r\n"),
        (
            "SET self NOTIFICATION cancel",
            "220 OK NOTIFICATION SET\r\n",
        ),
    ];

    #[test]
    fn fala_com_eventos_misturados_as_respostas() {
        let mut roteiro = CONFIGURACAO.to_vec();
        roteiro.push(("SPEAK", "230 OK RECEIVING DATA\r\n"));
        // Último dado: o terminador. O evento de outra mensagem vem antes da resposta.
        roteiro.push((
            ".\r\n",
            "702-3\r\n702-1\r\n702 END\r\n225-4\r\n225 OK MESSAGE QUEUED\r\n701-4\r\n701-1\r\n701 BEGIN\r\n",
        ));
        roteiro.push((
            "CANCEL self",
            "213 OK CANCELED\r\n703-4\r\n703-1\r\n703 CANCELED\r\n",
        ));
        let (sock, t) = servidor(roteiro);
        let mut c = Cliente::configurar(sock).unwrap();
        assert_eq!(c.falar(".texto").unwrap(), 4);
        c.cancelar().unwrap();
        let eventos = c.eventos(Duration::from_millis(300)).unwrap();
        assert_eq!(eventos, [Evento::Fim(3), Evento::Cancelada(4)]);
        drop(c);
        let recebido = t.join().unwrap();
        assert!(recebido.contains(&"SET self SSML_MODE off\r\n".to_string()));
        assert!(
            recebido.contains(&"..texto\r\n".to_string()),
            "{recebido:?}"
        );
        assert!(recebido.contains(&"CANCEL self\r\n".to_string()));
    }

    #[test]
    fn sem_texto_puro_confirmado_nao_le() {
        let (sock, t) = servidor(vec![
            ("SET self CLIENT_NAME", "208 OK CLIENT NAME SET\r\n"),
            ("SET self SSML_MODE off", "300 ERR UNKNOWN\r\n"),
        ]);
        assert!(Cliente::configurar(sock).is_err());
        let recebido = t.join().unwrap();
        assert!(!recebido.iter().any(|l| l.starts_with("SPEAK")));
    }

    #[test]
    fn resposta_absurda_e_recusada() {
        let longa: &'static str =
            Box::leak(format!("208-{}\r\n", "x".repeat(MAX_LINHA * 2)).into_boxed_str());
        let (sock, _t) = servidor(vec![("SET self CLIENT_NAME", longa)]);
        assert!(Cliente::configurar(sock).is_err());
        let (sock, _t) = servidor(vec![("SET self CLIENT_NAME", "oi\r\n")]);
        assert!(Cliente::configurar(sock).is_err());
    }
}
