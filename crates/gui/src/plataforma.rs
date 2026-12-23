//! O que muda entre sistemas no lado da GUI: como o renderizador é iniciado, como cada pedido
//! vai e volta (com timeout) e como bitmaps e textos recebidos são conferidos e copiados.
//!
//! O renderizador é tratado como hostil nos dois: todo anexo recebido é validado e copiado para
//! memória da GUI antes de qualquer uso.

use protocolo::{CABECALHO_LEN, MAX_MENSAGEM, Pedido, Resposta};

#[cfg(target_os = "linux")]
pub use linux::*;
#[cfg(windows)]
pub use windows::*;

fn decodificar(buf: &[u8], id: u32) -> Result<Resposta, String> {
    let (id_resposta, resposta) =
        protocolo::decodificar_resposta(buf).map_err(|e| format!("resposta inválida: {e}"))?;
    if id_resposta != id {
        return Err(format!("resposta com id {id_resposta}, esperado {id}"));
    }
    Ok(resposta)
}

fn buffer_de_recepcao() -> Vec<u8> {
    vec![0u8; CABECALHO_LEN + MAX_MENSAGEM]
}

/// O quadro volta em `Zeroizing`: o `Abrir` pode levar a senha do documento.
fn codificar(id: u32, pedido: &Pedido) -> Result<zeroize::Zeroizing<Vec<u8>>, String> {
    protocolo::codificar_pedido(id, pedido).map_err(|e| e.to_string())
}

#[cfg(target_os = "linux")]
mod linux {
    use std::fs::File;
    use std::io;
    use std::os::fd::{AsFd, AsRawFd, OwnedFd};
    use std::os::unix::process::CommandExt;
    use std::path::Path;
    use std::process::{Child, Command, Stdio};
    use std::time::Duration;

    use protocolo::{Pedido, Resposta};

    use crate::validacao;

    pub type Anexo = OwnedFd;
    /// Processo do renderizador (ele mesmo se confina ao iniciar).
    pub type Processo = Child;

    /// Ponta da GUI: o socket, com timeout de leitura.
    pub struct Conexao {
        sock: OwnedFd,
    }

    /// Variáveis que o renderizador recebe; todo o resto do ambiente da GUI fica de fora.
    ///
    /// `HOME` alimenta as regras de fontes do Landlock; `XDG_*_HOME` e `FONTCONFIG_*` dizem ao
    /// fontconfig onde ler; locale só para conversões de texto. Fora, de propósito: tokens,
    /// `SSH_AUTH_SOCK`, `DBUS_SESSION_BUS_ADDRESS`, `XDG_RUNTIME_DIR`, `WAYLAND_DISPLAY`,
    /// `DISPLAY`, `PATH` (o renderizador não executa nada). `PWD` é fixado em `/` (EP-095).
    pub const AMBIENTE_RENDERIZADOR: &[&str] = &[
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

    pub fn ambiente_renderizador<I>(origem: I) -> Vec<(std::ffi::OsString, std::ffi::OsString)>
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
    pub fn comando_renderizador<I>(bin: &Path, origem: I) -> Command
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

    /// Cria o socket e inicia o renderizador com a ponta dele na posição 3.
    pub fn iniciar_renderizador(bin: &Path, timeout: Duration) -> Result<(Conexao, Child), String> {
        let (sock, render) = transporte::par().map_err(|e| format!("socketpair: {e}"))?;
        transporte::definir_timeout_leitura(&sock, timeout).map_err(|e| format!("timeout: {e}"))?;
        let mut comando = comando_renderizador(bin, std::env::vars_os());
        comando.arg("--socket").arg("3");
        // SAFETY: pre_exec roda após o fork; dup2 é async-signal-safe. O filho recebe a ponta
        // do renderizador na posição 3, que é o contrato do modo `--socket`.
        unsafe {
            comando.pre_exec(move || {
                if libc::dup2(render.as_raw_fd(), 3) < 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let filho = comando
            .spawn()
            .map_err(|e| format!("iniciar {}: {e}", bin.display()))?;
        Ok((Conexao { sock }, filho))
    }

    impl Conexao {
        /// Troca o prazo de resposta: o início do renderizador tem um prazo maior que os pedidos
        /// seguintes.
        pub fn definir_prazo(&mut self, prazo: Duration) -> Result<(), String> {
            transporte::definir_timeout_leitura(&self.sock, prazo)
                .map_err(|e| format!("timeout: {e}"))
        }

        /// Envia um pedido (com o PDF anexado, no `Abrir`) e espera a resposta correspondente.
        pub fn trocar(
            &self,
            id: u32,
            pedido: &Pedido,
            pdf: Option<&File>,
        ) -> Result<(Resposta, Option<Anexo>), String> {
            let quadro = super::codificar(id, pedido)?;
            transporte::enviar(&self.sock, &quadro, pdf.map(AsFd::as_fd))
                .map_err(|e| format!("enviar: {e}"))?;
            let mut buf = super::buffer_de_recepcao();
            loop {
                match transporte::receber(&self.sock, &mut buf) {
                    Ok((0, _)) => return Err("o renderizador encerrou a conexão".into()),
                    Ok((n, fd)) => return Ok((super::decodificar(&buf[..n], id)?, fd)),
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) => return Err(format!("receber: {e}")),
                }
            }
        }
    }

    /// Chamado antes de a senha de um documento ser pedida na tela: daqui em diante este processo
    /// fica "não despejável" (`PR_SET_DUMPABLE` = 0). Outro processo do mesmo usuário deixa de
    /// poder se anexar a ele (`ptrace`) ou ler a memória por `/proc/<pid>/mem`, e uma queda não
    /// gera core dump com a senha. O próprio processo continua lendo o próprio `/proc/self`.
    /// Fica valendo até o leitor fechar; sem senha nunca é ligado, e nada muda para quem não usa.
    pub fn proteger_memoria() {
        // SAFETY: prctl com argumentos inteiros; não toca memória do processo.
        let r = unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) };
        debug_assert_eq!(r, 0);
    }

    /// Para o relato de problema. No Linux o renderizador se confina sozinho ao abrir cada
    /// documento e as sondas ficam nos testes; aqui não há teste rápido equivalente.
    pub fn testar_confinamento(_bin: &Path, _prazo: Duration) -> String {
        "não testado nesta plataforma".into()
    }

    /// Confere selos e tamanho real do memfd antes de mapear, e devolve uma cópia.
    pub fn ler_bitmap(
        fd: Anexo,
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

    pub fn ler_texto(fd: Anexo, declarado: u32) -> Result<String, String> {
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
}

#[cfg(windows)]
mod windows {
    use std::ffi::OsString;
    use std::fs::File;
    use std::os::windows::io::{AsHandle, OwnedHandle};
    use std::path::Path;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    use protocolo::{MAX_BITMAP_BYTES, MAX_TEXTO_SELECIONADO_BYTES, Pedido, Resposta};

    use crate::validacao;

    /// Seção já puxada do renderizador para este processo (só leitura).
    pub type Anexo = OwnedHandle;

    /// Processo do renderizador, confinado (AppContainer + job object); soltar encerra.
    pub type Processo = confinamento::windows::Processo;

    /// Variáveis que o renderizador recebe da GUI. `SystemRoot`/`windir`: sem elas várias DLLs
    /// do sistema falham ao carregar. `PATH` só enquanto as DLLs do GTK/poppler não vão junto
    /// do executável (o instalador da etapa 5 as põe na pasta do programa e `PATH` sai).
    /// `FONTCONFIG_*` fica de fora: apontaria o fontconfig para uma configuração qualquer.
    /// `TEMP`, `TMP` e `LOCALAPPDATA` não vêm da GUI: apontam para a pasta do próprio
    /// AppContainer, a única em que ele escreve (cache de fontes).
    pub const AMBIENTE_RENDERIZADOR: &[&str] = &["SystemRoot", "windir", "PATH", "LANG", "LC_ALL"];

    pub fn ambiente_renderizador<I>(origem: I) -> Vec<(std::ffi::OsString, std::ffi::OsString)>
    where
        I: IntoIterator<Item = (std::ffi::OsString, std::ffi::OsString)>,
    {
        // Nomes de variável no Windows não diferenciam maiúsculas.
        origem
            .into_iter()
            .filter(|(k, _)| {
                AMBIENTE_RENDERIZADOR
                    .iter()
                    .any(|p| k.to_string_lossy().eq_ignore_ascii_case(p))
            })
            .collect()
    }

    /// Vigia de timeout: pipes anônimos não têm timeout de leitura, então um renderizador que
    /// não responde no prazo é encerrado, e a leitura pendente termina em erro.
    struct Vigia {
        /// Milissegundos desde `inicio` até o fim do prazo; 0 = sem pedido em andamento.
        prazo: AtomicU64,
        inicio: Instant,
        processo: OwnedHandle,
        /// O vigia encerrou o renderizador por falta de resposta (para a mensagem dizer isso, e
        /// não "pipe finalizado").
        venceu: std::sync::atomic::AtomicBool,
    }

    pub struct Conexao {
        canal: transporte::Canal,
        /// Handle do processo do renderizador (para puxar seções e duplicar o PDF).
        processo: OwnedHandle,
        vigia: Arc<Vigia>,
        timeout: Duration,
    }

    pub fn iniciar_renderizador(
        bin: &Path,
        timeout: Duration,
    ) -> Result<(Conexao, Processo), String> {
        iniciar_processo(bin, &["--stdio"], timeout)
    }

    pub(super) fn iniciar_processo(
        bin: &Path,
        argumentos: &[&str],
        timeout: Duration,
    ) -> Result<(Conexao, Processo), String> {
        let (nosso, dele) = transporte::par().map_err(|e| format!("pipes: {e}"))?;
        let (entrada, saida) = dele.em_handles();
        let diretorio = bin.parent().unwrap_or(Path::new("."));
        let pasta = confinamento::windows::pasta_do_conteiner()
            .map_err(|e| format!("sandbox do renderizador: {e}"))?;
        let mut ambiente = ambiente_renderizador(std::env::vars_os());
        for k in ["TEMP", "TMP", "LOCALAPPDATA"] {
            ambiente.push((OsString::from(k), pasta.clone().into_os_string()));
        }
        // Falha fechada: sem AppContainer/job/mitigações, nada de renderizador (e o próprio
        // renderizador confere e recusa servir fora deles).
        let filho = confinamento::windows::iniciar(confinamento::windows::Pedido {
            programa: bin,
            argumentos,
            ambiente,
            diretorio,
            entrada,
            saida,
            erro: None,
        })
        .map_err(|e| format!("iniciar {} na sandbox: {e}", bin.display()))?;
        let processo = filho
            .as_handle()
            .try_clone_to_owned()
            .map_err(|e| format!("handle do renderizador: {e}"))?;
        let vigia = Arc::new(Vigia {
            prazo: AtomicU64::new(0),
            inicio: Instant::now(),
            venceu: std::sync::atomic::AtomicBool::new(false),
            processo: processo
                .try_clone()
                .map_err(|e| format!("handle do vigia: {e}"))?,
        });
        vigiar(Arc::downgrade(&vigia));
        Ok((
            Conexao {
                canal: nosso,
                processo,
                vigia,
                timeout,
            },
            filho,
        ))
    }

    /// Para o relato de problema: sobe o renderizador confinado só para se conferir
    /// (`--sonda nada`: verifica o próprio confinamento e sai) e descreve o resultado. É o que
    /// mostra, por exemplo, um `0xc0000142` (o processo morreu antes de começar). Bloqueia até
    /// `prazo`; chamar fora da thread da interface.
    pub fn testar_confinamento(bin: &Path, prazo: Duration) -> String {
        let (conexao, mut filho) = match iniciar_processo(bin, &["--sonda", "nada"], prazo) {
            Ok(par) => par,
            Err(e) => return format!("não subiu: {e}"),
        };
        let handle = match filho.as_handle().try_clone_to_owned() {
            Ok(h) => h,
            Err(e) => return format!("handle do processo: {e}"),
        };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(filho.wait());
        });
        let resultado = match rx.recv_timeout(prazo) {
            Ok(Ok(0)) => "ok (subiu confinado e se conferiu)".to_string(),
            Ok(Ok(codigo)) => format!("falhou, saída {codigo:#x}"),
            Ok(Err(e)) => format!("esperar o processo: {e}"),
            Err(_) => {
                let _ = transporte::encerrar_processo(handle.as_handle());
                format!("sem resposta em {} s", prazo.as_secs())
            }
        };
        drop(conexao);
        resultado
    }

    fn vigiar(vigia: std::sync::Weak<Vigia>) {
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(100));
                let Some(v) = vigia.upgrade() else {
                    return; // a conexão acabou
                };
                let prazo = v.prazo.load(Ordering::Acquire);
                if prazo != 0 && v.inicio.elapsed().as_millis() as u64 > prazo {
                    v.venceu.store(true, Ordering::Release);
                    let _ = transporte::encerrar_processo(v.processo.as_handle());
                    return;
                }
            }
        });
    }

    impl Conexao {
        /// Troca o prazo de resposta: o início do renderizador tem um prazo maior que os pedidos
        /// seguintes.
        pub fn definir_prazo(&mut self, prazo: Duration) -> Result<(), String> {
            self.timeout = prazo;
            Ok(())
        }

        pub fn trocar(
            &self,
            id: u32,
            pedido: &Pedido,
            pdf: Option<&File>,
        ) -> Result<(Resposta, Option<Anexo>), String> {
            let quadro = super::codificar(id, pedido)?;
            let anexo = match pdf {
                Some(f) => Some(
                    transporte::duplicar_para(
                        self.processo.as_handle(),
                        f.as_handle(),
                        transporte::ACESSO_LEITURA_ARQUIVO,
                    )
                    .map_err(|e| format!("entregar o PDF: {e}"))?,
                ),
                None => None,
            };
            let prazo = self.vigia.inicio.elapsed() + self.timeout;
            self.vigia
                .prazo
                .store((prazo.as_millis() as u64).max(1), Ordering::Release);
            let resultado = self.ida_e_volta(id, &quadro, anexo);
            self.vigia.prazo.store(0, Ordering::Release);
            if resultado.is_err() && self.vigia.venceu.load(Ordering::Acquire) {
                return Err(format!(
                    "o renderizador não respondeu em {} s",
                    self.timeout.as_secs()
                ));
            }
            resultado
        }

        fn ida_e_volta(
            &self,
            id: u32,
            quadro: &[u8],
            anexo: Option<u64>,
        ) -> Result<(Resposta, Option<Anexo>), String> {
            self.canal
                .enviar(quadro, anexo)
                .map_err(|e| format!("enviar: {e}"))?;
            let mut buf = super::buffer_de_recepcao();
            let (n, numero) = self
                .canal
                .receber(&mut buf)
                .map_err(|e| format!("receber: {e}"))?;
            // O número vem de processo não confiável: puxar falha se não for um handle dele.
            // Puxado antes de decodificar para não deixar nada aberto lá em caso de erro.
            let anexo = match numero {
                Some(v) => Some(
                    transporte::puxar_de(self.processo.as_handle(), v)
                        .map_err(|e| format!("anexo do renderizador: {e}"))?,
                ),
                None => None,
            };
            Ok((super::decodificar(&buf[..n], id)?, anexo))
        }
    }

    /// Sem selos no Windows: a geometria declarada dá o tamanho esperado, a seção é copiada
    /// (conferindo o tamanho real da vista) e só a cópia é usada.
    pub fn ler_bitmap(
        secao: Anexo,
        largura: u32,
        altura: u32,
        stride: u32,
    ) -> Result<(Vec<u8>, u64), String> {
        let esperado = validacao::bytes_esperados(largura, altura, stride)
            .map_err(|e| format!("bitmap recusado: {e:?}"))?;
        let copia = transporte::copiar_secao(&secao, esperado as usize, MAX_BITMAP_BYTES as usize)
            .map_err(|e| format!("bitmap recusado: {e}"))?;
        Ok((copia, esperado))
    }

    pub fn ler_texto(secao: Anexo, declarado: u32) -> Result<String, String> {
        validacao::validar_texto_declarado(declarado)
            .map_err(|e| format!("texto recusado: {e:?}"))?;
        let copia = transporte::copiar_secao(
            &secao,
            declarado as usize,
            MAX_TEXTO_SELECIONADO_BYTES as usize,
        )
        .map_err(|e| format!("texto recusado: {e}"))?;
        validacao::higienizar_texto_copiado(&copia)
            .map_err(|e| format!("UTF-8 inválido no texto: {e:?}"))
    }
}

#[cfg(all(test, windows))]
mod tests_windows {
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use protocolo::Pedido;

    #[test]
    fn renderizador_mudo_e_derrubado_pelo_vigia() {
        // `findstr` com um texto que nunca aparece no quadro lê o stdin para sempre e não
        // escreve nada: faz o papel de um renderizador travado. (Com `--stdio` ele sairia na
        // hora, por opção inválida, e o teste não provaria o vigia.)
        let raiz = std::env::var_os("SystemRoot").expect("SystemRoot");
        let findstr = PathBuf::from(raiz).join("System32").join("findstr.exe");
        let (conexao, mut filho) = super::windows::iniciar_processo(
            &findstr,
            &["texto-que-nunca-aparece"],
            Duration::from_millis(500),
        )
        .expect("iniciar");
        let inicio = Instant::now();
        let resultado = conexao.trocar(1, &Pedido::Encerrar, None);
        let erro = resultado.expect_err("sem resposta tem de virar erro");
        assert!(
            erro.contains("não respondeu em"),
            "a mensagem tem de dizer que foi o prazo: {erro}"
        );
        // Não pode ter sido rápido demais: o erro tem de vir do vigia, não de o processo ter
        // morrido sozinho.
        assert!(
            inicio.elapsed() >= Duration::from_millis(400),
            "erro antes do prazo: {:?}",
            inicio.elapsed()
        );
        assert!(
            inicio.elapsed() < Duration::from_secs(10),
            "o vigia demorou {:?}",
            inicio.elapsed()
        );
        assert_eq!(filho.wait().expect("esperar"), 1, "encerrado pelo vigia");
    }
}
