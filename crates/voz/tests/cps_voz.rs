//! Testes do `cps-voz` de verdade: confinado, com o motor 1.52 de
//! `scripts/voz/construir-espeak.sh`. Só rodam com `--features motor`.

#![cfg(all(target_os = "linux", feature = "motor"))]

use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use voz::cliente::{Cliente, ErroVoz};
use voz::protocolo::{CodigoErro, Idioma, MAX_TEXTO, TAXA};

fn bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_cps-voz"))
}

fn dados() -> PathBuf {
    let base = std::env::var_os("CPS_ESPEAK_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/espeak-ng")
        });
    let d = base.join("espeak-ng-data");
    std::fs::canonicalize(&d).unwrap_or_else(|e| panic!("{}: {e}", d.display()))
}

fn cliente() -> Cliente {
    Cliente::iniciar(&bin(), &dados(), Duration::from_secs(20)).expect("iniciar cps-voz")
}

fn segundos(pcm: &[u8]) -> f64 {
    pcm.len() as f64 / 2.0 / TAXA as f64
}

#[test]
fn fala_os_nove_idiomas_da_interface() {
    let mut c = cliente();
    let frases = [
        (Idioma::Pt, "Olá, este é um teste de leitura."),
        (Idioma::En, "Hello, this is a reading test."),
        (Idioma::Es, "Hola, esta es una prueba de lectura."),
        (Idioma::Ru, "Привет, это проверка чтения."),
        (Idioma::Zh, "你好，这是朗读测试。"),
        (Idioma::Ar, "مرحبا، هذا اختبار للقراءة."),
        (Idioma::Hi, "नमस्ते, यह पढ़ने की परीक्षा है।"),
        (Idioma::Ko, "안녕하세요, 읽기 시험입니다."),
        (Idioma::Ja, "こんにちは、よみあげのてすとです。"),
    ];
    for (idioma, frase) in frases {
        let pcm = c
            .falar(idioma, frase)
            .unwrap_or_else(|e| panic!("{idioma:?}: {e}"));
        let s = segundos(&pcm);
        assert!((0.5..20.0).contains(&s), "{idioma:?}: {s:.2} s");
    }
}

#[test]
fn ssml_e_fonemas_sao_lidos_como_texto() {
    let mut c = cliente();
    // Se o SSML valesse, a pausa sozinha daria 30 s.
    let pcm = c.falar(Idioma::En, "<break time=\"30s\"/>").unwrap();
    assert!(
        segundos(&pcm) < 10.0,
        "{:.1} s: SSML interpretado?",
        segundos(&pcm)
    );
    // Com fonemas ligados, [[...]] viraria fonemas; lido como texto, soletra os colchetes.
    let literal = c.falar(Idioma::En, "[[h@'loU]]").unwrap();
    let palavra = c.falar(Idioma::En, "hello").unwrap();
    assert!(
        literal.len() > palavra.len(),
        "[[…]] não deveria soar como a palavra"
    );
}

#[test]
fn texto_maximo_cabe_no_teto() {
    let mut c = cliente();
    let texto = "Leitura longa para testar o teto do áudio. "
        .repeat(30)
        .chars()
        .take(MAX_TEXTO / 2)
        .collect::<String>();
    let pcm = c.falar(Idioma::Pt, &texto).unwrap();
    assert!(segundos(&pcm) > 10.0);
}

#[test]
fn pedido_que_a_gui_nao_mandaria_e_recusado_pelo_proprio_cps_voz() {
    let mut c = cliente();
    // controle no texto, montado à mão (a GUI recusaria antes)
    let mut ruim = vec![0x56, 1, 1, Idioma::Pt as u8];
    let t = "a\u{1b}b".as_bytes();
    ruim.extend_from_slice(&(t.len() as u16).to_le_bytes());
    ruim.extend_from_slice(t);
    assert!(matches!(
        c.falar_bruto(&ruim),
        Err(ErroVoz::Recusado(CodigoErro::Pedido))
    ));
    // idioma inexistente
    assert!(matches!(
        c.falar_bruto(&[0x56, 1, 1, 99, 1, 0, b'a']),
        Err(ErroVoz::Recusado(CodigoErro::Pedido))
    ));
    // o processo continua servindo depois de recusar
    assert!(!c.falar(Idioma::Pt, "ainda funciona").unwrap().is_empty());
}

#[test]
fn idioma_sem_dicionario_e_recusado_sem_derrubar() {
    // cópia da pasta sem o dicionário russo
    let tmp = std::env::temp_dir().join(format!("cps-voz-teste-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let copia = tmp.join("espeak-ng-data");
    copiar(&dados(), &copia);
    std::fs::remove_file(copia.join("ru_dict")).unwrap();
    let mut c = Cliente::iniciar(&bin(), &copia, Duration::from_secs(20)).unwrap();
    assert!(matches!(
        c.falar(Idioma::Ru, "Привет"),
        Err(ErroVoz::Recusado(CodigoErro::IdiomaAusente))
    ));
    assert!(!c.falar(Idioma::Pt, "o português segue").unwrap().is_empty());
    drop(c);
    std::fs::remove_dir_all(&tmp).unwrap();
}

#[test]
fn fechar_o_socket_encerra_o_processo() {
    let c = cliente();
    let pid = c.pid() as i32;
    drop(c);
    // SAFETY: kill com sinal 0 só consulta se o processo existe.
    let vivo = unsafe { libc::kill(pid, 0) } == 0;
    assert!(!vivo, "cps-voz continuou vivo depois do cliente");
}

fn sonda(caso: &str) -> std::process::ExitStatus {
    Command::new(bin())
        .env_clear()
        .args(["--sonda", caso, "--dados"])
        .arg(dados())
        .status()
        .expect("executar sonda")
}

#[test]
fn sondas_dentro_do_confinamento() {
    for caso in ["fala", "ler-fora", "gravar-dados", "gravar-tmp"] {
        assert!(sonda(caso).success(), "sonda {caso} escapou");
    }
    for caso in ["socket", "exec"] {
        let st = sonda(caso);
        assert_eq!(st.signal(), Some(libc::SIGSYS), "sonda {caso}: {st:?}");
    }
}

#[test]
fn pasta_relativa_ou_inexistente_e_recusada() {
    assert!(Cliente::iniciar(&bin(), std::path::Path::new("rel"), Duration::from_secs(1)).is_err());
    let st = Command::new(bin())
        .args(["--sonda", "fala", "--dados", "/caminho/que/nao/existe"])
        .status()
        .unwrap();
    assert!(!st.success());
}

fn copiar(de: &std::path::Path, para: &std::path::Path) {
    std::fs::create_dir_all(para).unwrap();
    for e in std::fs::read_dir(de).unwrap() {
        let e = e.unwrap();
        let alvo = para.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copiar(&e.path(), &alvo);
        } else {
            std::fs::copy(e.path(), alvo).unwrap();
        }
    }
}
