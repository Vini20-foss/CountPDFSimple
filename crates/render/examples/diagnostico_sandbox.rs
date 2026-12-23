//! Diagnóstico da sandbox Windows: sobe o `cps-render.exe` confinado (`--sonda nada`) com o
//! conjunto completo de mitigações e depois tirando uma de cada vez, e imprime o código de saída
//! de cada combinação. 0 = subiu e se viu confinado; 0xC0000142 = uma DLL não inicializou.
//! Não afrouxa nada: só mostra qual barreira impede o processo de subir numa versão do Windows.
//!
//! Uso: `cargo run -p render --example diagnostico_sandbox -- <caminho do cps-render.exe>`

#[cfg(windows)]
fn main() {
    use confinamento::windows::{Ajustes, MITIGACOES, Pedido, iniciar_com, pasta_do_conteiner};
    use std::ffi::OsString;
    use std::path::PathBuf;

    let bin = PathBuf::from(std::env::args().nth(1).expect("caminho do cps-render.exe"));
    let pasta = pasta_do_conteiner().expect("pasta do AppContainer");
    let rodar = |ajustes: Ajustes| -> String {
        let (a, b) = transporte::par().expect("pipes");
        let (entrada, saida) = b.em_handles();
        let mut ambiente: Vec<(OsString, OsString)> = ["SystemRoot", "windir", "PATH"]
            .iter()
            .filter_map(|k| std::env::var_os(k).map(|v| (OsString::from(k), v)))
            .collect();
        for k in ["TEMP", "TMP", "LOCALAPPDATA"] {
            ambiente.push((k.into(), pasta.clone().into_os_string()));
        }
        let resultado = iniciar_com(
            Pedido {
                programa: &bin,
                argumentos: &["--sonda", "nada"],
                ambiente,
                diretorio: bin.parent().expect("pasta"),
                entrada,
                saida,
                erro: None,
            },
            ajustes,
        )
        .and_then(|mut p| p.wait());
        drop(a);
        match resultado {
            Ok(c) => format!("{c:#x}"),
            Err(e) => format!("erro ao criar: {e}"),
        }
    };

    println!("completo: {}", rodar(Ajustes::PADRAO));
    println!(
        "sem restrições de interface: {}",
        rodar(Ajustes {
            restricoes_interface: 0,
            ..Ajustes::PADRAO
        })
    );
    println!(
        "sem mitigações e sem restrições: {}",
        rodar(Ajustes {
            mitigacoes: 0,
            restricoes_interface: 0
        })
    );
    for bit in 0..64 {
        let m = 1u64 << bit;
        if MITIGACOES & m != 0 {
            println!(
                "sem a mitigação 1<<{bit}: {}",
                rodar(Ajustes {
                    mitigacoes: MITIGACOES & !m,
                    ..Ajustes::PADRAO
                })
            );
        }
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("diagnóstico só no Windows");
}
