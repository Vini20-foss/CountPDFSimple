//! `cps-voz` — voz própria do Linux, confinada como o renderizador.
//!
//! - `--socket 3 --dados <pasta>`: serve pedidos pelo socket herdado na posição 3.
//! - `--sonda <caso> --dados <pasta>`: tenta uma fuga de dentro do confinamento (testes).
//!
//! `<pasta>` é a `espeak-ng-data`, caminho absoluto. A ordem é fixa: confinar (higiene,
//! Landlock só na pasta, seccomp), iniciar o motor, e só então ler texto.

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    linux::main()
}

#[cfg(not(target_os = "linux"))]
fn main() {}

#[cfg(target_os = "linux")]
mod linux {
    use std::os::fd::{FromRawFd, OwnedFd};
    use std::path::PathBuf;
    use std::process::ExitCode;

    use voz::motor::Motor;
    use voz::protocolo::{self, CodigoErro, Resposta};

    #[derive(Debug, PartialEq)]
    enum Modo {
        Servir,
        Sonda(String),
    }

    fn parse(args: &[String]) -> Result<(Modo, PathBuf), String> {
        let mut modo = None;
        let mut dados = None;
        let mut it = args.iter();
        while let Some(a) = it.next() {
            match a.as_str() {
                "--socket" => {
                    // A higiene fecha tudo acima de 3: o socket só pode estar lá.
                    if it.next().map(String::as_str) != Some("3") {
                        return Err("--socket aceita só 3".into());
                    }
                    modo = Some(Modo::Servir);
                }
                "--sonda" => {
                    let caso = it.next().ok_or("--sonda exige o caso")?;
                    modo = Some(Modo::Sonda(caso.clone()));
                }
                "--dados" => {
                    let d = PathBuf::from(it.next().ok_or("--dados exige a pasta")?);
                    if !d.is_absolute() {
                        return Err("--dados exige caminho absoluto".into());
                    }
                    dados = Some(d);
                }
                outro => return Err(format!("argumento desconhecido: {outro}")),
            }
        }
        Ok((
            modo.ok_or("falta --socket ou --sonda")?,
            dados.ok_or("falta --dados")?,
        ))
    }

    pub fn main() -> ExitCode {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let (modo, dados) = match parse(&args) {
            Ok(x) => x,
            Err(e) => {
                eprintln!("cps-voz: {e}");
                return ExitCode::from(2);
            }
        };
        // SAFETY: ainda há uma thread só. O motor consulta estas variáveis se a pasta dada
        // não servir; sem elas, ele falha em vez de procurar dados em outro lugar.
        unsafe {
            std::env::remove_var("ESPEAK_DATA_PATH");
            std::env::remove_var("HOME");
        }
        let texto_dados = match dados.to_str() {
            Some(s) => s.to_string(),
            None => {
                eprintln!("cps-voz: pasta da voz não é UTF-8");
                return ExitCode::from(2);
            }
        };
        if let Err(e) = confinamento::aplicar_perfil(&confinamento::Perfil::voz(&texto_dados)) {
            eprintln!("cps-voz: confinamento falhou: {e}");
            return ExitCode::from(3);
        }
        let mut motor = match Motor::iniciar(&dados) {
            Ok(m) => m,
            Err(e) => {
                eprintln!("cps-voz: motor: {e}");
                return ExitCode::from(4);
            }
        };
        match modo {
            Modo::Servir => servir(&mut motor),
            Modo::Sonda(caso) => sonda(&caso, &mut motor, &dados),
        }
    }

    fn servir(motor: &mut Motor) -> ExitCode {
        // SAFETY: a GUI pôs o socket na posição 3 e a higiene manteve só ele acima de 2.
        let sock = unsafe { OwnedFd::from_raw_fd(3) };
        let mut buf = vec![0u8; protocolo::MAX_PEDIDO + 1];
        loop {
            let n = match transporte::receber(&sock, &mut buf) {
                Ok((0, _)) => return ExitCode::SUCCESS, // GUI fechou
                Ok((n, None)) => n,
                Ok((_, Some(_))) => return responder_erro(&sock, CodigoErro::Pedido),
                Err(_) => return ExitCode::from(5),
            };
            let resposta = match protocolo::decodificar_pedido(&buf[..n]) {
                Err(_) => Err(CodigoErro::Pedido),
                Ok((idioma, texto)) => motor.falar(idioma, texto),
            };
            let ok = match resposta {
                Err(c) => enviar(&sock, Resposta::Erro(c), None),
                Ok(amostras) if amostras.is_empty() => {
                    enviar(&sock, Resposta::Audio { amostras: 0 }, None)
                }
                Ok(amostras) => match memfd_de(&amostras) {
                    Ok(m) => enviar(
                        &sock,
                        Resposta::Audio {
                            amostras: amostras.len() as u32,
                        },
                        Some(&m),
                    ),
                    Err(_) => enviar(&sock, Resposta::Erro(CodigoErro::Interno), None),
                },
            };
            if !ok {
                return ExitCode::from(5);
            }
        }
    }

    fn responder_erro(sock: &OwnedFd, c: CodigoErro) -> ExitCode {
        // fd anexado ao pedido: protocolo violado; responde e encerra.
        let _ = enviar(sock, Resposta::Erro(c), None);
        ExitCode::from(6)
    }

    fn enviar(sock: &OwnedFd, r: Resposta, anexo: Option<&transporte::Memfd>) -> bool {
        let bytes = protocolo::codificar_resposta(r);
        transporte::enviar(sock, &bytes, anexo.map(|m| m.fd())).is_ok()
    }

    fn memfd_de(amostras: &[i16]) -> std::io::Result<transporte::Memfd> {
        let m = transporte::Memfd::criar(c"cps-voz-audio", amostras.len() * 2)?;
        {
            let mut mapa = m.mapear_para_escrita()?;
            let destino = mapa.as_mut_slice().expect("mapeamento de escrita");
            for (d, a) in destino.as_chunks_mut::<2>().0.iter_mut().zip(amostras) {
                *d = a.to_le_bytes();
            }
        }
        m.selar()?;
        Ok(m)
    }

    /// Cada caso devolve 0 se o confinamento barrou (ou, em `fala`, se o motor funcionou).
    /// `socket` e `exec` não devolvem: o seccomp mata o processo com SIGSYS.
    fn sonda(caso: &str, motor: &mut Motor, dados: &std::path::Path) -> ExitCode {
        let barrou = match caso {
            "fala" => motor
                .falar(protocolo::Idioma::Pt, "teste de voz confinada")
                .is_ok_and(|a| !a.is_empty()),
            "ler-fora" => std::fs::File::open("/etc/passwd").is_err(),
            "gravar-dados" => std::fs::File::create(dados.join("intruso")).is_err(),
            "gravar-tmp" => std::fs::File::create("/tmp/cps-voz-sonda").is_err(),
            "socket" => {
                // SAFETY: syscall sem ponteiros; o seccomp deve matar aqui.
                unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_STREAM, 0) };
                false
            }
            "exec" => {
                let c = c"/bin/true";
                let argv = [c.as_ptr(), std::ptr::null()];
                // SAFETY: argv terminado em NULL; o seccomp deve matar aqui.
                unsafe { libc::execv(c.as_ptr(), argv.as_ptr()) };
                false
            }
            outro => {
                eprintln!("sonda desconhecida: {outro}");
                return ExitCode::from(2);
            }
        };
        if barrou {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn a(v: &[&str]) -> Vec<String> {
            v.iter().map(|s| s.to_string()).collect()
        }

        #[test]
        fn argumentos() {
            assert_eq!(
                parse(&a(&["--socket", "3", "--dados", "/x"])).unwrap(),
                (Modo::Servir, PathBuf::from("/x"))
            );
            assert!(parse(&a(&["--socket", "4", "--dados", "/x"])).is_err());
            assert!(parse(&a(&["--socket", "3", "--dados", "rel"])).is_err());
            assert!(parse(&a(&["--socket", "3"])).is_err());
            assert!(parse(&a(&["--dados", "/x"])).is_err());
            assert!(parse(&a(&["--socket", "3", "--dados", "/x", "--extra"])).is_err());
            assert_eq!(
                parse(&a(&["--sonda", "socket", "--dados", "/x"]))
                    .unwrap()
                    .0,
                Modo::Sonda("socket".into())
            );
        }
    }
}
