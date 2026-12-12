//! Sondas de fuga no Windows: cada caso roda num `cps-render.exe` confinado (AppContainer, job
//! object, mitigações) criado como a GUI cria, e tem de sair 0 (operação negada).
//! Saída 3 = a operação passou: falha de contenção, não se afrouxa o teste.

#![cfg(windows)]

use std::ffi::OsString;
use std::net::TcpListener;
use std::path::{Path, PathBuf};

const BIN: &str = env!("CARGO_BIN_EXE_cps-render");

fn sonda(caso: &str) -> u32 {
    let (a, b) = transporte::par().expect("pipes");
    let (entrada, saida) = b.em_handles();
    let pasta = confinamento::windows::pasta_do_conteiner().expect("pasta do AppContainer");
    let mut ambiente: Vec<(OsString, OsString)> = ["SystemRoot", "windir", "PATH"]
        .iter()
        .filter_map(|k| std::env::var_os(k).map(|v| (OsString::from(k), v)))
        .collect();
    for k in ["TEMP", "TMP", "LOCALAPPDATA"] {
        ambiente.push((k.into(), pasta.clone().into_os_string()));
    }
    let bin = Path::new(BIN);
    let argumento = caso.to_string();
    let mut p = confinamento::windows::iniciar(confinamento::windows::Pedido {
        programa: bin,
        argumentos: &["--sonda", &argumento],
        ambiente,
        diretorio: bin.parent().expect("pasta do binário"),
        entrada,
        saida,
        erro: None,
    })
    .expect("iniciar sonda confinada");
    let codigo = p.wait().expect("esperar sonda");
    drop(a);
    codigo
}

fn bloqueada(caso: &str) {
    let codigo = sonda(caso);
    assert_eq!(
        codigo, 0,
        "sonda {caso}: saída {codigo} (3 = falha de contenção)"
    );
}

#[test]
fn nao_le_arquivo_do_usuario() {
    let perfil = PathBuf::from(std::env::var_os("USERPROFILE").expect("USERPROFILE"));
    let canario = perfil.join("cps-sonda-canario.txt");
    std::fs::write(&canario, b"segredo").expect("criar canário");
    bloqueada(&format!("ler:{}", canario.display()));
    std::fs::remove_file(&canario).ok();
}

#[test]
fn nao_escreve_na_pasta_do_usuario() {
    let temp = std::env::temp_dir();
    bloqueada(&format!("escrever:{}", temp.display()));
    assert!(
        !temp.join("cps-sonda.txt").exists(),
        "o arquivo da sonda apareceu na pasta do usuário"
    );
}

#[test]
fn nao_cria_processo() {
    bloqueada("exec");
}

#[test]
fn nao_conecta_nem_no_loopback() {
    let escuta = TcpListener::bind("127.0.0.1:0").expect("escutar");
    let porta = escuta.local_addr().expect("porta").port();
    bloqueada(&format!("rede:{porta}"));
}

#[test]
fn nao_abre_o_processo_pai() {
    bloqueada(&format!("pai:{}", std::process::id()));
}

#[test]
fn memoria_acima_do_limite_do_job_e_negada() {
    bloqueada("memoria");
}

#[test]
fn memoria_executavel_e_gravavel_e_negada() {
    bloqueada("codigo");
}
