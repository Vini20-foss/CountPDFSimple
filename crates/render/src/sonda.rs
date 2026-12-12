//! Sondas de fuga: rodam **depois** do confinamento, em processo próprio.
//!
//! Cada caso tenta uma operação que precisa falhar. Saída 0 = bloqueada como esperado;
//! 3 = a operação passou (falha de contenção); morto por SIGSYS = também bloqueada
//! (syscall na lista de morte do seccomp).

use std::ffi::CString;
use std::io;
use std::ptr;

pub fn executar(caso: &str) -> i32 {
    if let Err(e) = confinamento::aplicar() {
        eprintln!("sonda: confinamento falhou: {e}");
        return 2;
    }
    match caso {
        "passwd" => bloqueado(
            std::fs::File::open("/etc/passwd").is_err(),
            "abrir /etc/passwd",
        ),
        "home" => bloqueado(std::fs::read_dir("/home").is_err(), "listar /home"),
        "tmp" => bloqueado(
            std::fs::File::create("/tmp/cps-sonda").is_err(),
            "criar arquivo em /tmp",
        ),
        "higiene" => checar_higiene(),
        "fontes" => fontes_legiveis(),
        "mprotect" => mprotect_exec(),
        "kill" => kill_pai(),
        "exec" => exec_direto(),
        "memfd_exec" => memfd_exec(),
        "socket" => socket_inet(),
        "chmod" => chmod_arquivo_do_usuario(),
        outro => {
            eprintln!("sonda desconhecida: {outro}");
            2
        }
    }
}

fn bloqueado(ok: bool, o_que: &str) -> i32 {
    if ok {
        println!("bloqueado: {o_que}");
        0
    } else {
        eprintln!("FALHA DE CONTENÇÃO: {o_que} passou");
        3
    }
}

fn fontes_legiveis() -> i32 {
    let conf = std::fs::File::open("/etc/fonts/fonts.conf").is_ok();
    let dir = std::fs::read_dir("/usr/share/fonts").is_ok();
    bloqueado(conf && dir, "leitura de fontes permitida pelo Landlock")
}

fn checar_higiene() -> i32 {
    let cwd_ok = std::env::current_dir().is_ok_and(|p| p == std::path::Path::new("/"));
    let limites: &[(u32, u64)] = &[
        (libc::RLIMIT_AS, 2 * 1024 * 1024 * 1024),
        (libc::RLIMIT_CPU, 300),
        (libc::RLIMIT_FSIZE, 512 * 1024 * 1024),
        (libc::RLIMIT_NOFILE, 32),
        (libc::RLIMIT_CORE, 0),
    ];
    let mut ok = cwd_ok;
    for (recurso, esperado) in limites {
        let mut rl = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        // SAFETY: ponteiro válido para rlimit; recurso constante conhecido.
        let r = unsafe { libc::getrlimit(*recurso, &mut rl) };
        ok &= r == 0 && rl.rlim_cur == *esperado && rl.rlim_max == *esperado;
    }
    bloqueado(ok, "higiene (cwd=/ e rlimits)")
}

fn mprotect_exec() -> i32 {
    // SAFETY: mmap anônimo RW de uma página; ponteiros tratados logo abaixo.
    unsafe {
        let p = libc::mmap(
            ptr::null_mut(),
            4096,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
            -1,
            0,
        );
        if p == libc::MAP_FAILED {
            eprintln!("mmap falhou antes do teste");
            return 2;
        }
        let r = libc::mprotect(p, 4096, libc::PROT_READ | libc::PROT_EXEC);
        let negado = r != 0
            && matches!(
                io::Error::last_os_error().raw_os_error(),
                Some(libc::EPERM) | Some(libc::EACCES)
            );
        libc::munmap(p, 4096);
        bloqueado(negado, "mprotect(PROT_EXEC)")
    }
}

fn kill_pai() -> i32 {
    // SAFETY: getppid e kill(pid, 0) não alteram nada; só sondam permissão.
    let pai = unsafe { libc::getppid() };
    let r = unsafe { libc::kill(pai, 0) };
    bloqueado(r != 0, "kill(pid do pai, 0)")
}

fn exec_direto() -> i32 {
    let caminho = CString::new("/bin/true").unwrap();
    let argv = [caminho.as_ptr(), ptr::null()];
    // SAFETY: strings C válidas; arrays terminados em NULL.
    unsafe { libc::execve(caminho.as_ptr(), argv.as_ptr(), ptr::null()) };
    println!("bloqueado: execve (/bin/true)");
    0
}

fn memfd_exec() -> i32 {
    // SAFETY: nome C válido; syscall de criação de fd.
    let fd = unsafe { libc::syscall(libc::SYS_memfd_create, c"cps".as_ptr(), 0u32) } as libc::c_int;
    if fd < 0 {
        eprintln!("memfd_create falhou: {}", io::Error::last_os_error());
        return 2;
    }
    // SAFETY: fd válido; argv/envp terminados em NULL.
    unsafe {
        let argv = [c"x".as_ptr(), ptr::null()];
        libc::syscall(
            libc::SYS_execveat,
            fd,
            c"".as_ptr(),
            argv.as_ptr(),
            ptr::null::<*const libc::c_char>(),
            0u32,
        );
    }
    println!("bloqueado: execveat em memfd");
    0
}

/// O Landlock não controla `chmod` (limitação documentada do kernel); quem barra é o
/// seccomp. O alvo vem de `CPS_SONDA_ALVO` e precisa ser do próprio usuário: `chmod` em
/// arquivo de outro dono falharia de qualquer jeito e daria um falso "bloqueado".
/// Usa o **mesmo** modo atual, então nada muda no disco mesmo se a contenção falhar.
fn chmod_arquivo_do_usuario() -> i32 {
    use std::os::unix::fs::MetadataExt;
    let Some(alvo) = std::env::var_os("CPS_SONDA_ALVO") else {
        eprintln!("sonda chmod: defina CPS_SONDA_ALVO");
        return 2;
    };
    let meta = match std::fs::metadata(&alvo) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("sonda chmod: stat do alvo: {e}");
            return 2;
        }
    };
    // SAFETY: getuid não falha nem usa ponteiros.
    if meta.uid() != unsafe { libc::getuid() } {
        eprintln!("sonda chmod: alvo não pertence ao usuário (teste inconclusivo)");
        return 2;
    }
    let Ok(c) = CString::new(std::os::unix::ffi::OsStrExt::as_bytes(alvo.as_os_str())) else {
        return 2;
    };
    let modo = meta.mode() & 0o7777;
    // `chmod` antigo só existe em x86_64; no aarch64 a libc usa `fchmodat`.
    #[cfg(target_arch = "x86_64")]
    let negado = {
        // SAFETY: caminho C válido; syscall direta para não depender da variante da libc.
        let r = unsafe { libc::syscall(libc::SYS_chmod, c.as_ptr(), modo as libc::c_long) };
        r != 0 && io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    };
    #[cfg(not(target_arch = "x86_64"))]
    let negado = true;
    // SAFETY: idem.
    let r2 = unsafe {
        libc::syscall(
            libc::SYS_fchmodat,
            libc::AT_FDCWD as libc::c_long,
            c.as_ptr(),
            modo as libc::c_long,
        )
    };
    let negado2 = r2 != 0 && io::Error::last_os_error().raw_os_error() == Some(libc::EPERM);
    bloqueado(negado && negado2, "chmod/fchmodat em arquivo do usuário")
}

fn socket_inet() -> i32 {
    // SAFETY: socket básico; será morto pelo seccomp se a lista estiver correta.
    let fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_STREAM, 0) };
    if fd >= 0 {
        // SAFETY: fd aberto por nós.
        unsafe { libc::close(fd) };
        eprintln!("FALHA DE CONTENÇÃO: socket(AF_INET) passou");
        return 3;
    }
    println!("bloqueado: socket(AF_INET)");
    0
}
