//! Lado da GUI: inicia o `cps-voz` e pede a síntese de um trecho por vez.
//!
//! O processo recebe o socket na posição 3, ambiente vazio e diretório `/`, como o renderizador.
//! Ele se confina sozinho antes de ler o primeiro pedido. Qualquer resposta fora do protocolo,
//! prazo estourado ou processo morto encerra este cliente; quem chama cria outro.

use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use crate::audio;
use crate::protocolo::{self, CodigoErro, Idioma, Resposta};

#[derive(Debug)]
pub enum ErroVoz {
    /// O `cps-voz` respondeu com erro; o processo continua bom para o próximo trecho.
    Recusado(CodigoErro),
    /// O processo morreu, demorou demais ou respondeu fora do protocolo. Descarte o cliente.
    Falhou(String),
}

impl std::fmt::Display for ErroVoz {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ErroVoz::Recusado(c) => write!(f, "{c}"),
            ErroVoz::Falhou(s) => write!(f, "a voz interna parou: {s}"),
        }
    }
}

pub struct Cliente {
    sock: OwnedFd,
    filho: Child,
    quebrado: bool,
}

impl Cliente {
    /// Inicia `bin` com a pasta de dados `dados` (a própria `espeak-ng-data`, caminho absoluto).
    /// `prazo` vale para cada resposta.
    pub fn iniciar(bin: &Path, dados: &Path, prazo: Duration) -> Result<Cliente, String> {
        if !dados.is_absolute() {
            return Err("a pasta da voz precisa ser um caminho absoluto".into());
        }
        let (sock, ponta) = transporte::par().map_err(|e| format!("socketpair: {e}"))?;
        transporte::definir_timeout_leitura(&sock, prazo).map_err(|e| format!("prazo: {e}"))?;
        let mut comando = Command::new(bin);
        comando
            .env_clear()
            .env("PWD", "/")
            .current_dir("/")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .arg("--socket")
            .arg("3")
            .arg("--dados")
            .arg(dados);
        let bruto = ponta.as_raw_fd();
        // SAFETY: roda no filho entre fork e exec; dup2 é async-signal-safe. O dup2 tira o
        // CLOEXEC só da cópia na posição 3 (o original continua CLOEXEC e some no exec).
        unsafe {
            comando.pre_exec(move || {
                if bruto == 3 {
                    // dup2(3, 3) não mexe no CLOEXEC: tirar à mão (fcntl também é seguro aqui).
                    if libc::fcntl(3, libc::F_SETFD, 0) < 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                } else if libc::dup2(bruto, 3) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let filho = comando
            .spawn()
            .map_err(|e| format!("iniciar {}: {e}", bin.display()))?;
        drop(ponta);
        Ok(Cliente {
            sock,
            filho,
            quebrado: false,
        })
    }

    /// Sintetiza um trecho e devolve o PCM s16le mono 22 050 Hz (vazio se não houver som).
    pub fn falar(&mut self, idioma: Idioma, texto: &str) -> Result<Vec<u8>, ErroVoz> {
        let pedido = protocolo::codificar_pedido(idioma, texto)
            .map_err(|_| ErroVoz::Recusado(CodigoErro::Pedido))?;
        self.trocar(&pedido)
    }

    /// Envia bytes sem passar pelas regras da GUI. Existe para os testes provarem que o
    /// `cps-voz` também recusa sozinho.
    #[doc(hidden)]
    pub fn falar_bruto(&mut self, pedido: &[u8]) -> Result<Vec<u8>, ErroVoz> {
        self.trocar(pedido)
    }

    fn trocar(&mut self, pedido: &[u8]) -> Result<Vec<u8>, ErroVoz> {
        if self.quebrado {
            return Err(ErroVoz::Falhou("cliente já descartado".into()));
        }
        let r = self.trocar_sem_marcar(pedido);
        if let Err(ErroVoz::Falhou(_)) = r {
            self.quebrado = true;
            self.matar();
        }
        r
    }

    fn trocar_sem_marcar(&mut self, pedido: &[u8]) -> Result<Vec<u8>, ErroVoz> {
        transporte::enviar(&self.sock, pedido, None)
            .map_err(|e| ErroVoz::Falhou(format!("enviar: {e}")))?;
        let mut buf = [0u8; 64];
        let (n, fd) = transporte::receber(&self.sock, &mut buf)
            .map_err(|e| ErroVoz::Falhou(format!("receber: {e}")))?;
        if n == 0 {
            return Err(ErroVoz::Falhou("processo encerrado".into()));
        }
        let resposta = protocolo::decodificar_resposta(&buf[..n])
            .map_err(|e| ErroVoz::Falhou(e.to_string()))?;
        match (resposta, fd) {
            (Resposta::Erro(c), None) => Err(ErroVoz::Recusado(c)),
            (Resposta::Audio { amostras: 0 }, None) => Ok(Vec::new()),
            (Resposta::Audio { amostras }, Some(fd)) if amostras > 0 => {
                audio::receber_pcm(fd, amostras).map_err(ErroVoz::Falhou)
            }
            _ => Err(ErroVoz::Falhou("anexo não confere com a resposta".into())),
        }
    }

    /// Id do processo (para testes e diagnóstico).
    pub fn pid(&self) -> u32 {
        self.filho.id()
    }

    fn matar(&mut self) {
        let _ = self.filho.kill();
        let _ = self.filho.wait();
    }
}

impl Drop for Cliente {
    fn drop(&mut self) {
        self.matar();
    }
}
