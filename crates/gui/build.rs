//! No Windows (toolchain GNU do MSYS2): embute no `cps.exe` o ícone (`dados/windows/cps.ico`) e
//! as informações de versão que o Explorador mostra em Propriedades → Detalhes. Usa o `windres`
//! do próprio toolchain; nenhuma dependência nova.
//! No Linux: exporta do `cps` as funções de liberar memória que zeram a senha.

use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rustc-check-cfg=cfg(cps_asan)");
    // As mesmas de `crates/render/build.rs`: ver `crates/render/src/liberacao_linux.rs`.
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        for nome in ["free", "realloc", "free_sized", "free_aligned_sized"] {
            println!("cargo:rustc-link-arg-bins=-Wl,--export-dynamic-symbol={nome}");
        }
    }
    let alvo_windows = env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    let gnu = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu");
    if !(alvo_windows && gnu) {
        return;
    }
    let raiz = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..");
    let icone = raiz.join("dados").join("windows").join("cps.ico");
    println!("cargo:rerun-if-changed={}", icone.display());
    let saida = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let rc = saida.join("cps.rc");
    let objeto = saida.join("cps-recursos.o");

    let versao = env::var("CARGO_PKG_VERSION").expect("versão");
    let numeros: Vec<u16> = versao
        .split(['.', '-', '+'])
        .take(3)
        .map(|p| p.parse().unwrap_or(0))
        .collect();
    let (a, b, c) = (numeros[0], numeros[1], numeros[2]);
    let icone_rc = icone.display().to_string().replace('\\', "/");
    std::fs::write(
        &rc,
        format!(
            r#"#pragma code_page(65001)
1 ICON "{icone_rc}"
1 VERSIONINFO
FILEVERSION {a},{b},{c},0
PRODUCTVERSION {a},{b},{c},0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "041604B0"
    BEGIN
      VALUE "CompanyName", "Projeto CountPDFSimple"
      VALUE "FileDescription", "CountPDFSimple — leitor de PDF"
      VALUE "FileVersion", "{versao}"
      VALUE "InternalName", "cps"
      VALUE "LegalCopyright", "GPL-3.0-or-later"
      VALUE "OriginalFilename", "cps.exe"
      VALUE "ProductName", "CountPDFSimple"
      VALUE "ProductVersion", "{versao}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0416, 1200
  END
END
"#
        ),
    )
    .expect("gravar cps.rc");

    let windres = env::var("WINDRES").unwrap_or_else(|_| "windres".into());
    let resultado = Command::new(&windres)
        .args(["-c", "65001", "-O", "coff", "-i"])
        .arg(&rc)
        .arg("-o")
        .arg(&objeto)
        .status();
    match resultado {
        Ok(s) if s.success() => {
            println!("cargo:rustc-link-arg-bin=cps={}", objeto.display());
        }
        outro => {
            // Em release (o que vai para o instalador) o ícone é obrigatório.
            let msg = format!("windres ({windres}) falhou: {outro:?}");
            if env::var("PROFILE").as_deref() == Ok("release") {
                panic!("{msg}");
            }
            println!("cargo:warning={msg}; cps.exe sem ícone");
        }
    }
}
