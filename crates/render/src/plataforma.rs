//! O que muda entre sistemas no modo protocolo do renderizador: como o canal chega, como os
//! buffers de resposta são feitos e entregues, e como o PDF é aberto. O laço de pedidos em
//! `servidor.rs` é o mesmo nos dois.

#[cfg(target_os = "linux")]
pub use linux::*;
#[cfg(windows)]
pub use windows::*;

/// Teto do arquivo examinado pelo detector (o mesmo limite de documento da GUI).
const MAX_ARQUIVO: u64 = 512 * 1024 * 1024;

#[cfg(target_os = "linux")]
mod linux {
    use std::ffi::CStr;
    use std::io;
    use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, IntoRawFd, OwnedFd};

    use transporte::{Mapeamento, Memfd};

    use super::MAX_ARQUIVO;

    pub type Canal = OwnedFd;
    pub type Buffer = Memfd;
    pub type Recebido = OwnedFd;

    /// Confinamento **antes** de qualquer byte do PDF ser interpretado; o socket chega como
    /// fd por contrato (posição 3). Falha no confinamento encerra: o modo protocolo nunca roda
    /// sem Landlock/seccomp.
    pub fn iniciar(fd: i32) -> io::Result<Canal> {
        if let Err(e) = confinamento::aplicar() {
            return Err(io::Error::other(format!("confinamento: {e}")));
        }
        // SAFETY: o fd chegou do processo pai por contrato e passa a ser nosso; o pai não o
        // usa mais depois do exec.
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }

    pub fn criar_buffer(nome: &CStr, bytes: usize) -> io::Result<Buffer> {
        Memfd::criar(nome, bytes)
    }

    pub fn mapear_escrita(buffer: &Buffer) -> io::Result<Mapeamento> {
        buffer.mapear_para_escrita()
    }

    /// Sela o memfd (só depois de todo mapeamento de escrita morrer).
    pub fn finalizar(buffer: &Buffer) -> io::Result<()> {
        buffer.selar()
    }

    pub fn enviar(canal: &Canal, quadro: &[u8], anexo: Option<&Buffer>) -> io::Result<()> {
        transporte::enviar(canal, quadro, anexo.map(Memfd::fd))
    }

    /// `(0, _)` = a GUI fechou a ponta dela.
    pub fn receber(canal: &Canal, buf: &mut [u8]) -> io::Result<(usize, Option<Recebido>)> {
        transporte::receber(canal, buf)
    }

    /// Detector próprio de JavaScript (EP-CPS-24, R-36) e depois o poppler, que assume o fd.
    pub fn abrir(
        pdf: Recebido,
        senha: Option<&str>,
    ) -> (Result<poppler::Document, glib::Error>, bool) {
        let js = javascript_no_arquivo(pdf.as_fd());
        let raw = pdf.into_raw_fd();
        (poppler::Document::from_fd(raw, senha), js)
    }

    /// Mapeia o documento somente leitura e procura JavaScript. Roda já confinado; usa só
    /// `fstat`, `mmap` e `munmap`, que estão na allowlist do seccomp. Qualquer falha devolve
    /// `false` e o resultado do poppler continua valendo.
    fn javascript_no_arquivo(fd: BorrowedFd<'_>) -> bool {
        let mut st = std::mem::MaybeUninit::<libc::stat>::uninit();
        // SAFETY: fd válido emprestado; `st` é um buffer do tamanho de `stat`.
        if unsafe { libc::fstat(fd.as_raw_fd(), st.as_mut_ptr()) } != 0 {
            return false;
        }
        // SAFETY: fstat retornou 0, então preencheu `st`.
        let tamanho = unsafe { st.assume_init() }.st_size;
        let Ok(tamanho) = u64::try_from(tamanho) else {
            return false;
        };
        if tamanho == 0 || tamanho > MAX_ARQUIVO {
            return false;
        }
        let tamanho = tamanho as usize;
        // SAFETY: mapeamento novo, privado e só de leitura; o endereço é escolhido pelo kernel.
        let base = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                tamanho,
                libc::PROT_READ,
                libc::MAP_PRIVATE,
                fd.as_raw_fd(),
                0,
            )
        };
        if base == libc::MAP_FAILED {
            return false;
        }
        // SAFETY: `base` aponta para `tamanho` bytes legíveis até o munmap abaixo, e nada mais
        // escreve no mapeamento privado. (Se outro processo truncar o arquivo durante a
        // leitura, o acesso gera SIGBUS e o renderizador morre: falha fechada, a GUI mostra
        // erro.)
        let bytes = unsafe { std::slice::from_raw_parts(base.cast::<u8>(), tamanho) };
        let achou = render::javascript::contem_javascript(bytes);
        // SAFETY: desfaz exatamente o mapeamento criado acima; `bytes` não é usado depois.
        unsafe { libc::munmap(base, tamanho) };
        achou
    }
}

#[cfg(windows)]
mod windows {
    use std::ffi::CStr;
    use std::io::{self, Read};
    use std::os::windows::io::{AsHandle, FromRawHandle, RawHandle};

    use transporte::{ACESSO_LEITURA_SECAO, MapeamentoSecao, Secao};

    use super::MAX_ARQUIVO;

    pub type Canal = transporte::Canal;
    pub type Buffer = Secao;
    /// Número de um handle **deste** processo, posto aqui pela GUI.
    pub type Recebido = u64;

    /// O canal chega por stdin/stdout. Ainda **sem sandbox** (AppContainer + job object são a
    /// etapa 3): só builds com a feature `windows-sem-sandbox`, usada no CI e em
    /// desenvolvimento, aceitam rodar assim. Build sem ela recusa servir (falha fechada), e
    /// nenhum binário Windows é publicado antes da etapa 3.
    pub fn iniciar() -> io::Result<Canal> {
        if !cfg!(feature = "windows-sem-sandbox") {
            return Err(io::Error::other(
                "renderizador sem sandbox no Windows: recusado (etapa 3 do port)",
            ));
        }
        transporte::Canal::de_stdio()
    }

    pub fn criar_buffer(_nome: &CStr, bytes: usize) -> io::Result<Buffer> {
        Secao::criar(bytes)
    }

    pub fn mapear_escrita(buffer: &Buffer) -> io::Result<MapeamentoSecao> {
        buffer.mapear_para_escrita()
    }

    /// Não há selos no Windows: a GUI copia a seção antes de validar e usar.
    pub fn finalizar(_buffer: &Buffer) -> io::Result<()> {
        Ok(())
    }

    /// O anexo vai como um handle **novo**, só de leitura, deste processo; a GUI o puxa com
    /// `DUPLICATE_CLOSE_SOURCE`. O `Buffer` original continua nosso e fecha no `Drop`.
    pub fn enviar(canal: &Canal, quadro: &[u8], anexo: Option<&Buffer>) -> io::Result<()> {
        let numero = match anexo {
            Some(b) => Some(transporte::duplicar_para(
                transporte::processo_atual(),
                b.handle().as_handle(),
                ACESSO_LEITURA_SECAO,
            )?),
            None => None,
        };
        canal.enviar(quadro, numero)
    }

    /// `(0, _)` = a GUI fechou a ponta dela.
    pub fn receber(canal: &Canal, buf: &mut [u8]) -> io::Result<(usize, Option<Recebido>)> {
        match canal.receber(buf) {
            Err(e)
                if e.kind() == io::ErrorKind::UnexpectedEof
                    || e.kind() == io::ErrorKind::BrokenPipe =>
            {
                Ok((0, None))
            }
            outro => outro,
        }
    }

    /// Lê o PDF inteiro do handle (a GUI o duplicou só com leitura), roda o detector próprio e
    /// abre no poppler a partir da memória.
    pub fn abrir(
        pdf: Recebido,
        senha: Option<&str>,
    ) -> (Result<poppler::Document, glib::Error>, bool) {
        // SAFETY: a GUI pôs este número aqui por contrato, para este pedido; passa a ser nosso.
        let arquivo = unsafe { std::fs::File::from_raw_handle(pdf as usize as RawHandle) };
        let mut bytes = Vec::new();
        let lido = arquivo.take(MAX_ARQUIVO + 1).read_to_end(&mut bytes);
        if lido.is_err() || bytes.is_empty() || bytes.len() as u64 > MAX_ARQUIVO {
            let erro = glib::Error::new(glib::FileError::Failed, "PDF ilegível ou grande demais");
            return (Err(erro), false);
        }
        let js = render::javascript::contem_javascript(&bytes);
        let dados = glib::Bytes::from_owned(bytes);
        (poppler::Document::from_bytes(&dados, senha), js)
    }
}
