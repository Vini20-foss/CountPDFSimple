//! Sondas de fuga no Windows: cada caso roda num `cps-render.exe` confinado (AppContainer, job
//! object, mitigações) criado como a GUI cria, e tem de sair 0 (operação negada).
//! Saída 3 = a operação passou: falha de contenção, não se afrouxa o teste.

#![cfg(windows)]

use std::ffi::OsString;
use std::net::TcpListener;
use std::path::PathBuf;

const BIN: &str = env!("CARGO_BIN_EXE_cps-render");

/// O binário compilado ou, com `CPS_RENDER_BIN`, uma cópia empacotada (pasta com as DLLs e a ACL
/// de quem instala), para testar o confinamento como ele fica instalado.
fn binario() -> PathBuf {
    std::env::var_os("CPS_RENDER_BIN").map_or_else(|| PathBuf::from(BIN), PathBuf::from)
}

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
    let bin = binario();
    let bin = bin.as_path();
    let argumento = caso.to_string();
    // stderr da sonda num arquivo, para o relatório da falha dizer o que aconteceu.
    let registro = std::env::temp_dir().join(format!(
        "cps-sonda-{}-{}.txt",
        std::process::id(),
        caso.split(':').next().unwrap_or("x")
    ));
    let erro = std::fs::File::create(&registro).expect("arquivo do stderr");
    let mut p = confinamento::windows::iniciar(confinamento::windows::Pedido {
        programa: bin,
        argumentos: &["--sonda", &argumento],
        ambiente,
        diretorio: bin.parent().expect("pasta do binário"),
        entrada,
        saida,
        erro: Some(erro.into()),
    })
    .expect("iniciar sonda confinada");
    let codigo = p.wait().expect("esperar sonda");
    drop(a);
    if let Ok(texto) = std::fs::read_to_string(&registro) {
        eprint!("[{caso}] {texto}");
    }
    let _ = std::fs::remove_file(&registro);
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

/// Escuta em `endereco` e diz se alguém conectou enquanto `acao` rodava (e um pouco depois).
fn houve_conexao(escuta: TcpListener, acao: impl FnOnce()) -> bool {
    escuta.set_nonblocking(true).expect("não bloqueante");
    acao();
    let fim = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while std::time::Instant::now() < fim {
        if escuta.accept().is_ok() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    false
}

/// Vetor do vazamento de hash NTLM (GoToR/Launch/stream externo apontando para `\\host\…`):
/// o renderizador nem tenta a conexão SMB. Só roda se a 445 do loopback estiver livre (sem
/// servidor SMB local), que é quando dá para observar a tentativa.
#[test]
fn caminho_unc_smb_nao_gera_conexao() {
    let Ok(escuta) = TcpListener::bind("127.0.0.1:445") else {
        eprintln!("445 ocupada (servidor SMB local): teste de SMB não observável aqui");
        return;
    };
    let conectou = houve_conexao(escuta, || {
        bloqueada(r"unc:\\127.0.0.1\compartilhado\canario.pdf");
    });
    assert!(
        !conectou,
        "o renderizador confinado tentou SMB em 127.0.0.1:445"
    );
}

/// O mesmo por WebDAV (`\\host@porta\…`): quem conecta é o serviço WebClient, fora da sandbox,
/// com as credenciais do usuário. Tem de falhar antes de chegar lá.
#[test]
fn caminho_unc_webdav_nao_gera_conexao() {
    let escuta = TcpListener::bind("127.0.0.1:0").expect("escutar");
    let porta = escuta.local_addr().expect("porta").port();
    let conectou = houve_conexao(escuta, || {
        bloqueada(&format!(r"unc:\\127.0.0.1@{porta}\dav\canario.pdf"));
    });
    assert!(
        !conectou,
        "o renderizador confinado disparou WebDAV em 127.0.0.1:{porta}"
    );
}

#[test]
fn nao_captura_a_tela() {
    bloqueada("tela");
}

#[test]
fn nao_instala_gancho_de_teclado() {
    bloqueada("gancho");
}

#[test]
fn nao_le_a_area_de_transferencia() {
    bloqueada("area");
}

#[test]
fn nao_le_o_registro_do_usuario() {
    bloqueada("registro");
}

#[test]
fn nao_le_titulos_de_outras_janelas() {
    bloqueada("janelas");
}
