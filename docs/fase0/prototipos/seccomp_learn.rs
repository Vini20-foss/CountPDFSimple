// @scope: read=/etc/fonts,/usr/share/fonts,/usr/share/fontconfig,/usr/share/poppler,~/.cache/fontconfig,/usr/share/doc/**/*.pdf write=/tmp/opencode/fase0/* net=none exec=none
// Fase 0 (descartável): descoberta de allowlist seccomp sem root e sem audit.
// Filtro: arch x86_64 + allowlist; o que não está na lista dispara SIGSYS;
// o handler registra si_syscall e a chamada volta com ENOSYS, então o render segue.
// Se o hash final bater com o baseline sem confinamento, a allowlist é suficiente.

use std::ffi::{c_char, c_int, c_long, c_void, CString};
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicUsize, Ordering};

#[repr(C)]
struct GError {
    domain: u32,
    code: c_int,
    message: *mut c_char,
}

#[repr(C, packed)]
struct PathBeneath {
    allowed_access: u64,
    parent_fd: i32,
}

#[repr(C)]
struct RulesetAttr {
    handled_access_fs: u64,
    handled_access_net: u64,
    scoped: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct SockFilter {
    code: u16,
    jt: u8,
    jf: u8,
    k: u32,
}

#[repr(C)]
struct SockFprog {
    len: u16,
    filter: *const SockFilter,
}

#[repr(C)]
struct SigAction {
    handler: usize,
    mask: [u64; 16],
    flags: c_int,
    restorer: usize,
}

#[link(name = "poppler-glib")]
extern "C" {
    fn poppler_document_new_from_fd(fd: c_int, password: *const c_char, error: *mut *mut GError) -> *mut c_void;
    fn poppler_document_get_page(doc: *mut c_void, index: c_int) -> *mut c_void;
    fn poppler_page_get_size(page: *mut c_void, w: *mut f64, h: *mut f64);
    fn poppler_page_render(page: *mut c_void, cr: *mut c_void);
}

#[link(name = "gobject-2.0")]
extern "C" {
    fn g_object_unref(obj: *mut c_void);
}

#[link(name = "fontconfig")]
extern "C" {
    fn FcInit() -> c_int;
}

#[link(name = "cairo")]
extern "C" {
    fn cairo_image_surface_create(format: c_int, w: c_int, h: c_int) -> *mut c_void;
    fn cairo_create(surface: *mut c_void) -> *mut c_void;
    fn cairo_set_source_rgb(cr: *mut c_void, r: f64, g: f64, b: f64);
    fn cairo_paint(cr: *mut c_void);
    fn cairo_destroy(cr: *mut c_void);
    fn cairo_surface_destroy(s: *mut c_void);
    fn cairo_surface_flush(s: *mut c_void);
    fn cairo_image_surface_get_data(s: *mut c_void) -> *mut u8;
    fn cairo_image_surface_get_stride(s: *mut c_void) -> c_int;
}

extern "C" {
    fn syscall(num: c_long, ...) -> c_long;
    fn prctl(option: c_int, ...) -> c_int;
    fn open(path: *const c_char, flags: c_int, ...) -> c_int;
    fn close(fd: c_int) -> c_int;
    fn sigaction(sig: c_int, act: *const SigAction, old: *mut SigAction) -> c_int;
}

// ---- Landlock ----
const LL_CREATE_RULESET: c_long = 444;
const LL_ADD_RULE: c_long = 445;
const LL_RESTRICT_SELF: c_long = 446;
const LL_RULE_PATH_BENEATH: u32 = 1;
const O_PATH_CLOEXEC_DIR: c_int = 0o10000000 | 0o2000000 | 0o200000;
const ACCESS_READ: u64 = (1 << 2) | (1 << 3);
const ALLOWED_DIRS: &[&str] = &[
    "/usr/share/fonts",
    "/etc/fonts",
    "/usr/share/fontconfig",
    "/usr/share/poppler",
    "/home/error/.cache/fontconfig",
    "/home/error/.config/fontconfig",
];

// ---- seccomp ----
const PR_SET_NO_NEW_PRIVS: c_int = 38;
const PR_SET_SECCOMP: c_int = 22;
const SECCOMP_MODE_FILTER: c_int = 2;
const BPF_LD_W_ABS: u16 = 0x20;
const BPF_JEQ_K: u16 = 0x15;
const BPF_RET_K: u16 = 0x06;
const RET_KILL_PROCESS: u32 = 0x8000_0000;
const RET_TRAP: u32 = 0x0003_0000;
const RET_ALLOW: u32 = 0x7fff_0000;
const AUDIT_ARCH_X86_64: u32 = 0xc000_003e;
const SIGSYS_NR: c_int = 31;
const SA_SIGINFO: c_int = 4;

// Estimativa inicial do plano (§5.4), deliberadamente mínima.
const ALLOWLIST: &[u32] = &[
    0,   // read
    21,  // access
    39,  // getpid
    1,   // write
    3,   // close
    5,   // fstat
    8,   // lseek
    9,   // mmap
    10,  // mprotect
    11,  // munmap
    12,  // brk
    13,  // rt_sigaction
    14,  // rt_sigprocmask
    15,  // rt_sigreturn
    17,  // pread64
    24,  // sched_yield
    60,  // exit
    72,  // fcntl
    77,  // ftruncate
    87,  // unlink
    89,  // readlink
    90,  // chmod
    110, // getppid
    138, // fstatfs
    79,  // getcwd
    202, // futex
    204, // sched_getaffinity
    217, // getdents64
    228, // clock_gettime
    231, // exit_group
    257, // openat
    262, // newfstatat
    302, // prlimit64
    318, // getrandom
    319, // memfd_create
    332, // statx
];

const SEEN_CAP: usize = 512;
static mut SEEN: [i32; SEEN_CAP] = [0; SEEN_CAP];
static SEEN_LEN: AtomicUsize = AtomicUsize::new(0);

extern "C" fn on_sigsys(_sig: c_int, info: *mut c_void, _ctx: *mut c_void) {
    if info.is_null() {
        return;
    }
    // siginfo_t em x86_64/glibc: si_syscall fica no offset 24 do bloco _sigsys.
    // SAFETY: info aponta para siginfo_t válido do kernel; leitura alinhada-agnóstica.
    let nr = unsafe { core::ptr::read_unaligned((info as *const u8).add(24) as *const i32) };
    let i = SEEN_LEN.fetch_add(1, Ordering::Relaxed);
    if i < SEEN_CAP {
        // SAFETY: escrita em slot único dentro do limite; handler é serializado por sinal.
        unsafe { SEEN[i] = nr };
    }
}

fn nome(nr: i32) -> &'static str {
    match nr {
        0 => "read", 1 => "write", 2 => "open", 3 => "close", 4 => "stat", 5 => "fstat",
        7 => "poll", 8 => "lseek", 9 => "mmap", 10 => "mprotect", 11 => "munmap", 12 => "brk",
        13 => "rt_sigaction", 14 => "rt_sigprocmask", 15 => "rt_sigreturn", 16 => "ioctl",
        17 => "pread64", 21 => "access", 24 => "sched_yield", 25 => "mremap", 28 => "madvise",
        35 => "nanosleep", 39 => "getpid", 56 => "clone", 60 => "exit", 63 => "uname",
        72 => "fcntl", 77 => "ftruncate", 79 => "getcwd", 80 => "chdir", 89 => "readlink",
        102 => "getuid", 107 => "geteuid", 110 => "getppid", 131 => "sigaltstack",
        137 => "statfs", 158 => "arch_prctl", 186 => "gettid", 202 => "futex",
        204 => "sched_getaffinity", 217 => "getdents64", 218 => "set_tid_address",
        228 => "clock_gettime", 231 => "exit_group", 232 => "epoll_wait", 233 => "epoll_ctl",
        234 => "tgkill", 257 => "openat", 262 => "newfstatat", 267 => "readlinkat",
        269 => "faccessat", 273 => "set_robust_list", 281 => "epoll_pwait",
        291 => "epoll_create1", 302 => "prlimit64", 318 => "getrandom", 319 => "memfd_create",
        332 => "statx", 334 => "rseq", 435 => "clone3", 437 => "openat2", 441 => "epoll_pwait2",
        _ => "?",
    }
}

fn add_read_rule(ruleset: c_int, dir: &str) -> std::io::Result<()> {
    let c = CString::new(dir).unwrap();
    // SAFETY: path C válido, flags fixas.
    let fd = unsafe { open(c.as_ptr(), O_PATH_CLOEXEC_DIR, 0) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    let rule = PathBeneath { allowed_access: ACCESS_READ, parent_fd: fd };
    // SAFETY: rule válida; fd aberto.
    let rc = unsafe { syscall(LL_ADD_RULE, ruleset as c_long, LL_RULE_PATH_BENEATH as c_long, &rule as *const PathBeneath, 0u32) };
    // SAFETY: fd aberto acima.
    unsafe { close(fd) };
    if rc != 0 { return Err(std::io::Error::last_os_error()); }
    Ok(())
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes { h ^= b as u64; h = h.wrapping_mul(0x100_0000_01b3); }
    h
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 { eprintln!("uso: {} <pdf>", args[0]); std::process::exit(2); }
    let file = std::fs::File::open(&args[1]).expect("abrir pdf");

    // 1) Landlock (ambiente igual ao do protótipo anterior).
    let attr = RulesetAttr { handled_access_fs: (1u64 << 17) - 1, handled_access_net: 0b11, scoped: 0b11 };
    // SAFETY: atributos válidos.
    let ruleset = unsafe { syscall(LL_CREATE_RULESET, &attr as *const RulesetAttr, std::mem::size_of::<RulesetAttr>(), 0u32) } as c_int;
    if ruleset < 0 { eprintln!("create_ruleset: {}", std::io::Error::last_os_error()); std::process::exit(1); }
    let mut n = 0;
    for d in ALLOWED_DIRS {
        if add_read_rule(ruleset, d).is_ok() { n += 1; }
    }
    println!("landlock_regras={n}");
    // SAFETY: NNP antes do restrict_self (e exigido também pelo seccomp).
    if unsafe { prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) } != 0 { eprintln!("nnp falhou"); std::process::exit(1); }
    // SAFETY: ruleset válido.
    if unsafe { syscall(LL_RESTRICT_SELF, ruleset as c_long, 0u32) } != 0 { eprintln!("restrict_self falhou"); std::process::exit(1); }
    // SAFETY: fd não é mais necessário.
    unsafe { close(ruleset) };

    // 2) Handler de SIGSYS.
    let act = SigAction { handler: on_sigsys as usize, mask: [0; 16], flags: SA_SIGINFO, restorer: 0 };
    // SAFETY: handler com assinatura correta; sigaction copia a estrutura.
    if unsafe { sigaction(SIGSYS_NR, &act, std::ptr::null_mut()) } != 0 { eprintln!("sigaction: {}", std::io::Error::last_os_error()); std::process::exit(1); }

    // 3) Filtro BPF.
    // FASE0_ONLY=<nr>: trap só nessa syscall, resto liberado (mede uso).
    let only: Option<u32> = std::env::var("FASE0_ONLY").ok().and_then(|s| s.parse().ok());
    let mut prog: Vec<SockFilter> = Vec::new();
    prog.push(SockFilter { code: BPF_LD_W_ABS, jt: 0, jf: 0, k: 4 }); // arch
    prog.push(SockFilter { code: BPF_JEQ_K, jt: 1, jf: 0, k: AUDIT_ARCH_X86_64 });
    prog.push(SockFilter { code: BPF_RET_K, jt: 0, jf: 0, k: RET_KILL_PROCESS });
    prog.push(SockFilter { code: BPF_LD_W_ABS, jt: 0, jf: 0, k: 0 }); // nr
    match only {
        Some(nr) => {
            prog.push(SockFilter { code: BPF_JEQ_K, jt: 0, jf: 1, k: nr });
            prog.push(SockFilter { code: BPF_RET_K, jt: 0, jf: 0, k: RET_TRAP });
            prog.push(SockFilter { code: BPF_RET_K, jt: 0, jf: 0, k: RET_ALLOW });
        }
        None => {
            for nr in ALLOWLIST {
                prog.push(SockFilter { code: BPF_JEQ_K, jt: 0, jf: 1, k: *nr });
                prog.push(SockFilter { code: BPF_RET_K, jt: 0, jf: 0, k: RET_ALLOW });
            }
            prog.push(SockFilter { code: BPF_RET_K, jt: 0, jf: 0, k: RET_TRAP });
        }
    }
    let fprog = SockFprog { len: prog.len() as u16, filter: prog.as_ptr() };
    // SAFETY: programa bem formado; memória viva durante a chamada.
    if unsafe { prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &fprog as *const SockFprog) } != 0 {
        eprintln!("set_seccomp: {}", std::io::Error::last_os_error());
        std::process::exit(1);
    }
    println!("seccomp_ativo allow={} insns={}", ALLOWLIST.len(), prog.len());

    // 4) Controles opcionais (FASE0_CONTROLS=1): provam que o detector detecta.
    if std::env::var_os("FASE0_CONTROLS").is_some() {
    // SAFETY: syscalls de leitura inofensiva.
    unsafe {
        let t0 = SEEN_LEN.load(Ordering::Relaxed);
        let r39 = syscall(39); // getpid
        let t1 = SEEN_LEN.load(Ordering::Relaxed);
        let r162 = syscall(162); // sync (perigosa, só teste)
        let t2 = SEEN_LEN.load(Ordering::Relaxed);
        let r110 = syscall(110); // getppid
        let t3 = SEEN_LEN.load(Ordering::Relaxed);
        println!("controle getpid={r39} traps={t0}->{t1}");
        println!("controle sync={r162} traps={t1}->{t2}");
        println!("controle getppid={r110} traps={t2}->{t3}");
    }
    }

    // 5) Fontconfig + render, agora sob Landlock + seccomp.
    // SAFETY: FcInit sem argumentos.
    let fc = unsafe { FcInit() };
    println!("fcinit={fc}");
    let fd = file.as_raw_fd();
    let mut err: *mut GError = std::ptr::null_mut();
    // SAFETY: fd válido; poppler assume a posse.
    let doc = unsafe { poppler_document_new_from_fd(fd, std::ptr::null(), &mut err) };
    if doc.is_null() { eprintln!("abrir por fd falhou"); std::process::exit(1); }
    std::mem::forget(file);
    // SAFETY: doc válido.
    let page = unsafe { poppler_document_get_page(doc, 0) };
    let (mut w, mut h) = (0.0f64, 0.0f64);
    // SAFETY: page válida.
    unsafe { poppler_page_get_size(page, &mut w, &mut h) };
    let (px, py) = (w.ceil() as c_int, h.ceil() as c_int);
    let hash;
    // SAFETY: sequência criar/usar/destruir.
    unsafe {
        let surface = cairo_image_surface_create(0, px, py);
        let cr = cairo_create(surface);
        cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
        cairo_paint(cr);
        poppler_page_render(page, cr);
        cairo_destroy(cr);
        cairo_surface_flush(surface);
        let data = cairo_image_surface_get_data(surface);
        let stride = cairo_image_surface_get_stride(surface);
        hash = fnv1a(std::slice::from_raw_parts(data, stride as usize * py as usize));
        cairo_surface_destroy(surface);
        g_object_unref(page);
        g_object_unref(doc);
    }
    println!("hash={hash:016x} px={px}x{py}");

    // 6) Relatório dos sinalizados (dedup, ordem de aparição).
    let len = SEEN_LEN.load(Ordering::Relaxed).min(SEEN_CAP);
    let mut vistos: Vec<i32> = Vec::new();
    for i in 0..len {
        // SAFETY: slots preenchidos pelo handler até len.
        let nr = unsafe { SEEN[i] };
        if !vistos.contains(&nr) { vistos.push(nr); }
    }
    println!("trap_count={len}");
    for nr in &vistos { println!("trap nr={nr} ({})", nome(*nr)); }
}
