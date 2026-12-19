//! Confinamento Linux, aplicado pelo próprio renderizador.
//!
//! Ordem: higiene do processo → Landlock → seccomp. Tudo falha fechado: se um passo
//! obrigatório falhar, o renderizador não deve abrir documento nenhum.

use std::ffi::c_void;
use std::io;
use std::os::fd::RawFd;

// ---- arquitetura ----
// O filtro seccomp só foi revisado para estas duas; em outra, melhor não compilar do que
// rodar sem filtro ou com números errados.
#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
compile_error!("confinamento: filtro seccomp revisado só para x86_64 e aarch64");

/// `AUDIT_ARCH_*` da arquitetura alvo (`linux/audit.h`): EM_* | 64BIT | LE.
#[cfg(target_arch = "x86_64")]
const AUDIT_ARCH_ATUAL: u32 = 0xc000_003e;
#[cfg(target_arch = "aarch64")]
const AUDIT_ARCH_ATUAL: u32 = 0xc000_00b7;

// ---- números de syscall: da `libc` da arquitetura alvo, nunca literais de x86_64 ----
const SYS_LANDLOCK_CREATE_RULESET: libc::c_long = libc::SYS_landlock_create_ruleset;
const SYS_LANDLOCK_ADD_RULE: libc::c_long = libc::SYS_landlock_add_rule;
const SYS_LANDLOCK_RESTRICT_SELF: libc::c_long = libc::SYS_landlock_restrict_self;
const SYS_SECCOMP: libc::c_long = libc::SYS_seccomp;
const SYS_CLONE3: u32 = libc::SYS_clone3 as u32;
const SYS_CLONE: u32 = libc::SYS_clone as u32;
const SYS_MPROTECT: u32 = libc::SYS_mprotect as u32;
const SYS_MMAP: u32 = libc::SYS_mmap as u32;
const LANDLOCK_CREATE_RULESET_VERSION: u32 = 1;
const LANDLOCK_RULE_PATH_BENEATH: u32 = 1;

const LANDLOCK_RESTRICT_SELF_LOG_NEW_EXEC_ON: u32 = 1 << 1;
const SECCOMP_SET_MODE_FILTER: u32 = 1;
const SECCOMP_FILTER_FLAG_TSYNC: u32 = 1;

const PR_SET_PDEATHSIG: libc::c_int = 1;
const PR_SET_DUMPABLE: libc::c_int = 4;
const PR_SET_NO_NEW_PRIVS: libc::c_int = 38;

// Valores da libc: `O_DIRECTORY` é 0o200000 em x86_64 mas 0o40000 em aarch64 (onde
// 0o200000 é `O_DIRECT`). O literal antigo de x86_64 abriria com o flag errado no ARM.
const O_PATH_CLOEXEC_DIR: libc::c_int = libc::O_PATH | libc::O_CLOEXEC | libc::O_DIRECTORY;

// Landlock: todos os direitos de fs conhecidos por este código (ABI 9+, bits 0..=16).
const FS_TODOS: u64 = (1u64 << 17) - 1;

/// Direitos de fs que uma ABI conhece. Pedir um bit que o kernel não conhece faz
/// `landlock_create_ruleset` falhar com `EINVAL` — e o renderizador, que falha fechado,
/// não subiria em kernels mais antigos (Debian 13: 6.12/ABI 6; Ubuntu 24.04: ABI 4).
/// ABI 1: bits 0..=12 · 2: +REFER(13) · 3: +TRUNCATE(14) · 5: +IOCTL_DEV(15) ·
/// 9: +RESOLVE_UNIX(16). Fonte: `linux/landlock.h`.
fn direitos_fs(abi: i32) -> u64 {
    let bits = match abi {
        ..=0 => return 0,
        1 => 13,
        2 => 14,
        3 | 4 => 15,
        5..=8 => 16,
        _ => return FS_TODOS,
    };
    (1u64 << bits) - 1
}
const ACCESS_LEITURA: u64 = (1 << 2) | (1 << 3); // READ_FILE | READ_DIR

// seccomp
const BPF_LD_W_ABS: u16 = 0x20;
const BPF_JEQ_K: u16 = 0x15;
const BPF_AND_K: u16 = 0x54;
const BPF_RET_K: u16 = 0x06;
const RET_KILL_PROCESS: u32 = 0x8000_0000;
const RET_ALLOW: u32 = 0x7fff_0000;
const RET_ERRNO: u32 = 0x0005_0000;
const CLONE_THREAD: u32 = 0x0001_0000;
const PROT_EXEC: u32 = 4;
const EPERM: u32 = libc::EPERM as u32;
const ENOSYS: u32 = libc::ENOSYS as u32;

/// Syscalls que o renderizador precisa (medidas na fase 0, mais socket/pthreads), comuns a
/// x86_64 e aarch64.
const PERMITIDAS_COMUNS: &[u32] = &[
    libc::SYS_read as u32,
    libc::SYS_write as u32,
    libc::SYS_close as u32,
    libc::SYS_fstat as u32,
    libc::SYS_lseek as u32,
    libc::SYS_munmap as u32,
    libc::SYS_brk as u32,
    libc::SYS_rt_sigaction as u32,
    libc::SYS_rt_sigprocmask as u32,
    libc::SYS_rt_sigreturn as u32,
    libc::SYS_pread64 as u32,
    libc::SYS_sched_yield as u32,
    libc::SYS_mremap as u32,
    libc::SYS_madvise as u32,
    libc::SYS_getpid as u32,
    libc::SYS_readv as u32,
    libc::SYS_writev as u32,
    libc::SYS_sendmsg as u32,
    libc::SYS_recvmsg as u32,
    libc::SYS_exit as u32,
    libc::SYS_fcntl as u32,
    libc::SYS_gettimeofday as u32,
    libc::SYS_getrlimit as u32,
    libc::SYS_getuid as u32,
    libc::SYS_getgid as u32,
    libc::SYS_geteuid as u32,
    libc::SYS_getegid as u32,
    libc::SYS_ftruncate as u32,
    libc::SYS_getcwd as u32,
    libc::SYS_getppid as u32,
    libc::SYS_statfs as u32,
    libc::SYS_fstatfs as u32,
    libc::SYS_gettid as u32,
    libc::SYS_futex as u32,
    libc::SYS_sched_getaffinity as u32,
    libc::SYS_getdents64 as u32,
    libc::SYS_set_tid_address as u32,
    libc::SYS_clock_gettime as u32,
    libc::SYS_clock_getres as u32,
    libc::SYS_exit_group as u32,
    libc::SYS_tgkill as u32,
    libc::SYS_openat as u32,
    libc::SYS_newfstatat as u32,
    libc::SYS_readlinkat as u32,
    libc::SYS_faccessat as u32,
    libc::SYS_ppoll as u32,
    libc::SYS_set_robust_list as u32,
    libc::SYS_prlimit64 as u32,
    libc::SYS_getrandom as u32,
    libc::SYS_memfd_create as u32,
    libc::SYS_statx as u32,
    libc::SYS_rseq as u32,
    libc::SYS_faccessat2 as u32,
];

/// Variantes antigas que só existem em x86_64 (no aarch64 a libc usa as `*at`).
#[cfg(target_arch = "x86_64")]
const PERMITIDAS_LEGADO: &[u32] = &[
    libc::SYS_poll as u32,
    libc::SYS_access as u32,
    libc::SYS_unlink as u32,
    libc::SYS_readlink as u32,
];
#[cfg(target_arch = "aarch64")]
const PERMITIDAS_LEGADO: &[u32] = &[];

fn permitidas() -> impl Iterator<Item = u32> {
    PERMITIDAS_COMUNS.iter().chain(PERMITIDAS_LEGADO).copied()
}

/// Syscalls que matam o processo se tentadas (defesa em profundidade; Landlock já barra parte).
const PROIBIDAS_KILL_COMUNS: &[u32] = &[
    libc::SYS_socket as u32,
    libc::SYS_connect as u32,
    libc::SYS_accept as u32,
    libc::SYS_bind as u32,
    libc::SYS_listen as u32,
    libc::SYS_socketpair as u32,
    libc::SYS_execve as u32,
    libc::SYS_ptrace as u32,
    libc::SYS_personality as u32,
    libc::SYS_pivot_root as u32,
    libc::SYS_mount as u32,
    libc::SYS_umount2 as u32,
    libc::SYS_init_module as u32,
    libc::SYS_kexec_load as u32,
    libc::SYS_keyctl as u32,
    libc::SYS_perf_event_open as u32,
    libc::SYS_open_by_handle_at as u32,
    libc::SYS_setns as u32,
    libc::SYS_process_vm_readv as u32,
    libc::SYS_process_vm_writev as u32,
    libc::SYS_finit_module as u32,
    libc::SYS_bpf as u32,
    libc::SYS_execveat as u32,
    libc::SYS_userfaultfd as u32,
    libc::SYS_unshare as u32,
    libc::SYS_io_uring_setup as u32,
    libc::SYS_io_uring_enter as u32,
    libc::SYS_io_uring_register as u32,
    libc::SYS_open_tree as u32,
    libc::SYS_move_mount as u32,
    libc::SYS_fsopen as u32,
    libc::SYS_fsconfig as u32,
    libc::SYS_fsmount as u32,
    libc::SYS_fspick as u32,
    libc::SYS_close_range as u32, // já usado antes do filtro; bloquear depois
    libc::SYS_pidfd_getfd as u32,
    libc::SYS_mount_setattr as u32,
];

#[cfg(target_arch = "x86_64")]
const PROIBIDAS_KILL_LEGADO: &[u32] = &[libc::SYS_fork as u32, libc::SYS_vfork as u32];
#[cfg(target_arch = "aarch64")]
const PROIBIDAS_KILL_LEGADO: &[u32] = &[];

fn proibidas_kill() -> impl Iterator<Item = u32> {
    PROIBIDAS_KILL_COMUNS
        .iter()
        .chain(PROIBIDAS_KILL_LEGADO)
        .copied()
}

#[repr(C)]
struct RulesetAttr {
    handled_access_fs: u64,
    handled_access_net: u64,
    scoped: u64,
}

#[repr(C, packed)]
struct PathBeneath {
    allowed_access: u64,
    parent_fd: i32,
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

#[derive(Debug)]
pub struct ErroConfinamento(pub String);

impl std::fmt::Display for ErroConfinamento {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for ErroConfinamento {}

impl From<io::Error> for ErroConfinamento {
    fn from(e: io::Error) -> Self {
        ErroConfinamento(e.to_string())
    }
}

pub struct Relatorio {
    pub landlock_abi: i32,
    pub regras_leitura: usize,
    pub instrucoes: usize,
}

fn jeq(k: u32, jt: u8, jf: u8) -> SockFilter {
    SockFilter {
        code: BPF_JEQ_K,
        jt,
        jf,
        k,
    }
}

fn ret(k: u32) -> SockFilter {
    SockFilter {
        code: BPF_RET_K,
        jt: 0,
        jf: 0,
        k,
    }
}

fn ld(offset: u32) -> SockFilter {
    SockFilter {
        code: BPF_LD_W_ABS,
        jt: 0,
        jf: 0,
        k: offset,
    }
}

fn and(k: u32) -> SockFilter {
    SockFilter {
        code: BPF_AND_K,
        jt: 0,
        jf: 0,
        k,
    }
}

/// Programa BPF: arch, lista de morte, clone3→ENOSYS, clone/mprotect com filtro de argumento,
/// allowlist e, por fim, `EPERM` como padrão.
fn programa() -> Vec<SockFilter> {
    let mut p =
        Vec::with_capacity(4 + proibidas_kill().count() * 2 + 20 + permitidas().count() * 2);
    p.push(ld(4));
    p.push(jeq(AUDIT_ARCH_ATUAL, 1, 0));
    p.push(ret(RET_KILL_PROCESS));
    p.push(ld(0));

    for nr in proibidas_kill() {
        p.push(jeq(nr, 0, 1));
        p.push(ret(RET_KILL_PROCESS));
    }

    // clone3 não expõe as flags sem ler memória; ENOSYS faz a libc cair para clone().
    p.push(jeq(SYS_CLONE3, 0, 1));
    p.push(ret(RET_ERRNO | ENOSYS));

    // mmap: só sem PROT_EXEC (offset de args[2] = 16 + 16).
    p.push(jeq(SYS_MMAP, 0, 5));
    p.push(ld(32));
    p.push(and(PROT_EXEC));
    p.push(jeq(0, 0, 1));
    p.push(ret(RET_ALLOW));
    p.push(ret(RET_ERRNO | EPERM));

    // mprotect: só sem PROT_EXEC (offset de args[2] = 16 + 16).
    p.push(jeq(SYS_MPROTECT, 0, 5));
    p.push(ld(32));
    p.push(and(PROT_EXEC));
    p.push(jeq(0, 0, 1));
    p.push(ret(RET_ALLOW));
    p.push(ret(RET_ERRNO | EPERM));

    // clone: só com CLONE_THREAD (offset de args[0] = 16).
    p.push(jeq(SYS_CLONE, 0, 5));
    p.push(ld(16));
    p.push(and(CLONE_THREAD));
    p.push(jeq(CLONE_THREAD, 0, 1));
    p.push(ret(RET_ALLOW));
    p.push(ret(RET_ERRNO | EPERM));

    for nr in permitidas() {
        p.push(jeq(nr, 0, 1));
        p.push(ret(RET_ALLOW));
    }
    p.push(ret(RET_ERRNO | EPERM));
    p
}

/// O que muda entre os processos confinados: pastas de leitura e limites. O filtro seccomp e
/// a higiene são os mesmos para todos.
#[derive(Debug, Clone)]
pub struct Perfil {
    /// Pastas liberadas para leitura (Landlock). As que não existem são puladas.
    pub leitura: Vec<String>,
    /// `RLIMIT_AS`, em bytes.
    pub memoria: u64,
    /// `RLIMIT_CPU`, em segundos de CPU acumulados.
    pub cpu_segundos: u64,
    /// `RLIMIT_FSIZE`, em bytes (vale também para `ftruncate` de memfd).
    pub tamanho_arquivo: u64,
}

impl Perfil {
    /// Renderizador: fontes, fontconfig e dados do poppler; 2 GiB; 300 s de CPU.
    pub fn renderizador() -> Self {
        let home = std::env::var("HOME").unwrap_or_default();
        let mut leitura = vec![
            "/usr/share/fonts".to_string(),
            "/etc/fonts".to_string(),
            "/usr/share/fontconfig".to_string(),
            "/usr/share/poppler".to_string(),
        ];
        if !home.is_empty() {
            leitura.push(format!("{home}/.cache/fontconfig"));
            leitura.push(format!("{home}/.config/fontconfig"));
        }
        Perfil {
            leitura,
            memoria: 2 * 1024 * 1024 * 1024,
            cpu_segundos: 300,
            tamanho_arquivo: 512 * 1024 * 1024,
        }
    }

    /// Voz própria (`cps-voz`): só a pasta de dados da voz. O motor usa poucos MB e
    /// sintetiza ~1000× mais rápido que a fala (fase 0), então os limites são apertados.
    pub fn voz(dados: &str) -> Self {
        Perfil {
            leitura: vec![dados.to_string()],
            memoria: 512 * 1024 * 1024,
            cpu_segundos: 120,
            tamanho_arquivo: 16 * 1024 * 1024,
        }
    }
}

fn higiene(perfil: &Perfil) -> Result<(), ErroConfinamento> {
    // fechar tudo acima de 3 (socket do protocolo fica em 3)
    // SAFETY: syscall sem ponteiros; intervalo válido.
    let rc = unsafe { libc::syscall(libc::SYS_close_range, 4u32, u32::MAX, 0u32) };
    if rc != 0 {
        return Err(io::Error::last_os_error().into());
    }
    // SAFETY: caminho C válido e terminado.
    let raiz = c"/";
    if unsafe { libc::chdir(raiz.as_ptr()) } != 0 {
        return Err(io::Error::last_os_error().into());
    }
    // SAFETY: strings C válidas.
    let setenv_rc = unsafe { libc::setenv(c"PWD".as_ptr(), c"/".as_ptr(), 1) };
    if setenv_rc != 0 {
        return Err(io::Error::last_os_error().into());
    }
    // SAFETY: prctl sem ponteiros.
    if unsafe { libc::prctl(PR_SET_DUMPABLE, 0, 0, 0, 0) } != 0 {
        return Err(io::Error::last_os_error().into());
    }
    // SAFETY: idem.
    if unsafe { libc::prctl(PR_SET_PDEATHSIG, libc::SIGKILL, 0, 0, 0) } != 0 {
        return Err(io::Error::last_os_error().into());
    }

    // Limites que não atrapalham o memfd (FSIZE cobre bitmap, não zero — ver docs/radar).
    let limites: &[(u32, u64)] = &[
        (libc::RLIMIT_AS, perfil.memoria),
        (libc::RLIMIT_CPU, perfil.cpu_segundos),
        (libc::RLIMIT_FSIZE, perfil.tamanho_arquivo),
        (libc::RLIMIT_NOFILE, 32),
        (libc::RLIMIT_CORE, 0),
    ];
    for (recurso, valor) in limites {
        let rl = libc::rlimit {
            rlim_cur: *valor,
            rlim_max: *valor,
        };
        // SAFETY: ponteiro para rlimit vivo.
        if unsafe { libc::setrlimit(*recurso, &rl) } != 0 {
            return Err(io::Error::last_os_error().into());
        }
    }
    Ok(())
}

fn adicionar_regra(ruleset: RawFd, dir: &str) -> io::Result<()> {
    let c =
        std::ffi::CString::new(dir).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    // SAFETY: caminho C válido, flags fixas.
    let fd = unsafe { libc::open(c.as_ptr(), O_PATH_CLOEXEC_DIR) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let regra = PathBeneath {
        allowed_access: ACCESS_LEITURA,
        parent_fd: fd,
    };
    // SAFETY: estrutura válida para PATH_BENEATH; fd recém-aberto.
    let rc = unsafe {
        libc::syscall(
            SYS_LANDLOCK_ADD_RULE,
            ruleset as libc::c_long,
            LANDLOCK_RULE_PATH_BENEATH as libc::c_long,
            &regra as *const PathBeneath,
            0u32,
        )
    };
    // SAFETY: fd aberto acima.
    unsafe { libc::close(fd) };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn abi_landlock() -> i32 {
    // SAFETY: consulta sem ponteiros.
    let abi = unsafe {
        libc::syscall(
            SYS_LANDLOCK_CREATE_RULESET,
            std::ptr::null::<c_void>(),
            0usize,
            LANDLOCK_CREATE_RULESET_VERSION,
        )
    };
    abi as i32
}

fn landlock(dirs: &[String]) -> Result<(i32, usize), ErroConfinamento> {
    landlock_para_abi(abi_landlock(), dirs)
}

/// Monta o ruleset como se o kernel tivesse a ABI `abi`. Em produção `abi` é a do kernel;
/// nos testes, uma ABI menor simula Debian/Ubuntu num kernel novo (que aceita subconjuntos).
fn landlock_para_abi(abi: i32, dirs: &[String]) -> Result<(i32, usize), ErroConfinamento> {
    if abi < 4 {
        return Err(ErroConfinamento(format!("Landlock ABI {abi} < 4")));
    }
    let scoped = if abi >= 6 { 0b11 } else { 0 };
    let attr = RulesetAttr {
        handled_access_fs: direitos_fs(abi),
        handled_access_net: 0b11,
        scoped,
    };
    // ABI 4/5 não conhece `scoped`: passar 24 bytes pode dar E2BIG. O tamanho
    // acompanha o que o kernel declara suportar em vez de assumir o struct atual.
    let tamanho_attr = if abi >= 6 {
        std::mem::size_of::<RulesetAttr>()
    } else {
        std::mem::size_of::<u64>() * 2
    };
    // SAFETY: atributos válidos; tamanho de acordo com a ABI.
    let ruleset = unsafe {
        libc::syscall(
            SYS_LANDLOCK_CREATE_RULESET,
            &attr as *const RulesetAttr,
            tamanho_attr,
            0u32,
        )
    } as RawFd;
    if ruleset < 0 {
        return Err(io::Error::last_os_error().into());
    }

    let mut regras = 0;
    for dir in dirs {
        match adicionar_regra(ruleset, dir) {
            Ok(()) => regras += 1,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => {
                // SAFETY: fd do ruleset ainda aberto.
                unsafe { libc::close(ruleset) };
                return Err(ErroConfinamento(format!("regra Landlock {dir}: {e}")));
            }
        }
    }

    // SAFETY: NNP é pré-requisito de restrict_self sem privilégio.
    if unsafe { libc::prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) } != 0 {
        // SAFETY: idem.
        unsafe { libc::close(ruleset) };
        return Err(io::Error::last_os_error().into());
    }
    let flags = if abi >= 7 {
        LANDLOCK_RESTRICT_SELF_LOG_NEW_EXEC_ON
    } else {
        0
    };
    // SAFETY: ruleset válido.
    let rc = unsafe { libc::syscall(SYS_LANDLOCK_RESTRICT_SELF, ruleset as libc::c_long, flags) };
    // SAFETY: fd não é mais necessário.
    unsafe { libc::close(ruleset) };
    if rc != 0 {
        return Err(io::Error::last_os_error().into());
    }
    sonda_leitura_proibida()?;
    Ok((abi, regras))
}

/// Prova, depois de `restrict_self`, que o fs ficou de fato restrito: um caminho
/// existente fora das regras tem de falhar com `EACCES`. Sem isso, `aplicar()` podia
/// “ter sucesso” sem nenhuma regra efetiva e o renderizador seguiria lendo o sistema.
fn sonda_leitura_proibida() -> Result<(), ErroConfinamento> {
    // Candidatos universais em Linux; pelo menos um existe em qualquer sistema normal.
    let mut negados = 0;
    for caminho in ["/etc/passwd", "/proc/self/environ"] {
        match std::fs::File::open(caminho) {
            Ok(_) => {
                return Err(ErroConfinamento(format!(
                    "Landlock não negou leitura de {caminho}"
                )));
            }
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => negados += 1,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(ErroConfinamento(format!(
                    "sonda de leitura em {caminho}: {e}"
                )));
            }
        }
    }
    if negados == 0 {
        return Err(ErroConfinamento(
            "sonda de leitura: nenhum caminho proibido existia para testar".into(),
        ));
    }
    Ok(())
}

fn seccomp() -> Result<usize, ErroConfinamento> {
    let prog = programa();
    let fprog = SockFprog {
        len: prog.len() as u16,
        filter: prog.as_ptr(),
    };
    // SAFETY: programa bem formado; memória viva durante a chamada. TSYNC aplica a todas as
    // threads (aqui ainda não há nenhuma, mas garante o futuro).
    let rc = unsafe {
        libc::syscall(
            SYS_SECCOMP,
            SECCOMP_SET_MODE_FILTER as libc::c_long,
            SECCOMP_FILTER_FLAG_TSYNC as libc::c_long,
            &fprog as *const SockFprog,
        )
    };
    if rc != 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok(prog.len())
}

/// Aplica higiene, Landlock e seccomp, nesta ordem. Chamar **antes** de tocar no PDF.
pub fn aplicar() -> Result<Relatorio, ErroConfinamento> {
    aplicar_perfil(&Perfil::renderizador())
}

/// Como [`aplicar`], com as pastas e os limites de `perfil`.
pub fn aplicar_perfil(perfil: &Perfil) -> Result<Relatorio, ErroConfinamento> {
    higiene(perfil)?;
    let (abi, regras) = landlock(&perfil.leitura)?;
    let insns = seccomp()?;
    Ok(Relatorio {
        landlock_abi: abi,
        regras_leitura: regras,
        instrucoes: insns,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programa_comeca_pela_arquitetura_e_nao_permite_x32() {
        let p = programa();
        assert_eq!(p[0].code, BPF_LD_W_ABS);
        assert_eq!(p[0].k, 4);
        assert_eq!(p[1].k, AUDIT_ARCH_ATUAL);
        assert_eq!(p[2].k, RET_KILL_PROCESS);
    }

    #[test]
    fn programa_termina_com_eperm() {
        let p = programa();
        assert_eq!(p.last().unwrap().k, RET_ERRNO | EPERM);
    }

    #[test]
    fn syscalls_de_fuga_estao_na_lista_de_morte() {
        let p = programa();
        // procura o par (JEQ nr, RET KILL)
        for nr in [
            libc::SYS_socket,
            libc::SYS_connect,
            libc::SYS_execve,
            libc::SYS_ptrace,
            libc::SYS_mount,
            libc::SYS_unshare,
            libc::SYS_execveat,
        ]
        .map(|n| n as u32)
        {
            let achou = p
                .windows(2)
                .any(|w| w[0].code == BPF_JEQ_K && w[0].k == nr && w[1].k == RET_KILL_PROCESS);
            assert!(achou, "syscall {nr} deveria matar");
        }
    }

    #[test]
    fn mprotect_e_clone_tem_filtro_de_argumento() {
        let p = programa();
        assert!(p.iter().any(|i| i.code == BPF_JEQ_K && i.k == SYS_MPROTECT));
        assert!(p.iter().any(|i| i.code == BPF_JEQ_K && i.k == SYS_CLONE));
        assert!(p.iter().any(|i| i.code == BPF_AND_K && i.k == PROT_EXEC));
        assert!(p.iter().any(|i| i.code == BPF_AND_K && i.k == CLONE_THREAD));
        // clone3 vira ENOSYS (fallback da libc para clone)
        assert!(p.windows(2).any(|w| {
            w[0].code == BPF_JEQ_K && w[0].k == SYS_CLONE3 && w[1].k == RET_ERRNO | ENOSYS
        }));
    }

    #[test]
    fn constantes_de_seguranca_batem_com_o_kernel() {
        assert_eq!(FS_TODOS, (1u64 << 17) - 1);
        assert_eq!(ACCESS_LEITURA, (1 << 2) | (1 << 3));
        assert_eq!(
            O_PATH_CLOEXEC_DIR,
            libc::O_PATH | libc::O_CLOEXEC | libc::O_DIRECTORY
        );
        #[cfg(target_arch = "x86_64")]
        assert_eq!(O_PATH_CLOEXEC_DIR, 0o10000000 | 0o2000000 | 0o200000);
        // AUDIT_ARCH = EM_* | __AUDIT_ARCH_64BIT (0x8000_0000) | __AUDIT_ARCH_LE (0x4000_0000).
        #[cfg(target_arch = "x86_64")]
        assert_eq!(AUDIT_ARCH_ATUAL, 0xc000_0000 | 62); // EM_X86_64
        #[cfg(target_arch = "aarch64")]
        assert_eq!(AUDIT_ARCH_ATUAL, 0xc000_0000 | 183); // EM_AARCH64
        assert_eq!(RET_KILL_PROCESS, 0x8000_0000);
        assert_eq!(RET_ALLOW, 0x7fff_0000);
        assert_eq!(RET_ERRNO & 0xffff, 0);
        assert_eq!(PROT_EXEC, 4);
        assert_eq!(CLONE_THREAD, 0x0001_0000);
        assert_eq!(SECCOMP_FILTER_FLAG_TSYNC, 1);
        assert_eq!(LANDLOCK_CREATE_RULESET_VERSION, 1);
    }

    #[test]
    fn eperm_aparece_quatro_vezes_e_erro_tem_texto() {
        let p = programa();
        let eperm = RET_ERRNO | EPERM;
        assert_eq!(p.iter().filter(|i| i.k == eperm).count(), 4);
        assert_eq!(ErroConfinamento("x".into()).to_string(), "x");
    }

    #[test]
    fn sonda_falha_quando_o_fs_nao_esta_restrito() {
        // Controle negativo do probe: num filho sem Landlock, a leitura de um caminho
        // proibido tem de funcionar e `sonda_leitura_proibida` tem de acusar isso.
        // SAFETY: fork em teste; o filho só abre arquivo e sai com `_exit`.
        let pid = unsafe { libc::fork() };
        assert!(pid >= 0, "fork falhou");
        if pid == 0 {
            let detectou = sonda_leitura_proibida().is_err();
            // SAFETY: não rodar atexit da suíte de testes no filho.
            unsafe { libc::_exit(if detectou { 0 } else { 1 }) };
        }
        let mut status = 0;
        // SAFETY: espera o filho criado acima.
        let esperado = unsafe { libc::waitpid(pid, &mut status, 0) };
        assert_eq!(esperado, pid);
        assert!(
            libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0,
            "o probe não detectou ausência de confinamento (status {status})"
        );
    }

    /// Alteram metadados de arquivo e **não** são controladas pelo Landlock (limitação documentada
    /// do kernel: chmod, chown, utime, xattr). Só o seccomp as barra, então nunca podem entrar em
    /// `PERMITIDAS`. `chmod` estava na lista desde a fase 0 (o fontconfig a chama) e deixava o
    /// renderizador mudar permissões de arquivos do usuário; negar com `EPERM` não altera o bitmap.
    const METADADOS_FORA_DO_LANDLOCK: &[u32] = &[
        libc::SYS_fchmod as u32,
        libc::SYS_fchown as u32,
        libc::SYS_setxattr as u32,
        libc::SYS_lsetxattr as u32,
        libc::SYS_fsetxattr as u32,
        libc::SYS_removexattr as u32,
        libc::SYS_lremovexattr as u32,
        libc::SYS_fremovexattr as u32,
        libc::SYS_fchownat as u32,
        libc::SYS_fchmodat as u32,
        libc::SYS_utimensat as u32,
        // Tabela unificada (≥ 424): mesmo número em todas as arquiteturas; a libc ainda
        // não exporta estes três.
        452, // fchmodat2
        463, // setxattrat
        466, // removexattrat
    ];

    /// Variantes antigas que só existem em x86_64.
    #[cfg(target_arch = "x86_64")]
    const METADADOS_LEGADO: &[u32] = &[
        libc::SYS_chmod as u32,
        libc::SYS_chown as u32,
        libc::SYS_lchown as u32,
        libc::SYS_utime as u32,
        libc::SYS_utimes as u32,
        libc::SYS_futimesat as u32,
    ];
    #[cfg(target_arch = "aarch64")]
    const METADADOS_LEGADO: &[u32] = &[];

    #[test]
    fn metadados_que_o_landlock_nao_cobre_ficam_fora_da_allowlist() {
        for nr in METADADOS_FORA_DO_LANDLOCK.iter().chain(METADADOS_LEGADO) {
            assert!(
                !permitidas().any(|p| p == *nr),
                "syscall {nr} altera metadados fora do Landlock e não pode ser permitida"
            );
        }
    }

    #[test]
    fn direitos_fs_acompanham_a_abi() {
        assert_eq!(direitos_fs(0), 0);
        assert_eq!(direitos_fs(1), (1 << 13) - 1);
        assert_eq!(direitos_fs(2), (1 << 14) - 1);
        assert_eq!(direitos_fs(4), (1 << 15) - 1); // Ubuntu 24.04: sem IOCTL_DEV
        assert_eq!(direitos_fs(6), (1 << 16) - 1); // Debian 13: sem RESOLVE_UNIX
        assert_eq!(direitos_fs(8) & (1 << 16), 0);
        assert_eq!(direitos_fs(9), FS_TODOS);
        assert_eq!(direitos_fs(10), FS_TODOS);
        assert_eq!(direitos_fs(99), FS_TODOS, "ABI futura não inventa bits");
        for abi in 1..12 {
            assert_eq!(direitos_fs(abi) & direitos_fs(abi + 1), direitos_fs(abi));
        }
    }

    /// Roda `landlock_para_abi(abi)` num filho e devolve se ele confinou e a sonda passou.
    fn confina_no_filho(abi: i32) -> bool {
        // SAFETY: fork em teste; o filho só aplica Landlock, sonda e sai com `_exit`.
        let pid = unsafe { libc::fork() };
        assert!(pid >= 0, "fork falhou");
        if pid == 0 {
            let ok = landlock_para_abi(abi, &Perfil::renderizador().leitura).is_ok();
            // SAFETY: não rodar atexit da suíte no filho.
            unsafe { libc::_exit(if ok { 0 } else { 1 }) };
        }
        let mut status = 0;
        // SAFETY: espera o filho criado acima.
        assert_eq!(unsafe { libc::waitpid(pid, &mut status, 0) }, pid);
        libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0
    }

    #[test]
    fn caminhos_de_abi_antiga_confinam_neste_kernel() {
        // Simulação: o kernel real aceita os subconjuntos e o attr curto (ABI < 6) e a sonda
        // pós-restrict_self ainda acusa /etc/passwd negado. Não prova a recusa de bits
        // desconhecidos por um kernel antigo (contrato do kernel), só o nosso caminho.
        let real = abi_landlock();
        for abi in [4, 5, 6, 7, 8, 9] {
            if abi <= real {
                assert!(confina_no_filho(abi), "ABI {abi} não confinou");
            }
        }
        assert!(!confina_no_filho(3), "ABI < 4 tem de ser recusada");
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn x86_64_conjuntos_identicos_aos_medidos() {
        // Conjuntos numéricos de antes da migração para constantes da libc (commit 393072c):
        // portar para aarch64 não pode mudar nada em x86_64.
        let mut perm: Vec<u32> = permitidas().collect();
        perm.sort_unstable();
        assert_eq!(
            perm,
            [
                0, 1, 3, 5, 7, 8, 11, 12, 13, 14, 15, 17, 19, 20, 21, 24, 25, 28, 39, 46, 47, 60,
                72, 77, 79, 87, 89, 96, 97, 102, 104, 107, 108, 110, 137, 138, 186, 202, 204, 217,
                218, 228, 229, 231, 234, 257, 262, 267, 269, 271, 273, 302, 318, 319, 332, 334,
                439
            ]
        );
        let mut kill: Vec<u32> = proibidas_kill().collect();
        kill.sort_unstable();
        assert_eq!(
            kill,
            [
                41, 42, 43, 49, 50, 53, 57, 58, 59, 101, 135, 155, 165, 166, 175, 246, 250, 272,
                298, 304, 308, 310, 311, 313, 321, 322, 323, 425, 426, 427, 428, 429, 430, 431,
                432, 433, 436, 438, 442
            ]
        );
    }

    #[test]
    fn listas_nao_se_sobrepoem() {
        for nr in permitidas() {
            assert!(
                !proibidas_kill().any(|k| k == nr),
                "syscall {nr} nas duas listas"
            );
        }
        for especial in [SYS_MPROTECT, SYS_MMAP, SYS_CLONE, SYS_CLONE3] {
            assert!(!permitidas().any(|p| p == especial));
        }
    }
}
