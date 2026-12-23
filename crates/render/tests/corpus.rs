//! Corpus hostil: PDFs malformados não podem derrubar o processo por sinal nem travar.
//!
//! Cada caso roda o binário real com timeout; o aceite é terminar sozinho (código 0 ou 1),
//! nunca morrer por SIGSEGV/SIGABRT e nunca entrar em pânico do Rust.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const BIN: &str = env!("CARGO_BIN_EXE_cps-render");
const TIMEOUT: Duration = Duration::from_secs(10);

fn dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("corpus");
    std::fs::create_dir_all(&dir).expect("criar diretório do corpus");
    dir
}

/// Espera o processo terminar dentro do prazo; devolve o status ou None em timeout.
fn esperar(filho: &mut std::process::Child) -> Option<std::process::ExitStatus> {
    let inicio = Instant::now();
    loop {
        if let Some(status) = filho.try_wait().expect("try_wait") {
            return Some(status);
        }
        if inicio.elapsed() > TIMEOUT {
            let _ = filho.kill();
            let _ = filho.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn rodar(nome: &str, bytes: &[u8]) {
    let caminho = dir().join(format!("{nome}.pdf"));
    std::fs::write(&caminho, bytes).expect("gravar caso do corpus");
    let saida = dir().join(format!("{nome}.png"));
    let filho = Command::new(BIN)
        .arg("--png")
        .arg("0")
        .arg(&caminho)
        .arg("--saida")
        .arg(&saida)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("executar cps-render");
    let mut filho = filho;
    let status = esperar(&mut filho);
    let Some(status) = status else {
        panic!("{nome}: não terminou em {TIMEOUT:?} (possível laço no parser)");
    };
    assert!(
        status.code().is_some(),
        "{nome}: morreu por sinal ({status:?}) — contenção falhou"
    );
    let codigo = status.code().unwrap_or(-1);
    assert!(
        codigo == 0 || codigo == 1,
        "{nome}: código inesperado {codigo}"
    );
}

fn base(corpo: &str) -> Vec<u8> {
    format!("%PDF-1.7\n{corpo}\ntrailer<</Root 1 0 R/Size 9>>\n%%EOF\n").into_bytes()
}

#[test]
fn pdf_valido_rende() {
    let valido = b"%PDF-1.4\n\
1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n\
2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n\
3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]>>endobj\n\
trailer<</Root 1 0 R/Size 4>>\n%%EOF\n";
    rodar("valido", valido);
}

#[test]
fn xref_quebrado() {
    // Sem xref, sem offsets coerentes: o poppler tenta reconstruir.
    rodar(
        "xref-quebrado",
        b"%PDF-1.7\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n\
2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n\
3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]>>endobj\n\
xref\n0 4\n0000000000 65535 f \n9999999999 00000 n \n\
trailer<</Root 1 0 R/Size 4>>\n%%EOF\n",
    );
}

#[test]
fn mediabox_gigante() {
    // 1 milhão de pontos por lado: precisa ser recusado pelos tetos, não alocar 4 TB.
    rodar(
        "mediabox-gigante",
        &base(
            "1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n\
2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n\
3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 1000000 1000000]>>endobj",
        ),
    );
}

#[test]
fn zero_paginas() {
    rodar(
        "zero-paginas",
        &base(
            "1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n\
2 0 obj<</Type/Pages/Kids[]/Count 0>>endobj",
        ),
    );
}

#[test]
fn kids_recursivo() {
    // A página é filha de si mesma.
    rodar(
        "kids-recursivo",
        &base(
            "1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n\
2 0 obj<</Type/Pages/Kids[2 0 R 3 0 R]/Count 999>>endobj\n\
3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]>>endobj",
        ),
    );
}

#[test]
fn stream_mentiroso_e_truncado() {
    // /Length declara mais bytes do que o arquivo tem.
    rodar(
        "stream-mentiroso",
        &base(
            "1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n\
2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n\
3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]/Contents 4 0 R>>endobj\n\
4 0 obj<</Length 100000>>stream\nBT ET\nendstream\nendobj",
        ),
    );
}

#[test]
fn aninhamento_profundo() {
    // 4 000 colchetes aninhados no conteúdo.
    let mut conteudo = String::from("BT ");
    for _ in 0..4000 {
        conteudo.push('[');
    }
    for _ in 0..4000 {
        conteudo.push(']');
    }
    conteudo.push_str(" ET");
    let corpo = format!(
        "1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n\
2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n\
3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]/Contents 4 0 R>>endobj\n\
4 0 obj<</Length {}>>stream\n{conteudo}\nendstream\nendobj",
        conteudo.len()
    );
    rodar("aninhamento", base(&corpo).as_slice());
}

#[test]
fn arquivo_truncado_e_lixo() {
    rodar(
        "truncado",
        b"%PDF-1.7\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pa",
    );
    let mut lixo = b"%PDF-1.7\n".to_vec();
    for i in 0..4096u32 {
        lixo.push((i.wrapping_mul(2_654_435_761) % 251) as u8);
    }
    rodar("lixo", &lixo);
}
