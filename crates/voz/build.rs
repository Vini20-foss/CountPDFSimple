//! Com a feature `motor`, liga com o espeak-ng compilado por `scripts/voz/construir-espeak.sh`.
//! Sem ela, não faz nada (o lado da GUI não precisa do motor).

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=CPS_ESPEAK_DIR");
    if std::env::var_os("CARGO_FEATURE_MOTOR").is_none()
        || std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux")
    {
        return;
    }
    let pasta = match std::env::var_os("CPS_ESPEAK_DIR") {
        Some(p) => PathBuf::from(p),
        None => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/espeak-ng"),
    };
    let lib = pasta.join("lib");
    let principal = lib.join("libespeak-ng.a");
    println!("cargo:rerun-if-changed={}", principal.display());
    if !principal.is_file() {
        panic!(
            "feature `motor`: {} não existe. Rode scripts/voz/construir-espeak.sh \
             (ou aponte CPS_ESPEAK_DIR para a pasta que ele gerou).",
            principal.display()
        );
    }
    println!("cargo:rustc-link-search=native={}", lib.display());
    println!("cargo:rustc-link-lib=static=espeak-ng");
    println!("cargo:rustc-link-lib=static=ucd");
    println!("cargo:rustc-link-lib=static=speechPlayer");
    // partes do espeak-ng 1.52 são C++ (speechPlayer, mesmo desligado, entra no .a)
    println!("cargo:rustc-link-lib=dylib=stdc++");
}
