//! Comparação de bitmap: a mesma página renderizada **sob confinamento** (modo socket) e
//! **sem confinamento** (modo `--png`, depuração) tem de sair idêntica, byte a byte.
//!
//! Por que: syscall negada pelo seccomp vira `EPERM` e Landlock nega arquivos com `EACCES`;
//! o poppler/fontconfig/cairo podem tratar isso como "fonte ausente" e degradar o render em
//! silêncio (EP-CPS-03). Uma sonda só prova o que bloqueia; esta comparação prova que o que
//! precisa funcionar (fontes, rasterização) continua funcionando na libc/arquitetura/distro
//! em que roda. Os dois caminhos usam o mesmo código de desenho (fundo branco, `scale`,
//! `page.render`) e a mesma máquina, então qualquer diferença é efeito do confinamento.
//!
//! Se a página sem confinamento sair sem texto, o ambiente não tem fontes: o teste falha
//! dizendo isso em vez de comparar dois bitmaps em branco.

#![cfg(target_os = "linux")]

use std::os::fd::{AsFd, AsRawFd, FromRawFd, IntoRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use protocolo::{Pedido, Resposta};
use transporte::{SELOS_BITMAP, enviar, par, receber, selos_esperados};

const BIN: &str = env!("CARGO_BIN_EXE_cps-render");
const ESCALA: f64 = 2.0;

/// Página A6 com texto em fonte padrão (Helvetica → resolvida pelo fontconfig, ou seja, lida
/// de diretórios de fontes que o Landlock libera) e um retângulo vetorial de controle.
const PDF_TEXTO: &[u8] = b"%PDF-1.4\n\
1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n\
2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n\
3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 298 420]/Contents 4 0 R\
/Resources<</Font<</F1 5 0 R/F2 6 0 R>>>>>>endobj\n\
4 0 obj<</Length 210>>stream\n\
BT /F1 24 Tf 20 360 Td (CountPDFSimple) Tj ET\n\
BT /F2 14 Tf 20 320 Td (Confinado = livre? 0123456789) Tj ET\n\
BT /F1 10 Tf 20 290 Td (The quick brown fox jumps over the lazy dog) Tj ET\n\
0 0 1 rg 20 200 120 60 re f\n\
endstream\nendobj\n\
5 0 obj<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>endobj\n\
6 0 obj<</Type/Font/Subtype/Type1/BaseFont/Times-Roman>>endobj\n\
trailer<</Root 1 0 R/Size 7>>\n%%EOF\n";

fn dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("comparacao");
    std::fs::create_dir_all(&dir).expect("criar target/tmp/comparacao");
    dir
}

/// Cor de cada pixel (B, G, R, como o cairo guarda em little-endian), sem o preenchimento do
/// stride e sem alfa: o PNG da página opaca volta do cairo como RGB24, cujo byte alto é
/// indefinido; a página confinada é ARGB32 e tem o alfa conferido à parte.
struct Bitmap {
    largura: usize,
    altura: usize,
    pixels: Vec<u8>,
}

fn compactar(dados: &[u8], largura: usize, altura: usize, stride: usize) -> Vec<u8> {
    let mut pixels = Vec::with_capacity(largura * altura * 3);
    for linha in 0..altura {
        let inicio = linha * stride;
        for px in dados[inicio..inicio + largura * 4].as_chunks::<4>().0 {
            pixels.extend_from_slice(&px[..3]);
        }
    }
    pixels
}

fn sem_confinamento(pdf: &PathBuf) -> Bitmap {
    let png = dir().join("livre.png");
    let _ = std::fs::remove_file(&png);
    let out = Command::new(BIN)
        .args(["--png", "0", "--escala", &ESCALA.to_string(), "--saida"])
        .arg(&png)
        .arg(pdf)
        .output()
        .expect("executar cps-render --png");
    assert!(
        out.status.success(),
        "--png falhou: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let mut arquivo = std::fs::File::open(&png).expect("abrir PNG");
    let superficie = cairo::ImageSurface::create_from_png(&mut arquivo).expect("ler PNG");
    assert!(
        matches!(
            superficie.format(),
            cairo::Format::ARgb32 | cairo::Format::Rgb24
        ),
        "formato inesperado do PNG: {:?}",
        superficie.format()
    );
    let largura = superficie.width() as usize;
    let altura = superficie.height() as usize;
    let stride = superficie.stride() as usize;
    let mut pixels = Vec::new();
    superficie
        .with_data(|d| pixels = compactar(d, largura, altura, stride))
        .expect("dados do PNG");
    Bitmap {
        largura,
        altura,
        pixels,
    }
}

fn confinado(pdf: &PathBuf) -> Bitmap {
    let (gui, render) = par().expect("socketpair");
    let mut cmd = Command::new(BIN);
    cmd.arg("--socket")
        .arg("3")
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    // SAFETY: pre_exec após fork; dup2 é async-signal-safe.
    unsafe {
        cmd.pre_exec(move || {
            if libc::dup2(render.as_raw_fd(), 3) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut filho = cmd.spawn().expect("iniciar cps-render --socket");
    drop(cmd);

    let arquivo = std::fs::File::open(pdf).expect("abrir PDF");
    // SAFETY: descritor nosso.
    let fd = unsafe { OwnedFd::from_raw_fd(arquivo.into_raw_fd()) };
    let mut buf = vec![0u8; protocolo::CABECALHO_LEN + protocolo::MAX_MENSAGEM];
    let mut pedir = |id: u32, pedido: &Pedido, anexo: Option<std::os::fd::BorrowedFd<'_>>| {
        let quadro = protocolo::codificar_pedido(id, pedido).expect("codificar");
        enviar(&gui, &quadro, anexo).expect("enviar");
        let (n, fd) = receber(&gui, &mut buf).expect("receber");
        let (rid, resposta) = protocolo::decodificar_resposta(&buf[..n]).expect("decodificar");
        assert_eq!(rid, id);
        (resposta, fd)
    };

    let (aberto, _) = pedir(1, &Pedido::Abrir { senha: None }, Some(fd.as_fd()));
    assert!(
        matches!(aberto, Resposta::Aberto { paginas: 1, .. }),
        "Abrir: {aberto:?}"
    );
    let (resposta, anexo) = pedir(
        2,
        &Pedido::Renderizar {
            pagina: 0,
            escala: ESCALA,
        },
        None,
    );
    let Resposta::Pagina {
        largura,
        altura,
        stride,
        ..
    } = resposta
    else {
        panic!("Renderizar sob confinamento: {resposta:?}");
    };
    let memfd = anexo.expect("Pagina sem memfd");
    assert!(selos_esperados(memfd.as_raw_fd(), SELOS_BITMAP).expect("selos"));
    let dados = std::fs::read(format!("/proc/self/fd/{}", memfd.as_raw_fd())).expect("ler memfd");
    let (largura, altura, stride) = (largura as usize, altura as usize, stride as usize);
    assert_eq!(dados.len(), stride * altura);
    let transparentes = (0..altura)
        .flat_map(|y| {
            dados[y * stride..y * stride + largura * 4]
                .as_chunks::<4>()
                .0
        })
        .filter(|p| p[3] != 0xff)
        .count();
    assert_eq!(transparentes, 0, "página confinada com pixels não opacos");

    // `Encerrar` não tem resposta: o renderizador sai.
    let quadro = protocolo::codificar_pedido(3, &Pedido::Encerrar).expect("codificar");
    enviar(&gui, &quadro, None).expect("enviar Encerrar");
    let _ = filho.kill();
    let _ = filho.wait();
    Bitmap {
        largura,
        altura,
        pixels: compactar(&dados, largura, altura, stride),
    }
}

/// Pixels que não são branco puro.
fn tinta(b: &Bitmap) -> usize {
    b.pixels
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|p| **p != [0xff, 0xff, 0xff])
        .count()
}

/// Pixels escuros na faixa do texto (acima do retângulo azul), em linhas de pixel.
fn tinta_do_texto(b: &Bitmap) -> usize {
    // Texto entre y = 50 e 140 pt a partir do topo; retângulo começa em 160 pt.
    let (y0, y1) = ((50.0 * ESCALA) as usize, (140.0 * ESCALA) as usize);
    b.pixels[y0 * b.largura * 3..y1 * b.largura * 3]
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|p| p[0] < 0x80 && p[1] < 0x80 && p[2] < 0x80)
        .count()
}

fn gravar_bruto(nome: &str, b: &Bitmap) {
    // Para inspeção no artefato do CI quando divergir.
    std::fs::write(
        dir().join(format!("{nome}-{}x{}.bgr24", b.largura, b.altura)),
        &b.pixels,
    )
    .expect("gravar bitmap bruto");
}

#[test]
fn confinamento_nao_altera_o_bitmap() {
    let pdf = dir().join("texto.pdf");
    std::fs::write(&pdf, PDF_TEXTO).expect("gravar PDF");

    let livre = sem_confinamento(&pdf);
    let preso = confinado(&pdf);

    let texto_livre = tinta_do_texto(&livre);
    eprintln!(
        "comparacao: {}x{} px; tinta livre={} confinado={}; texto livre={} confinado={}",
        livre.largura,
        livre.altura,
        tinta(&livre),
        tinta(&preso),
        texto_livre,
        tinta_do_texto(&preso)
    );
    assert!(
        texto_livre > 500,
        "sem confinamento o texto não apareceu ({texto_livre} px escuros): o ambiente não tem \
         fontes para Helvetica/Times (instale fonts-dejavu-core/ttf-dejavu ou equivalente)"
    );

    assert_eq!(
        (preso.largura, preso.altura),
        (livre.largura, livre.altura),
        "dimensões divergem"
    );
    if preso.pixels != livre.pixels {
        gravar_bruto("livre", &livre);
        gravar_bruto("confinado", &preso);
        let diferentes = preso
            .pixels
            .as_chunks::<3>()
            .0
            .iter()
            .zip(livre.pixels.as_chunks::<3>().0)
            .filter(|(a, b)| a != b)
            .count();
        panic!(
            "bitmap confinado difere do livre em {diferentes} de {} pixels \
             (texto livre={texto_livre}, confinado={}); brutos em {}",
            livre.largura * livre.altura,
            tinta_do_texto(&preso),
            dir().display()
        );
    }
}
