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

const FRASES: [(Idioma, &str); 9] = [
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

#[test]
fn fala_os_nove_idiomas_da_interface() {
    falar_os_nove(&mut cliente());
}

fn falar_os_nove(c: &mut Cliente) {
    for (idioma, frase) in FRASES {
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

// --- Fase 3: pacotes de idioma --------------------------------------------------------------

struct Temp(PathBuf);
impl Temp {
    fn nova(nome: &str) -> Temp {
        let p = std::env::temp_dir().join(format!("cps-voz-{nome}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Temp(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A base que vai com o leitor: núcleo, `lang/`, pt e en (como o `cps-voz-pacote gerar`).
fn base_em(destino: &std::path::Path) -> PathBuf {
    let d = destino.join("base/espeak-ng-data");
    std::fs::create_dir_all(&d).unwrap();
    for n in voz::pacote::NUCLEO {
        std::fs::copy(dados().join(n), d.join(n)).unwrap();
    }
    copiar(&dados().join("lang"), &d.join("lang"));
    for i in voz::manifesto::BASE {
        std::fs::copy(dados().join(i.dicionario()), d.join(i.dicionario())).unwrap();
    }
    d
}

#[test]
fn pacotes_reproduzem_o_manifesto() {
    use voz::manifesto::OFICIAL;
    for i in OFICIAL.idiomas() {
        let b = voz::pacote::gerar(&dados(), OFICIAL.versao, i).unwrap();
        let c = voz::instalacao::conferir(b, &OFICIAL, None).unwrap_or_else(|e| {
            panic!("{i:?}: {e} — motor mudou? rode scripts/voz/empacotar-idiomas.sh")
        });
        assert_eq!(c.idioma, i);
    }
}

#[test]
fn so_a_base_le_pt_e_en_e_avisa_o_resto() {
    let t = Temp::nova("base");
    let base = std::fs::canonicalize(base_em(&t.0)).unwrap();
    let mut c = Cliente::iniciar(&bin(), &base, Duration::from_secs(20)).unwrap();
    for (idioma, frase) in FRASES {
        let r = c.falar(idioma, frase);
        if voz::manifesto::BASE.contains(&idioma) {
            assert!(segundos(&r.unwrap()) > 0.5, "{idioma:?}");
        } else {
            assert!(
                matches!(r, Err(ErroVoz::Recusado(CodigoErro::IdiomaAusente))),
                "{idioma:?}: {r:?}"
            );
        }
    }
}

#[test]
fn base_mais_pacotes_instalados_leem_os_nove() {
    use voz::instalacao::{instalar, montar};
    use voz::manifesto::OFICIAL;
    let t = Temp::nova("pacotes");
    let base = base_em(&t.0);
    let baixados = t.0.join("Downloads");
    std::fs::create_dir_all(&baixados).unwrap();
    let vozes = t.0.join("vozes");
    for i in OFICIAL.idiomas() {
        let arq = baixados.join(OFICIAL.nome_arquivo(i));
        std::fs::write(
            &arq,
            voz::pacote::gerar(&dados(), OFICIAL.versao, i).unwrap(),
        )
        .unwrap();
        assert_eq!(instalar(&arq, &vozes, &OFICIAL), Ok(i));
    }
    let m = montar(&base, &vozes, &t.0.join("cache"), &OFICIAL).unwrap();
    assert_eq!(m.inventario.validos.len(), 7);
    assert!(m.inventario.recusados.is_empty());
    let mut c = Cliente::iniciar(&bin(), &m.pasta, Duration::from_secs(20)).unwrap();
    falar_os_nove(&mut c);
}

#[test]
fn pacote_adulterado_ou_de_outra_versao_nao_e_instalado() {
    use voz::instalacao::{Recusa, instalar};
    use voz::manifesto::OFICIAL;
    let t = Temp::nova("recusa");
    let vozes = t.0.join("vozes");
    let mut b = voz::pacote::gerar(&dados(), OFICIAL.versao, Idioma::Ru).unwrap();
    let meio = b.len() / 2;
    b[meio] ^= 1;
    let adulterado = t.0.join(OFICIAL.nome_arquivo(Idioma::Ru));
    std::fs::write(&adulterado, &b).unwrap();
    assert_eq!(
        instalar(&adulterado, &vozes, &OFICIAL),
        Err(Recusa::NaoConfere)
    );

    let velho = voz::pacote::gerar(&dados(), [1, 51, 0], Idioma::Ru).unwrap();
    let nome_velho = t.0.join("cps-voz-ru-1.51.0.cpsvoz");
    std::fs::write(&nome_velho, velho).unwrap();
    assert_eq!(
        instalar(&nome_velho, &vozes, &OFICIAL),
        Err(Recusa::OutraVersao {
            idioma: Idioma::Ru,
            versao: "1.51.0".into()
        })
    );
    assert!(!vozes.exists() || std::fs::read_dir(&vozes).unwrap().next().is_none());
}
