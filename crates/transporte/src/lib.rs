//! Transporte GUI ⇄ renderizador: `socketpair` SEQPACKET, passagem de fd por `SCM_RIGHTS`
//! e `memfd` selado para os pixels.
//!
//! `unsafe` só onde a syscall exige; cada bloco tem `// SAFETY:`.
//!
//! Só Linux por enquanto: fora dele o crate fica vazio, e quem depende dele não tem como abrir
//! documento (falha fechada). A versão Windows segue `docs/opencode/windows-plano.md`.

#![cfg(target_os = "linux")]
#![deny(unsafe_op_in_unsafe_fn)]

use std::ffi::{CStr, c_void};
use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd, RawFd};
use std::time::Duration;

/// Cria o par de sockets da GUI e do renderizador (SEQPACKET, CLOEXEC nos dois).
pub fn par() -> io::Result<(OwnedFd, OwnedFd)> {
    let mut fds: [RawFd; 2] = [-1, -1];
    // SAFETY: array de dois ints válido para escrita; flags constantes.
    let rc = unsafe {
        libc::socketpair(
            libc::AF_UNIX,
            libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC,
            0,
            fds.as_mut_ptr(),
        )
    };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: no sucesso, os dois fds são novos e de nossa propriedade exclusiva.
    Ok(unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) })
}

fn espaco_de_um_fd() -> usize {
    // SAFETY: CMSG_SPACE é aritmética pura sobre tamanhos.
    unsafe { libc::CMSG_SPACE(std::mem::size_of::<RawFd>() as u32) as usize }
}

/// Define o tempo máximo de espera por mensagem (a GUI não pode congelar para sempre).
pub fn definir_timeout_leitura(sock: &OwnedFd, tempo: Duration) -> io::Result<()> {
    let tv = libc::timeval {
        tv_sec: tempo.as_secs() as libc::time_t,
        tv_usec: tempo.subsec_micros() as libc::suseconds_t,
    };
    // SAFETY: fd válido de socket; ponteiro para timeval vivo durante a chamada.
    let rc = unsafe {
        libc::setsockopt(
            sock.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_RCVTIMEO,
            (&tv as *const libc::timeval).cast::<c_void>(),
            std::mem::size_of::<libc::timeval>() as libc::socklen_t,
        )
    };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Envia uma mensagem inteira, opcionalmente com um descritor anexado.
///
/// Em SEQPACKET o kernel preserva a fronteira; mensagem maior que o buffer do
/// receptor é truncada e sinalizada com `MSG_TRUNC` do outro lado.
pub fn enviar(sock: &OwnedFd, dados: &[u8], fd: Option<BorrowedFd<'_>>) -> io::Result<()> {
    let mut iov = libc::iovec {
        iov_base: dados.as_ptr().cast_mut().cast::<c_void>(),
        iov_len: dados.len(),
    };
    let mut controle = [0u8; 64];
    // SAFETY: struct msghdr zerada é um estado válido para preencher abaixo.
    let mut msg: libc::msghdr = unsafe { std::mem::zeroed() };
    msg.msg_iov = &mut iov;
    msg.msg_iovlen = 1;

    if let Some(fd) = fd {
        let espaco = espaco_de_um_fd();
        msg.msg_control = controle.as_mut_ptr().cast::<c_void>();
        msg.msg_controllen = espaco;
        // SAFETY: o buffer de controle tem espaço para um cmsghdr + um fd.
        unsafe {
            let cmsg = libc::CMSG_FIRSTHDR(&msg);
            (*cmsg).cmsg_level = libc::SOL_SOCKET;
            (*cmsg).cmsg_type = libc::SCM_RIGHTS;
            (*cmsg).cmsg_len = libc::CMSG_LEN(std::mem::size_of::<RawFd>() as u32) as usize;
            std::ptr::copy_nonoverlapping(
                &fd.as_raw_fd(),
                libc::CMSG_DATA(cmsg).cast::<RawFd>(),
                1,
            );
        }
    }

    // SAFETY: msg aponta para iov/controle vivos durante a chamada.
    let enviado = unsafe { libc::sendmsg(sock.as_raw_fd(), &msg, libc::MSG_NOSIGNAL) };
    if enviado < 0 {
        return Err(io::Error::last_os_error());
    }
    if enviado as usize != dados.len() {
        return Err(io::Error::new(
            io::ErrorKind::WriteZero,
            "mensagem parcial em SEQPACKET",
        ));
    }
    Ok(())
}

fn eh_scm_rights(nivel: libc::c_int, tipo: libc::c_int) -> bool {
    nivel == libc::SOL_SOCKET && tipo == libc::SCM_RIGHTS
}

fn cabe_um_fd(cmsg_len: usize) -> bool {
    // SAFETY: CMSG_LEN(0) é aritmética pura.
    let base = unsafe { libc::CMSG_LEN(0) } as usize;
    cmsg_len >= base + std::mem::size_of::<RawFd>()
}

/// Recebe uma mensagem inteira e devolve o fd anexado, se houver.
///
/// `MSG_CMSG_CLOEXEC` garante que o fd recebido não vaze para `exec`.
pub fn receber(sock: &OwnedFd, buf: &mut [u8]) -> io::Result<(usize, Option<OwnedFd>)> {
    let mut iov = libc::iovec {
        iov_base: buf.as_mut_ptr().cast::<c_void>(),
        iov_len: buf.len(),
    };
    let mut controle = [0u8; 64];
    // SAFETY: struct zerada é estado válido para preencher abaixo.
    let mut msg: libc::msghdr = unsafe { std::mem::zeroed() };
    msg.msg_iov = &mut iov;
    msg.msg_iovlen = 1;
    msg.msg_control = controle.as_mut_ptr().cast::<c_void>();
    msg.msg_controllen = controle.len();

    // SAFETY: msg aponta para buffers vivos e dimensionados.
    let n = unsafe { libc::recvmsg(sock.as_raw_fd(), &mut msg, libc::MSG_CMSG_CLOEXEC) };
    if n < 0 {
        return Err(io::Error::last_os_error());
    }
    if msg.msg_flags & libc::MSG_TRUNC != 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "mensagem maior que o buffer",
        ));
    }
    if msg.msg_flags & libc::MSG_CTRUNC != 0 {
        // Controle truncado: parte dos fds pode ter sido descartada pelo kernel e o
        // restante não é confiável. Falha em vez de aceitar um subconjunto.
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "controle de mensagem truncado",
        ));
    }

    let mut recebido: Option<OwnedFd> = None;
    // SAFETY: percorre a cadeia de cmsghdr dentro do buffer de controle do kernel.
    unsafe {
        let base = libc::CMSG_LEN(0) as usize;
        let mut cmsg = libc::CMSG_FIRSTHDR(&msg);
        while !cmsg.is_null() {
            if eh_scm_rights((*cmsg).cmsg_level, (*cmsg).cmsg_type) {
                let total = (*cmsg).cmsg_len as usize;
                if cabe_um_fd(total) {
                    // Um cmsg pode carregar vários fds. O contrato é no máximo um;
                    // os demais são fechados aqui para não vazar no processo.
                    let quantidade = (total - base) / std::mem::size_of::<RawFd>();
                    let dados = libc::CMSG_DATA(cmsg).cast::<RawFd>();
                    for i in 0..quantidade {
                        let raw = std::ptr::read_unaligned(dados.add(i));
                        if recebido.is_none() {
                            recebido = Some(OwnedFd::from_raw_fd(raw));
                        } else {
                            // SAFETY: fd veio do kernel e é de nossa posse.
                            drop(OwnedFd::from_raw_fd(raw));
                        }
                    }
                }
            }
            cmsg = libc::CMSG_NXTHDR(&msg, cmsg);
        }
    }
    Ok((n as usize, recebido))
}

const SELOS: i32 = libc::F_SEAL_SHRINK | libc::F_SEAL_GROW | libc::F_SEAL_WRITE | libc::F_SEAL_SEAL;

/// `memfd` que o renderizador preenche e sela antes de enviar.
pub struct Memfd {
    fd: OwnedFd,
    len: usize,
}

impl Memfd {
    /// Envolve um fd com tamanho já conhecido. Para fd vindo de outro processo use
    /// [`Memfd::de_fd_recebido`], que lê os selos **antes** do tamanho.
    pub fn de_fd(fd: OwnedFd, len: usize) -> Self {
        Memfd { fd, len }
    }

    /// Recebe um memfd de um processo não confiável: lê os selos e **só depois** o tamanho.
    ///
    /// A ordem inversa (tamanho → selos) tem uma janela: quem enviou ainda pode ter uma
    /// cópia do fd, encolher o arquivo e só então selar. O tamanho lido antes ficaria velho,
    /// a validação passaria e o `mmap` além do fim do arquivo daria `SIGBUS` na leitura.
    /// Com `F_SEAL_SHRINK|F_SEAL_GROW` já presentes, o tamanho lido depois é definitivo.
    /// Devolve os selos lidos; quem chama decide se bastam (sem eles o tamanho não vale).
    pub fn de_fd_recebido(fd: OwnedFd) -> io::Result<(Self, i32)> {
        // SAFETY: fd válido; F_GET_SEALS não usa o terceiro argumento.
        let selos = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GET_SEALS) };
        if selos < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: struct stat zerada é válida para fstat preencher.
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        // SAFETY: fd válido; ponteiro para struct viva.
        if unsafe { libc::fstat(fd.as_raw_fd(), &mut st) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let len = usize::try_from(st.st_size)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "tamanho negativo"))?;
        Ok((Memfd { fd, len }, selos))
    }

    pub fn criar(nome: &CStr, len: usize) -> io::Result<Self> {
        if len == 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "memfd vazio"));
        }
        // SAFETY: nome é C string válida; flags constantes.
        let raw = unsafe {
            libc::syscall(
                libc::SYS_memfd_create,
                nome.as_ptr(),
                libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING,
            ) as RawFd
        };
        if raw < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: fd novo e exclusivo.
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        // SAFETY: fd válido; tamanho dentro de off_t.
        if unsafe { libc::ftruncate(fd.as_raw_fd(), len as libc::off_t) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Memfd { fd, len })
    }

    pub fn fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }

    pub fn tamanho(&self) -> usize {
        self.len
    }

    /// Mapeia para escrita (só antes de selar).
    pub fn mapear_para_escrita(&self) -> io::Result<Mapeamento> {
        // SAFETY: fd válido e aberto; PROT/FLAGS constantes.
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                self.len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                self.fd.as_raw_fd(),
                0,
            )
        };
        if ptr == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        Ok(Mapeamento {
            ptr: ptr.cast::<u8>(),
            len: self.len,
            somente_leitura: false,
        })
    }

    /// Mapeia para leitura (o que a GUI faz depois de conferir os selos).
    pub fn mapear_para_leitura(&self) -> io::Result<Mapeamento> {
        // SAFETY: fd válido e aberto; PROT/FLAGS constantes.
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                self.len,
                libc::PROT_READ,
                libc::MAP_SHARED,
                self.fd.as_raw_fd(),
                0,
            )
        };
        if ptr == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        Ok(Mapeamento {
            ptr: ptr.cast::<u8>(),
            len: self.len,
            somente_leitura: true,
        })
    }

    /// Aplica os quatro selos: sem encolher, sem crescer, sem escrever, sem novos selos.
    pub fn selar(&self) -> io::Result<()> {
        // SAFETY: fd válido; argumento inteiro.
        let rc = unsafe { libc::fcntl(self.fd.as_raw_fd(), libc::F_ADD_SEALS, SELOS) };
        if rc != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Selos atualmente aplicados (a GUI confere antes de mapear).
    pub fn selos(&self) -> io::Result<i32> {
        // SAFETY: fd válido; F_GET_SEALS não usa o terceiro argumento.
        let r = unsafe { libc::fcntl(self.fd.as_raw_fd(), libc::F_GET_SEALS) };
        if r < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(r)
    }
}

/// Mapeamento vivo; desmapeado no `Drop`.
pub struct Mapeamento {
    ptr: *mut u8,
    len: usize,
    somente_leitura: bool,
}

impl Mapeamento {
    pub fn as_slice(&self) -> &[u8] {
        // SAFETY: ptr/len vêm de mmap bem-sucedido e vivem enquanto self existir.
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }

    pub fn as_mut_slice(&mut self) -> Option<&mut [u8]> {
        if self.somente_leitura {
            return None;
        }
        // SAFETY: idem; &mut self garante exclusividade.
        Some(unsafe { std::slice::from_raw_parts_mut(self.ptr, self.len) })
    }
}

impl Drop for Mapeamento {
    fn drop(&mut self) {
        // SAFETY: desfaz exatamente o mapeamento criado em mmap.
        unsafe {
            libc::munmap(self.ptr.cast::<c_void>(), self.len);
        }
    }
}

impl AsMut<[u8]> for Mapeamento {
    /// Usado pelo cairo (`create_for_data`) enquanto o renderizador preenche o bitmap.
    ///
    /// # Panics
    /// Em um mapeamento criado para leitura — a GUI nunca deve passar um destes para escrita.
    fn as_mut(&mut self) -> &mut [u8] {
        self.as_mut_slice()
            .expect("mapeamento somente leitura usado para escrita")
    }
}

/// Confere, no lado que recebe, se o memfd traz exatamente os selos exigidos.
pub fn selos_esperados(fd: RawFd, exigidos: i32) -> io::Result<bool> {
    // SAFETY: fd válido do chamador; F_GET_SEALS não usa o terceiro argumento.
    let r = unsafe { libc::fcntl(fd, libc::F_GET_SEALS) };
    if r < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(r & exigidos == exigidos)
}

/// Selos que a GUI exige antes de mapear um bitmap.
pub const SELOS_BITMAP: i32 = SELOS;

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Seek, Write};

    const NOME: &CStr = c"pagina";

    #[test]
    fn recebido_le_tamanho_depois_dos_selos() {
        // Cenário da janela: o emissor cria com 8 KiB, encolhe para 4 KiB e só então sela.
        // O tamanho devolvido tem de ser o final (4 KiB), e o mapeamento inteiro legível.
        let mem = Memfd::criar(NOME, 8192).expect("memfd");
        // SAFETY: fd válido do memfd recém-criado.
        assert_eq!(unsafe { libc::ftruncate(mem.fd().as_raw_fd(), 4096) }, 0);
        mem.selar().expect("selar");
        let copia = mem.fd().try_clone_to_owned().expect("dup");
        let (recebido, selos) = Memfd::de_fd_recebido(copia).expect("receber");
        assert_eq!(selos & SELOS_BITMAP, SELOS_BITMAP);
        assert_eq!(recebido.tamanho(), 4096);
        let mapa = recebido.mapear_para_leitura().expect("mapear");
        assert_eq!(mapa.as_slice().to_vec().len(), 4096);
    }

    #[test]
    fn recebido_sem_selos_devolve_os_selos_reais() {
        let mem = Memfd::criar(NOME, 4096).expect("memfd");
        let copia = mem.fd().try_clone_to_owned().expect("dup");
        let (_, selos) = Memfd::de_fd_recebido(copia).expect("receber");
        assert_ne!(
            selos & SELOS_BITMAP,
            SELOS_BITMAP,
            "sem selar não pode parecer selado"
        );
    }

    #[test]
    fn socketpair_entrega_mensagem_e_fd() {
        let (gui, render) = par().expect("socketpair");
        let mem = Memfd::criar(NOME, 16).expect("memfd");
        mem.mapear_para_escrita()
            .expect("mapear")
            .as_mut_slice()
            .unwrap()[..4]
            .copy_from_slice(&[1, 2, 3, 4]);
        mem.selar().expect("selar");

        enviar(&render, b"oi", Some(mem.fd())).expect("enviar");
        let mut buf = [0u8; 8];
        let (n, recebido) = receber(&gui, &mut buf).expect("receber");
        assert_eq!(&buf[..n], b"oi");
        let fd = recebido.expect("fd anexado");
        assert!(selos_esperados(fd.as_raw_fd(), SELOS_BITMAP).expect("selos"));

        let mut leitura = std::fs::File::from(fd);
        let mut dados = [0u8; 4];
        leitura.read_exact(&mut dados).expect("ler memfd recebido");
        assert_eq!(dados, [1, 2, 3, 4]);
    }

    #[test]
    fn mensagem_sem_fd_nao_traz_fd() {
        let (a, b) = par().expect("socketpair");
        enviar(&b, b"texto", None).expect("enviar");
        let mut buf = [0u8; 16];
        let (n, fd) = receber(&a, &mut buf).expect("receber");
        assert_eq!(&buf[..n], b"texto");
        assert!(fd.is_none());
    }

    #[test]
    fn buffer_curto_e_erro_e_nao_truncamento_silencioso() {
        let (a, b) = par().expect("socketpair");
        enviar(&b, &[0u8; 100], None).expect("enviar");
        let mut buf = [0u8; 8];
        let erro = receber(&a, &mut buf).expect_err("deveria recusar");
        assert_eq!(erro.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn memfd_selado_recusa_escrita_e_redimensionamento() {
        let mem = Memfd::criar(NOME, 8).expect("memfd");
        mem.selar().expect("selar");
        assert_eq!(mem.selos().expect("selos") & SELOS, SELOS);

        let mut arquivo = std::fs::File::from(mem.fd().try_clone_to_owned().expect("dup"));
        assert!(
            arquivo.write_all(&[1]).is_err(),
            "escrita depois do selo deveria falhar"
        );
        assert!(
            arquivo.set_len(4).is_err(),
            "encolher depois do selo deveria falhar"
        );
        assert!(arquivo.seek(std::io::SeekFrom::Start(0)).is_ok());
        let mut b = [0u8; 8];
        arquivo
            .read_exact(&mut b)
            .expect("leitura continua permitida");
    }

    #[test]
    fn mapeamento_somente_leitura_nao_deixa_escrever() {
        let mem = Memfd::criar(NOME, 4).expect("memfd");
        let mut leitura = mem.mapear_para_leitura().expect("mapear");
        assert!(leitura.as_mut_slice().is_none());
        assert_eq!(leitura.as_slice(), &[0u8; 4]);
    }

    #[test]
    fn memfd_vazio_e_rejeitado() {
        assert!(Memfd::criar(NOME, 0).is_err());
    }

    #[test]
    fn selo_ausente_e_detectado() {
        let mem = Memfd::criar(NOME, 4).expect("memfd");
        assert!(!selos_esperados(mem.fd().as_raw_fd(), SELOS_BITMAP).expect("selos"));
    }

    #[test]
    fn metadados_do_memfd_batem() {
        let mem = Memfd::criar(NOME, 8).expect("memfd");
        assert_eq!(mem.tamanho(), 8);
        assert_eq!(mem.selos().expect("selos"), 0);
    }

    #[test]
    fn mensagem_vazia_e_aceita_e_recebida_como_zero() {
        let (a, b) = par().expect("socketpair");
        enviar(&b, &[], None).expect("enviar mensagem vazia");
        let mut buf = [0u8; 8];
        let (n, fd) = receber(&a, &mut buf).expect("receber mensagem vazia");
        assert_eq!(n, 0);
        assert!(fd.is_none());
    }

    #[test]
    fn selos_exatos_depois_de_selar() {
        let mem = Memfd::criar(NOME, 8).expect("memfd");
        mem.selar().expect("selar");
        assert_eq!(mem.selos().expect("selos"), SELOS);
        assert_eq!(
            SELOS,
            libc::F_SEAL_SHRINK | libc::F_SEAL_GROW | libc::F_SEAL_WRITE | libc::F_SEAL_SEAL
        );
    }

    #[test]
    fn peer_fechado_devolve_eof_e_nao_erro() {
        let (a, b) = par().expect("socketpair");
        drop(b);
        let mut buf = [0u8; 8];
        let (n, fd) = receber(&a, &mut buf).expect("EOF não é erro");
        assert_eq!(n, 0);
        assert!(fd.is_none());
    }

    #[test]
    fn cmsg_reconhece_apenas_scm_rights() {
        assert!(eh_scm_rights(libc::SOL_SOCKET, libc::SCM_RIGHTS));
        assert!(!eh_scm_rights(libc::SOL_SOCKET, libc::SCM_CREDENTIALS));
        assert!(!eh_scm_rights(libc::IPPROTO_IP, libc::SCM_RIGHTS));
    }

    /// Envia `fds` em um único `cmsg` SCM_RIGHTS (o `enviar` de produção anexa um só).
    fn enviar_varios_fds(sock: &OwnedFd, dados: &[u8], fds: &[RawFd]) {
        let mut controle = vec![0u8; unsafe { libc::CMSG_SPACE((fds.len() * 4) as u32) } as usize];
        let mut iov = libc::iovec {
            iov_base: dados.as_ptr().cast_mut().cast::<c_void>(),
            iov_len: dados.len(),
        };
        // SAFETY: buffers dimensionados e vivos durante a chamada.
        unsafe {
            let mut msg: libc::msghdr = std::mem::zeroed();
            msg.msg_iov = &mut iov;
            msg.msg_iovlen = 1;
            msg.msg_control = controle.as_mut_ptr().cast::<c_void>();
            msg.msg_controllen = controle.len();
            let cmsg = libc::CMSG_FIRSTHDR(&msg);
            (*cmsg).cmsg_level = libc::SOL_SOCKET;
            (*cmsg).cmsg_type = libc::SCM_RIGHTS;
            (*cmsg).cmsg_len = libc::CMSG_LEN((fds.len() * 4) as u32) as usize;
            std::ptr::copy_nonoverlapping(
                fds.as_ptr(),
                libc::CMSG_DATA(cmsg).cast::<RawFd>(),
                fds.len(),
            );
            let enviado = libc::sendmsg(sock.as_raw_fd(), &msg, libc::MSG_NOSIGNAL);
            assert_eq!(enviado as usize, dados.len());
        }
    }

    /// Quantos fds do processo apontam para o mesmo arquivo (inode) de `mem`.
    /// Imune a outros testes que abrem fds em paralelo.
    fn fds_do_mesmo_inode(mem: &Memfd) -> usize {
        use std::os::unix::fs::MetadataExt;
        let alvo = std::fs::metadata(format!("/proc/self/fd/{}", mem.fd().as_raw_fd()))
            .expect("metadata do memfd");
        std::fs::read_dir("/proc/self/fd")
            .expect("listar fds")
            .filter_map(|e| e.ok())
            .filter_map(|e| e.path().metadata().ok())
            .filter(|m| m.dev() == alvo.dev() && m.ino() == alvo.ino())
            .count()
    }

    #[test]
    fn fds_extras_no_mesmo_cmsg_sao_fechados() {
        let (a, b) = par().expect("socketpair");
        let f1 = Memfd::criar(NOME, 4).expect("memfd");
        let f2 = Memfd::criar(NOME, 4).expect("memfd");
        assert_eq!(fds_do_mesmo_inode(&f2), 1);
        enviar_varios_fds(&b, b"x", &[f1.fd().as_raw_fd(), f2.fd().as_raw_fd()]);
        let mut buf = [0u8; 8];
        let (n, recebido) = receber(&a, &mut buf).expect("receber dois fds");
        assert_eq!(n, 1);
        assert!(recebido.is_some(), "o primeiro fd deve ser entregue");
        // O fd de f2 chegou junto e tem de ter sido fechado; se tivesse vazado,
        // haveria duas referências ao mesmo inode.
        assert_eq!(fds_do_mesmo_inode(&f2), 1);
        drop(recebido);
    }

    #[test]
    fn controle_truncado_e_rejeitado() {
        let (a, b) = par().expect("socketpair");
        let mems: Vec<Memfd> = (0..13)
            .map(|_| Memfd::criar(NOME, 4).expect("memfd"))
            .collect();
        let fds: Vec<RawFd> = mems.iter().map(|m| m.fd().as_raw_fd()).collect();
        // 13 fds não cabem nos 64 bytes de controle (CMSG_SPACE = 68).
        enviar_varios_fds(&b, b"x", &fds);
        let mut buf = [0u8; 8];
        let erro = receber(&a, &mut buf).expect_err("controle truncado deveria falhar");
        assert_eq!(erro.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn cmsg_com_espaco_exato_para_um_fd() {
        // SAFETY: aritmética pura sobre tamanhos.
        let exato = unsafe { libc::CMSG_LEN(std::mem::size_of::<RawFd>() as u32) } as usize;
        assert!(cabe_um_fd(exato));
        assert!(!cabe_um_fd(exato - 1));
    }

    #[test]
    fn timeout_de_leitura_expira_sem_mensagem() {
        let (a, _b) = par().expect("socketpair");
        definir_timeout_leitura(&a, Duration::from_millis(50)).expect("timeout");
        let comeco = std::time::Instant::now();
        let mut buf = [0u8; 8];
        let erro = receber(&a, &mut buf).expect_err("não deveria haver mensagem");
        assert!(matches!(
            erro.kind(),
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
        ));
        assert!(
            comeco.elapsed() < Duration::from_secs(2),
            "timeout não foi aplicado"
        );
    }

    #[test]
    fn memfd_do_fd_recebido_mapeia() {
        let original = Memfd::criar(NOME, 4).expect("memfd");
        original
            .mapear_para_escrita()
            .expect("mapear")
            .as_mut_slice()
            .unwrap()[..4]
            .copy_from_slice(&[9, 8, 7, 6]);
        let duplicado = original.fd().try_clone_to_owned().expect("dup");
        let recebido = Memfd::de_fd(duplicado, original.tamanho());
        assert_eq!(
            recebido.mapear_para_leitura().expect("mapear").as_slice()[..4],
            [9, 8, 7, 6]
        );
    }
}
