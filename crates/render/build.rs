//! Linux: exporta do `cps-render` as funções de liberar memória de `src/liberacao_linux.rs`. Sem
//! isto, só sairiam as que alguma biblioteca da máquina que compila já usa.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rustc-check-cfg=cfg(cps_asan)");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        for nome in ["free", "realloc", "free_sized", "free_aligned_sized"] {
            println!("cargo:rustc-link-arg-bins=-Wl,--export-dynamic-symbol={nome}");
        }
    }
}
