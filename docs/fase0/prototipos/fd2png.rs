// @scope: read=/usr/share/doc/**/*.pdf write=/tmp/opencode/fase0/* net=none exec=none
// Fase 0 (descartável): prova que poppler_document_new_from_fd renderiza sem caminho de arquivo.
// Zero dependências: só FFI mínima para sys/poppler-glib, gobject, glib e cairo.
// Uso: fd2png <arquivo.pdf> <saida.png> [pagina=0] [escala=1.0]

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::os::fd::AsRawFd;

#[repr(C)]
struct GError {
    domain: u32,
    code: c_int,
    message: *mut c_char,
}

#[link(name = "poppler-glib")]
extern "C" {
    fn poppler_document_new_from_fd(
        fd: c_int,
        password: *const c_char,
        error: *mut *mut GError,
    ) -> *mut c_void;
    fn poppler_document_get_n_pages(doc: *mut c_void) -> c_int;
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

#[link(name = "cairo")]
extern "C" {
    fn cairo_image_surface_create(format: c_int, w: c_int, h: c_int) -> *mut c_void;
    fn cairo_create(surface: *mut c_void) -> *mut c_void;
    fn cairo_scale(cr: *mut c_void, sx: f64, sy: f64);
    fn cairo_set_source_rgb(cr: *mut c_void, r: f64, g: f64, b: f64);
    fn cairo_paint(cr: *mut c_void);
    fn cairo_destroy(cr: *mut c_void);
    fn cairo_surface_destroy(s: *mut c_void);
    fn cairo_surface_write_to_png(surface: *mut c_void, path: *const c_char) -> c_int;
    fn cairo_surface_flush(surface: *mut c_void);
    fn cairo_image_surface_get_data(surface: *mut c_void) -> *mut u8;
    fn cairo_image_surface_get_stride(surface: *mut c_void) -> c_int;
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

const CAIRO_FORMAT_ARGB32: c_int = 0;
const CAIRO_STATUS_SUCCESS: c_int = 0;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("uso: {} <arquivo.pdf> <saida.png> [pagina=0] [escala=1.0]", args[0]);
        std::process::exit(2);
    }
    let page_index: c_int = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(0);
    let scale: f64 = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(1.0);

    let file = std::fs::File::open(&args[1]).expect("abrir pdf");
    let fd = file.as_raw_fd();
    // Controle negativo: com FASE0_UNLINK=1 o nome some antes de o poppler ver o fd.
    // Se ainda renderizar, o poppler leu o descritor, não o caminho.
    if std::env::var_os("FASE0_UNLINK").is_some() {
        std::fs::remove_file(&args[1]).expect("unlink do pdf");
    }

    let t0 = std::time::Instant::now();
    let mut err: *mut GError = std::ptr::null_mut();
    // SAFETY: fd é válido e permanece aberto (owned pelo File, que é esquecido abaixo,
    // porque o poppler fecha o fd quando destrói o documento).
    let doc = unsafe { poppler_document_new_from_fd(fd, std::ptr::null(), &mut err) };
    if doc.is_null() {
        let msg = if err.is_null() {
            "erro desconhecido".to_string()
        } else {
            // SAFETY: err não-nulo e preenchido pelo poppler; message é C string válida.
            unsafe { CStr::from_ptr((*err).message).to_string_lossy().into_owned() }
        };
        eprintln!("falha ao abrir por fd: {msg}");
        if !err.is_null() {
            // SAFETY: err alocado pelo glib, liberado uma única vez.
            unsafe { g_error_free(err) };
        }
        std::process::exit(1);
    }
    std::mem::forget(file); // fd passa a pertencer ao documento

    // SAFETY: doc é PopplerDocument válido.
    let n_pages = unsafe { poppler_document_get_n_pages(doc) };
    let page_index = page_index.clamp(0, (n_pages - 1).max(0));
    // SAFETY: doc válido; índice dentro do intervalo.
    let page = unsafe { poppler_document_get_page(doc, page_index) };
    if page.is_null() {
        eprintln!("página {page_index} nula (n_pages={n_pages})");
        std::process::exit(1);
    }

    let mut w = 0.0f64;
    let mut h = 0.0f64;
    // SAFETY: page válida; ponteiros para doubles na pilha.
    unsafe { poppler_page_get_size(page, &mut w, &mut h) };
    let px = ((w * scale).ceil() as c_int).max(1);
    let py = ((h * scale).ceil() as c_int).max(1);
    println!("fd ok: paginas={n_pages} pagina={page_index} pt={w:.2}x{h:.2} px={px}x{py} abertura={:?}", t0.elapsed());

    // SAFETY: criação/uso/destruição em sequência, sem aliasing.
    unsafe {
        let surface = cairo_image_surface_create(CAIRO_FORMAT_ARGB32, px, py);
        let cr = cairo_create(surface);
        cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
        cairo_paint(cr);
        cairo_scale(cr, scale, scale);
        let t1 = std::time::Instant::now();
        poppler_page_render(page, cr);
        println!("render={:?}", t1.elapsed());
        cairo_destroy(cr);
        cairo_surface_flush(surface);
        let data = cairo_image_surface_get_data(surface);
        let stride = cairo_image_surface_get_stride(surface);
        let len = stride as usize * py as usize;
        let slice = std::slice::from_raw_parts(data, len);
        println!("hash={:016x} len={len}", fnv1a(slice));
        let out = CString::new(args[2].as_str()).unwrap();
        let status = cairo_surface_write_to_png(surface, out.as_ptr());
        cairo_surface_destroy(surface);
        if status != CAIRO_STATUS_SUCCESS {
            eprintln!("cairo_surface_write_to_png falhou: status={status}");
            std::process::exit(1);
        }
    }

    // SAFETY: objetos ainda vivos e liberados uma única vez.
    unsafe {
        g_object_unref(page);
        g_object_unref(doc);
    }
    println!("png={}", args[2]);
}
