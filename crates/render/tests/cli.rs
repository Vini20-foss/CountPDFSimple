//! Teste de integração do binário: exercita o `main` que a mutação não alcança.

use std::path::PathBuf;
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_cps-render");

/// PDF mínimo de uma página (200x100 pt). O poppler reconstrói o xref se preciso.
const PDF: &[u8] = b"%PDF-1.4\n\
1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n\
2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n\
3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]>>endobj\n\
trailer<</Root 1 0 R/Size 4>>\n%%EOF\n";

fn fixture(nome: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    std::fs::create_dir_all(&dir).expect("criar target/tmp");
    let caminho = dir.join(nome);
    std::fs::write(&caminho, PDF).expect("gravar fixtura");
    caminho
}

#[test]
fn renderiza_pagina_unica_e_mostra_intervalo() {
    let pdf = fixture("uma-pagina.pdf");
    let saida = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("uma-pagina.png");
    let _ = std::fs::remove_file(&saida);

    let out = Command::new(BIN)
        .args(["--png", "0"])
        .arg(&pdf)
        .arg("--saida")
        .arg(&saida)
        .output()
        .expect("executar cps-render");

    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(saida.is_file(), "PNG não foi criado");
    assert!(std::fs::metadata(&saida).expect("metadata").len() > 0);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("de 1"), "stdout: {stdout}");
    assert!(stdout.contains("200x100 px"), "stdout: {stdout}");
}

#[test]
fn pagina_fora_do_intervalo_falha() {
    let pdf = fixture("fora.pdf");
    for pagina in ["1", "-1"] {
        let out = Command::new(BIN)
            .args(["--png", pagina])
            .arg(&pdf)
            .output()
            .expect("executar");
        assert!(!out.status.success(), "página {pagina} deveria falhar");
        assert_eq!(out.status.code(), Some(1));
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("fora do intervalo"),
            "stderr: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn argumento_invalido_sai_com_2() {
    let out = Command::new(BIN)
        .args(["--png", "0", "x.pdf", "--turbo"])
        .output()
        .expect("executar");
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("argumento desconhecido"));
}
