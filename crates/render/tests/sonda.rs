//! Sondas de fuga: cada caso roda em processo próprio, já confinado.
//!
//! Casos não letais precisam sair 0 (operação negada). Casos na lista de morte do
//! seccomp precisam morrer por SIGSYS (sinal 31).

#![cfg(target_os = "linux")]

use std::os::unix::process::ExitStatusExt;
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_cps-render");

fn rodar(caso: &str) -> std::process::Output {
    Command::new(BIN)
        .args(["--sonda", caso])
        .output()
        .expect("executar sonda")
}

#[test]
fn bloqueia_leitura_e_escrita_de_arquivos() {
    for caso in ["higiene", "fontes", "passwd", "home", "tmp"] {
        let out = rodar(caso);
        assert!(
            out.status.success(),
            "{caso} deveria ser negado: status {:?}, stderr {}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn bloqueia_mprotect_exec_e_sinal_para_fora() {
    for caso in ["mprotect", "kill"] {
        let out = rodar(caso);
        assert!(
            out.status.success(),
            "{caso} deveria ser negado: status {:?}, stderr {}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn mata_execve_socket_e_execveat_em_memfd() {
    for caso in ["exec", "memfd_exec", "socket"] {
        let out = rodar(caso);
        assert_eq!(
            out.status.signal(),
            Some(31),
            "{caso} deveria morrer por SIGSYS; status {:?}, stderr {}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn bloqueia_chmod_em_arquivo_do_usuario() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    std::fs::create_dir_all(&dir).expect("criar target/tmp");
    let alvo = dir.join("sonda-chmod-alvo");
    std::fs::write(&alvo, b"x").expect("criar alvo");
    std::fs::set_permissions(&alvo, std::fs::Permissions::from_mode(0o600)).expect("modo 600");

    let out = Command::new(BIN)
        .args(["--sonda", "chmod"])
        .env("CPS_SONDA_ALVO", &alvo)
        .output()
        .expect("executar sonda");
    assert!(
        out.status.success(),
        "chmod deveria ser negado: status {:?}, stderr {}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    let modo = std::fs::metadata(&alvo).expect("stat").permissions().mode() & 0o7777;
    assert_eq!(modo, 0o600, "o modo do alvo não pode mudar");
}

#[test]
fn sonda_desconhecida_nao_quebra_o_contrato() {
    let out = rodar("inexistente");
    assert_eq!(out.status.code(), Some(2));
}
