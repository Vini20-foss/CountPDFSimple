//! `cps-render` — renderizador isolado (poppler).
//!
//! Dois modos:
//! - `--png <pagina> <arquivo.pdf>` — fase 1, renderiza para um arquivo (depuração).
//! - `--socket <fd>` — Linux: serve um documento pelo socket herdado (fd do PDF por
//!   SCM_RIGHTS), já confinado (Landlock + seccomp).
//! - `--stdio` — Windows: serve pelos pipes ligados ao stdin/stdout (PDF por handle duplicado).
//! - `--sonda <caso>` — tenta uma fuga de dentro do confinamento (testes).

mod geometria;
#[cfg_attr(target_os = "linux", path = "liberacao_linux.rs")]
mod liberacao;
mod plataforma;
mod servidor;
#[cfg(target_os = "linux")]
mod sonda;
#[cfg(windows)]
mod sonda_windows;

use geometria::dimensoes;
use protocolo::{MAX_BITMAP_BYTES, MAX_LADO_PX};

#[derive(Debug, PartialEq)]
enum Args {
    Png {
        pagina: i32,
        pdf: String,
        escala: f64,
        saida: String,
    },
    Socket {
        fd: i32,
    },
    Stdio,
    Sonda {
        caso: String,
    },
}

fn parse_args(entrada: impl Iterator<Item = String>) -> Result<Args, String> {
    let itens: Vec<String> = entrada.collect();
    if itens.first().is_some_and(|a| a == "--sonda") {
        let caso = itens.get(1).ok_or("--sonda exige o caso")?.clone();
        if itens.len() > 2 {
            return Err("argumentos demais para --sonda".into());
        }
        return Ok(Args::Sonda { caso });
    }
    if itens.first().is_some_and(|a| a == "--stdio") {
        if itens.len() > 1 {
            return Err("argumentos demais para --stdio".into());
        }
        return Ok(Args::Stdio);
    }
    if itens.first().is_some_and(|a| a == "--socket") {
        let fd = itens
            .get(1)
            .ok_or("--socket exige o descritor")?
            .parse()
            .map_err(|_| "descritor inválido".to_string())?;
        if itens.len() > 2 {
            return Err("argumentos demais para --socket".into());
        }
        return Ok(Args::Socket { fd });
    }

    let mut it = itens.into_iter();
    let mut pagina: Option<i32> = None;
    let mut pdf: Option<String> = None;
    let mut escala = 1.0f64;
    let mut saida: Option<String> = None;

    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--png" => {
                let v = it.next().ok_or("--png exige o número da página")?;
                pagina = Some(v.parse().map_err(|_| format!("página inválida: {v}"))?);
            }
            "--escala" => {
                let v = it.next().ok_or("--escala exige um número")?;
                let e: f64 = v.parse().map_err(|_| format!("escala inválida: {v}"))?;
                if !e.is_finite() || e <= 0.0 {
                    return Err(format!("escala inválida: {v}"));
                }
                escala = e;
            }
            "--saida" => saida = Some(it.next().ok_or("--saida exige um caminho")?),
            outra if outra.starts_with('-') => {
                return Err(format!("argumento desconhecido: {outra}"));
            }
            outra => pdf = Some(outra.to_string()),
        }
    }

    let pagina = pagina.ok_or("falta --png <pagina>")?;
    let pdf = pdf.ok_or("falta o arquivo PDF")?;
    let saida = saida.unwrap_or_else(|| format!("pagina-{pagina}.png"));
    Ok(Args::Png {
        pagina,
        pdf,
        escala,
        saida,
    })
}

#[cfg(target_os = "linux")]
fn abrir_documento(arquivo: std::fs::File) -> Result<poppler::Document, glib::Error> {
    use std::os::fd::IntoRawFd;
    // O descritor sai do File e passa a pertencer ao documento; não é mais usado nem fechado
    // por nós (o poppler fecha ao destruir o documento).
    poppler::Document::from_fd(arquivo.into_raw_fd(), None)
}

#[cfg(not(target_os = "linux"))]
fn abrir_documento(mut arquivo: std::fs::File) -> Result<poppler::Document, glib::Error> {
    use std::io::Read;
    let mut bytes = Vec::new();
    arquivo
        .read_to_end(&mut bytes)
        .map_err(|e| glib::Error::new(glib::FileError::Failed, &e.to_string()))?;
    poppler::Document::from_bytes(&glib::Bytes::from_owned(bytes), None)
}

fn render_png(pagina_indice: i32, pdf: String, escala: f64, saida: String) {
    let arquivo = match std::fs::File::open(&pdf) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("abrir {pdf}: {e}");
            std::process::exit(1);
        }
    };
    let doc = match abrir_documento(arquivo) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("abrir PDF: {e}");
            std::process::exit(1);
        }
    };

    let n_paginas = doc.n_pages();
    if pagina_indice < 0 || pagina_indice >= n_paginas {
        eprintln!("página {pagina_indice} fora do intervalo (0..{n_paginas})");
        std::process::exit(1);
    }
    let pagina = match doc.page(pagina_indice) {
        Some(p) => p,
        None => {
            eprintln!("página {pagina_indice} indisponível");
            std::process::exit(1);
        }
    };

    let (largura_pt, altura_pt) = pagina.size();
    let (px, py) = match dimensoes(largura_pt, altura_pt, escala) {
        Ok(v) => v,
        Err(geometria::ErroGeometria::Invalida) => {
            eprintln!("geometria inválida: {largura_pt}x{altura_pt} pt, escala {escala}");
            std::process::exit(1);
        }
        Err(geometria::ErroGeometria::LadoAcima { px, py }) => {
            eprintln!("bitmap {px}x{py} excede o teto de {MAX_LADO_PX} px");
            std::process::exit(1);
        }
        Err(geometria::ErroGeometria::BytesAcima { bytes }) => {
            eprintln!("bitmap de {bytes} bytes excede o teto de {MAX_BITMAP_BYTES}");
            std::process::exit(1);
        }
    };

    let superficie = match cairo::ImageSurface::create(cairo::Format::ARgb32, px, py) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("criar superfície: {e}");
            std::process::exit(1);
        }
    };
    let contexto = match cairo::Context::new(&superficie) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("criar contexto cairo: {e}");
            std::process::exit(1);
        }
    };
    contexto.set_source_rgb(1.0, 1.0, 1.0);
    contexto.paint().ok();
    contexto.scale(escala, escala);
    pagina.render(&contexto);

    let mut destino = match std::fs::File::create(&saida) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("criar {saida}: {e}");
            std::process::exit(1);
        }
    };
    if let Err(e) = superficie.write_to_png(&mut destino) {
        eprintln!("gravar {saida}: {e}");
        std::process::exit(1);
    }

    println!(
        "pagina={pagina_indice} de {n_paginas} ({largura_pt:.2}x{altura_pt:.2} pt -> {px}x{py} px, escala {escala}) -> {saida}"
    );
}

fn main() {
    // Primeira coisa: DLL em tempo de execução só da pasta do programa ou do System32. Falha
    // fechada: sem isso o renderizador não lê nenhum PDF.
    #[cfg(windows)]
    if let Err(e) = confinamento::instalacao::restringir_busca_de_dll() {
        eprintln!("restringir a busca de DLL: {e}");
        std::process::exit(3);
    }
    let args = match parse_args(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            eprintln!(
                "uso: cps-render --png <pagina> <arquivo.pdf> [--escala N] [--saida arquivo.png]"
            );
            eprintln!("     cps-render --socket <fd>   (Linux)");
            eprintln!("     cps-render --stdio         (Windows)");
            std::process::exit(2);
        }
    };

    match args {
        Args::Socket { fd } => servir(modo_socket(fd)),
        Args::Stdio => servir(modo_stdio()),
        Args::Png {
            pagina,
            pdf,
            escala,
            saida,
        } => render_png(pagina, pdf, escala, saida),
        Args::Sonda { caso } => std::process::exit(sonda(&caso)),
    }
}

fn servir(canal: std::io::Result<plataforma::Canal>) {
    if let Err(e) = canal.and_then(servidor::servir) {
        eprintln!("servidor: {e}");
        std::process::exit(1);
    }
}

#[cfg(target_os = "linux")]
fn modo_socket(fd: i32) -> std::io::Result<plataforma::Canal> {
    plataforma::iniciar(fd)
}

#[cfg(target_os = "linux")]
fn modo_stdio() -> std::io::Result<plataforma::Canal> {
    Err(std::io::Error::other(
        "--stdio é o modo Windows; no Linux use --socket",
    ))
}

#[cfg(target_os = "linux")]
fn sonda(caso: &str) -> i32 {
    sonda::executar(caso)
}

#[cfg(windows)]
fn modo_socket(_fd: i32) -> std::io::Result<plataforma::Canal> {
    Err(std::io::Error::other(
        "--socket é o modo Linux; no Windows use --stdio",
    ))
}

#[cfg(windows)]
fn modo_stdio() -> std::io::Result<plataforma::Canal> {
    plataforma::iniciar()
}

#[cfg(windows)]
fn sonda(caso: &str) -> i32 {
    sonda_windows::executar(caso)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(s: &[&str]) -> impl Iterator<Item = String> + use<> {
        s.iter()
            .map(|x| x.to_string())
            .collect::<Vec<_>>()
            .into_iter()
    }

    #[test]
    fn cli_completa() {
        let a = parse_args(argv(&[
            "--png", "3", "doc.pdf", "--escala", "2", "--saida", "x.png",
        ]))
        .expect("válido");
        assert_eq!(
            a,
            Args::Png {
                pagina: 3,
                pdf: "doc.pdf".into(),
                escala: 2.0,
                saida: "x.png".into()
            }
        );
    }

    #[test]
    fn cli_saida_padrao_usa_a_pagina() {
        let a = parse_args(argv(&["--png", "7", "doc.pdf"])).expect("válido");
        assert_eq!(
            a,
            Args::Png {
                pagina: 7,
                pdf: "doc.pdf".into(),
                escala: 1.0,
                saida: "pagina-7.png".into()
            }
        );
    }

    #[test]
    fn cli_modo_socket() {
        assert_eq!(
            parse_args(argv(&["--socket", "3"])).unwrap(),
            Args::Socket { fd: 3 }
        );
        assert!(parse_args(argv(&["--socket"])).is_err());
        assert!(parse_args(argv(&["--socket", "x"])).is_err());
        assert!(parse_args(argv(&["--socket", "3", "extra"])).is_err());
    }

    #[test]
    fn cli_modo_stdio() {
        assert_eq!(parse_args(argv(&["--stdio"])).unwrap(), Args::Stdio);
        assert!(parse_args(argv(&["--stdio", "3"])).is_err());
    }

    #[test]
    fn cli_rejeita_entrada_incompleta_ou_desconhecida() {
        assert!(parse_args(argv(&["doc.pdf"])).is_err());
        assert!(parse_args(argv(&["--png", "1"])).is_err());
        assert!(parse_args(argv(&["--png", "x", "doc.pdf"])).is_err());
        assert!(parse_args(argv(&["--png", "1", "doc.pdf", "--turbo"])).is_err());
        assert!(parse_args(argv(&["--png", "1", "doc.pdf", "--escala"])).is_err());
        assert!(parse_args(argv(&["--png", "1", "doc.pdf", "--escala", "abc"])).is_err());
        assert!(parse_args(argv(&["--png", "1", "doc.pdf", "--escala", "0"])).is_err());
        assert!(parse_args(argv(&["--png", "1", "doc.pdf", "--escala", "nan"])).is_err());
    }
}
