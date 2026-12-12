// @scope: read=/usr/share/fonts,/etc/fonts,/usr/share/fontconfig,~/.cache/fontconfig,/usr/share/poppler,/usr/share/doc/**/*.pdf write=/tmp/opencode/fase0/* net=none exec=none
// Fase 0 (descartável): fontconfig + poppler renderizando com Landlock já aplicado,
// somente leitura nas árvores de fonte e nenhuma escrita em lugar nenhum.
// A saída é o hash do bitmap, para comparar byte a byte com o render sem confinamento.

use std::ffi::{c_char, c_int, c_long, c_void, CString};
use std::os::fd::AsRawFd;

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

#[link(name = "glib-2.0")]
extern "C" {
    fn g_error_free(err: *mut GError);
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
}

const SYS_LANDLOCK_CREATE_RULESET: c_long = 444;
const SYS_LANDLOCK_ADD_RULE: c_long = 445;
const SYS_LANDLOCK_RESTRICT_SELF: c_long = 446;
const LANDLOCK_RULE_PATH_BENEATH: u32 = 1;
const PR_SET_NO_NEW_PRIVS: c_int = 38;
const O_PATH_CLOEXEC_DIR: c_int = 0o10000000 | 0o2000000 | 0o200000;
const ACCESS_READ: u64 = (1 << 2) | (1 << 3); // READ_FILE | READ_DIR
const CAIRO_FORMAT_ARGB32: c_int = 0;

const ALLOWED_DIRS: &[&str] = &[
    "/usr/share/fonts",
    "/etc/fonts",
    "/usr/share/fontconfig",
    "/usr/share/poppler",
    "/home/error/.cache/fontconfig",
    "/home/error/.config/fontconfig",
];

fn add_read_rule(ruleset: c_int, dir: &str) -> std::io::Result<()> {
    let c = CString::new(dir).unwrap();
    // SAFETY: path C válido; flags fixas; sem escrita.
    let fd = unsafe { open(c.as_ptr(), O_PATH_CLOEXEC_DIR, 0) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    let rule = PathBeneath { allowed_access: ACCESS_READ, parent_fd: fd };
    // SAFETY: rule válida para PATH_BENEATH; fd aberto agora.
    let rc = unsafe {
        syscall(
            SYS_LANDLOCK_ADD_RULE,
            ruleset as c_long,
            LANDLOCK_RULE_PATH_BENEATH as c_long,
            &rule as *const PathBeneath,
            0u32,
        )
    };
    // SAFETY: fd aberto acima.
    unsafe { close(fd) };
    if rc != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("uso: {} <arquivo.pdf>", args[0]);
        std::process::exit(2);
    }
    // Abre o PDF antes do confinamento: é o modelo do §3.3 (fd via SCM_RIGHTS).
    let file = std::fs::File::open(&args[1]).expect("abrir pdf");

    let attr = RulesetAttr {
        handled_access_fs: (1u64 << 17) - 1,
        handled_access_net: 0b11,
        scoped: 0b11,
    };
    // SAFETY: atributos válidos e tamanho de ABI 6+.
    let ruleset = unsafe {
        syscall(SYS_LANDLOCK_CREATE_RULESET, &attr as *const RulesetAttr, std::mem::size_of::<RulesetAttr>(), 0u32)
    } as c_int;
    if ruleset < 0 {
        eprintln!("create_ruleset: {}", std::io::Error::last_os_error());
        std::process::exit(1);
    }
    let mut regras = 0;
    for dir in ALLOWED_DIRS {
        match add_read_rule(ruleset, dir) {
            Ok(()) => regras += 1,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => println!("ausente (ok): {dir}"),
            Err(e) => {
                eprintln!("add_rule {dir}: {e}");
                std::process::exit(1);
            }
        }
    }
    println!("regras_leitura={regras}");

    // SAFETY: NNP antes do restrict_self.
    if unsafe { prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) } != 0 {
        eprintln!("no_new_privs: {}", std::io::Error::last_os_error());
        std::process::exit(1);
    }
    // SAFETY: ruleset válido.
    if unsafe { syscall(SYS_LANDLOCK_RESTRICT_SELF, ruleset as c_long, 0u32) } != 0 {
        eprintln!("restrict_self: {}", std::io::Error::last_os_error());
        std::process::exit(1);
    }
    // SAFETY: fd já não é necessário; fechá-lo reduz superfície (o ruleset em si).
    unsafe { close(ruleset) };
    println!("confinado");

    // Prova de que a escrita continua negada mesmo em /tmp.
    match std::fs::File::create("/tmp/opencode/fase0/nao_deve_existir") {
        Ok(_) => println!("FALHA DE CONTENCAO: criou arquivo"),
        Err(e) => println!("escrita negada: {e}"),
    }

    // Fontconfig sob Landlock (inicialização tardia, como aconteceria no render).
    // SAFETY: FcInit não recebe argumentos.
    let fc = unsafe { FcInit() };
    println!("fcinit={fc}");

    let fd = file.as_raw_fd();
    let mut err: *mut GError = std::ptr::null_mut();
    // SAFETY: fd válido; poppler assume a posse e fecha ao destruir.
    let doc = unsafe { poppler_document_new_from_fd(fd, std::ptr::null(), &mut err) };
    if doc.is_null() {
        eprintln!("abrir por fd falhou");
        std::process::exit(1);
    }
    std::mem::forget(file);
    // SAFETY: doc válido.
    let page = unsafe { poppler_document_get_page(doc, 0) };
    let mut w = 0.0f64;
    let mut h = 0.0f64;
    // SAFETY: page válida.
    unsafe { poppler_page_get_size(page, &mut w, &mut h) };
    let (px, py) = (w.ceil() as c_int, h.ceil() as c_int);
    // SAFETY: sequência criar/usar/destruir sem aliasing.
    unsafe {
        let surface = cairo_image_surface_create(CAIRO_FORMAT_ARGB32, px, py);
        let cr = cairo_create(surface);
        cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
        cairo_paint(cr);
        poppler_page_render(page, cr);
        cairo_destroy(cr);
        cairo_surface_flush(surface);
        let data = cairo_image_surface_get_data(surface);
        let stride = cairo_image_surface_get_stride(surface);
        let len = stride as usize * py as usize;
        println!("hash={:016x} len={len} px={px}x{py}", fnv1a(std::slice::from_raw_parts(data, len)));
        cairo_surface_destroy(surface);
        g_object_unref(page);
        g_object_unref(doc);
    }
    let _ = CString::new("").unwrap();
}
