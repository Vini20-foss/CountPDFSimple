//! `cps-voz-pacote` — gera a base e os pacotes de idioma da voz interna (mantenedor e CI).
//!
//! - `gerar <espeak-ng-data> <saída>`: escreve `<saída>/base/espeak-ng-data` (núcleo, `lang/`,
//!   pt e en), um `cps-voz-<código>-<versão>.cpsvoz` por idioma de fora da base e o
//!   `SHA384SUMS`; imprime a tabela para `src/manifesto.rs`.
//! - `conferir <saída>`: confere os pacotes da pasta contra o manifesto compilado.
//!
//! Uso pelo `scripts/voz/empacotar-idiomas.sh`.

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    linux::main()
}

#[cfg(not(target_os = "linux"))]
fn main() {}

#[cfg(target_os = "linux")]
mod linux {
    use std::fs;
    use std::io;
    use std::path::Path;
    use std::process::ExitCode;

    use voz::instalacao;
    use voz::manifesto::{self, BASE, OFICIAL};
    use voz::pacote;
    use voz::protocolo::Idioma;

    pub fn main() -> ExitCode {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let r = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
            ["gerar", dados, saida] => gerar(Path::new(dados), Path::new(saida)),
            ["conferir", saida] => conferir(Path::new(saida)),
            _ => Err(io::Error::other(
                "uso: cps-voz-pacote gerar <espeak-ng-data> <saída> | conferir <saída>",
            )),
        };
        match r {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("cps-voz-pacote: {e}");
                ExitCode::FAILURE
            }
        }
    }

    fn copiar_arvore(de: &Path, para: &Path) -> io::Result<()> {
        fs::create_dir_all(para)?;
        let mut nomes: Vec<_> = fs::read_dir(de)?.filter_map(Result::ok).collect();
        nomes.sort_by_key(|e| e.file_name());
        for e in nomes {
            let destino = para.join(e.file_name());
            if e.file_type()?.is_dir() {
                copiar_arvore(&e.path(), &destino)?;
            } else {
                fs::copy(e.path(), destino)?;
            }
        }
        Ok(())
    }

    fn gerar(dados: &Path, saida: &Path) -> io::Result<()> {
        let base = saida.join("base/espeak-ng-data");
        if base.exists() {
            fs::remove_dir_all(&base)?;
        }
        fs::create_dir_all(&base)?;
        for n in pacote::NUCLEO {
            fs::copy(dados.join(n), base.join(n))?;
        }
        copiar_arvore(&dados.join("lang"), &base.join("lang"))?;
        for i in BASE {
            fs::copy(dados.join(i.dicionario()), base.join(i.dicionario()))?;
        }
        let mut somas = String::new();
        let mut tabela = String::new();
        for i in Idioma::TODOS.into_iter().filter(|i| !BASE.contains(i)) {
            let bytes = pacote::gerar(dados, OFICIAL.versao, i)?;
            let nome = OFICIAL.nome_arquivo(i);
            let h = manifesto::hex(&instalacao::sha384(&bytes));
            fs::write(saida.join(&nome), &bytes)?;
            somas.push_str(&format!("{h}  {nome}\n"));
            tabela.push_str(&format!("    (Idioma::{i:?}, \"{h}\"),\n"));
            eprintln!("{nome}: {} KiB", bytes.len() / 1024);
        }
        fs::write(saida.join("SHA384SUMS"), somas)?;
        println!("{tabela}");
        Ok(())
    }

    fn conferir(saida: &Path) -> io::Result<()> {
        let mut falhas = 0;
        for i in OFICIAL.idiomas() {
            let nome = OFICIAL.nome_arquivo(i);
            let r = instalacao::ler_limitado(&saida.join(&nome))
                .and_then(|b| instalacao::conferir(b, &OFICIAL, Some(&nome)));
            match r {
                Ok(c) if c.idioma == i => println!("ok     {nome}"),
                Ok(c) => {
                    falhas += 1;
                    println!("ERRADO {nome}: é {:?}", c.idioma);
                }
                Err(e) => {
                    falhas += 1;
                    println!("ERRADO {nome}: {e}");
                }
            }
        }
        if falhas > 0 {
            return Err(io::Error::other(format!(
                "{falhas} pacote(s) fora do manifesto"
            )));
        }
        Ok(())
    }
}
