// @scope: read=/etc/passwd,/tmp/opencode/fase0/* write=/tmp/opencode/fase0/* net=none exec=none
// Fase 0 (descartável): ABI do Landlock em runtime, aceitação de todos os direitos
// que o plano trata (§5.3) e prova de contenção (leitura nova falha, fd aberto sobrevive).
// Zero dependências.

use std::ffi::{c_int, c_long, c_void};
use std::io::Read;
use std::os::fd::AsRawFd;

extern "C" {
    fn syscall(num: c_long, ...) -> c_long;
    fn prctl(option: c_int, ...) -> c_int;
}

const SYS_LANDLOCK_CREATE_RULESET: c_long = 444;
const SYS_LANDLOCK_RESTRICT_SELF: c_long = 446;
const LANDLOCK_CREATE_RULESET_VERSION: u32 = 1;
const PR_SET_NO_NEW_PRIVS: c_int = 38;

#[repr(C)]
struct RulesetAttr {
    handled_access_fs: u64,
    handled_access_net: u64,
    scoped: u64,
}

fn main() {
    // 1) ABI do kernel (não do header).
    // SAFETY: syscall de consulta pura, sem ponteiros.
    let abi = unsafe { syscall(SYS_LANDLOCK_CREATE_RULESET, std::ptr::null::<c_void>(), 0usize, LANDLOCK_CREATE_RULESET_VERSION) };
    if abi < 0 {
        eprintln!("consulta de ABI falhou: {}", std::io::Error::last_os_error());
        std::process::exit(1);
    }
    println!("landlock_abi={abi}");

    // 2) Direitos da §5.3: fs bits 0..=16, rede TCP, escopo sinal/abstrato.
    let attr = RulesetAttr {
        handled_access_fs: (1u64 << 17) - 1,
        handled_access_net: 0b11,
        scoped: 0b11,
    };
    // SAFETY: attr é válido com o tamanho de ABI 6+ (24 bytes).
    let ruleset = unsafe { syscall(SYS_LANDLOCK_CREATE_RULESET, &attr as *const RulesetAttr, std::mem::size_of::<RulesetAttr>(), 0u32) };
    if ruleset < 0 {
        eprintln!("create_ruleset com todos os direitos falhou: {}", std::io::Error::last_os_error());
        std::process::exit(1);
    }
    println!("create_ruleset=ok (fs=0x{:x} net=0b11 scoped=0b11)", attr.handled_access_fs);

    // fd aberto ANTES do confinamento: precisa continuar legível depois (modelo do PDF).
    let mut pre = std::fs::File::open("/tmp/opencode/fase0/copia.pdf")
        .or_else(|_| std::fs::File::open("/usr/share/doc/speex/manual.pdf"))
        .expect("abrir pdf de teste");
    let mut head = [0u8; 5];

    // SAFETY: NNP é pré-requisito do restrict_self sem CAP_SYS_ADMIN.
    if unsafe { prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) } != 0 {
        eprintln!("PR_SET_NO_NEW_PRIVS falhou: {}", std::io::Error::last_os_error());
        std::process::exit(1);
    }
    // SAFETY: ruleset fd válido; sandbox passa a valer para este processo.
    if unsafe { syscall(SYS_LANDLOCK_RESTRICT_SELF, ruleset as c_long, 0u32) } != 0 {
        eprintln!("restrict_self falhou: {}", std::io::Error::last_os_error());
        std::process::exit(1);
    }
    println!("restrict_self=ok (sem regras: tudo negado)");

    // 3) Contenção: abrir caminho novo deve falhar.
    match std::fs::File::open("/etc/passwd") {
        Ok(_) => println!("FALHA DE CONTENCAO: /etc/passwd abriu depois do restrict_self"),
        Err(e) => println!("caminho novo negado: {e}"),
    }
    // 4) fd anterior ao confinamento continua utilizável.
    match pre.read_exact(&mut head) {
        Ok(()) => println!("fd pre-existente ok: {:?}", std::str::from_utf8(&head).unwrap_or("?")),
        Err(e) => println!("FALHA: fd pre-existente ilegivel: {e}"),
    }
    let _ = pre.as_raw_fd();
}
