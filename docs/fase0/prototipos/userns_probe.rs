// @scope: read=/proc/net/dev,/proc/self/status write=/tmp/opencode/fase0/* net=none exec=none
// Fase 0 (descartável): unshare(CLONE_NEWUSER|CLONE_NEWNET|CLONE_NEWIPC) sem privilégio,
// rede vazia e IPC SysV isolado. Zero dependências.

use std::ffi::{c_int, c_long, c_void};

extern "C" {
    fn syscall(num: c_long, ...) -> c_long;
    fn socket(domain: c_int, ty: c_int, protocol: c_int) -> c_int;
    fn connect(fd: c_int, addr: *const c_void, len: u32) -> c_int;
}

const SYS_UNSHARE: c_long = 272;
const CLONE_NEWUSER: c_long = 0x1000_0000;
const CLONE_NEWNET: c_long = 0x4000_0000;
const CLONE_NEWIPC: c_long = 0x0800_0000;

#[repr(C)]
struct SockAddrIn {
    family: u16,
    port: u16,
    addr: u32,
    zero: [u8; 8],
}

fn main() {
    // SAFETY: unshare sem ponteiros; flags fixas.
    let rc = unsafe { syscall(SYS_UNSHARE, CLONE_NEWUSER | CLONE_NEWNET | CLONE_NEWIPC) };
    if rc != 0 {
        println!("unshare falhou: {}", std::io::Error::last_os_error());
        std::process::exit(1);
    }
    println!("unshare=ok");

    match std::fs::read_to_string("/proc/net/dev") {
        Ok(s) => {
            let ifaces: Vec<&str> = s
                .lines()
                .filter(|l| l.contains(':'))
                .map(|l| l.split(':').next().unwrap_or("").trim())
                .collect();
            println!("interfaces={ifaces:?}");
        }
        Err(e) => println!("ler /proc/net/dev: {e}"),
    }

    // IPv4 loopback porta 1 e 1.1.1.1:80 — em netns vazio não deve haver rota.
    for (nome, ip) in [("127.0.0.1:1", 0x0100_007f_u32), ("1.1.1.1:80", 0x0101_0101_u32)] {
        // SAFETY: socket AF_INET básico; endereço na pilha com tamanho correto.
        unsafe {
            let fd = socket(2, 1, 0);
            if fd < 0 {
                println!("{nome}: socket falhou: {}", std::io::Error::last_os_error());
                continue;
            }
            let sin = SockAddrIn { family: 2, port: 1u16.to_be(), addr: ip.to_be(), zero: [0; 8] };
            let r = connect(fd, &sin as *const SockAddrIn as *const c_void, 16);
            println!("{nome}: connect={r} {}", if r != 0 { std::io::Error::last_os_error().to_string() } else { "CONECTOU".into() });
        }
    }
}
