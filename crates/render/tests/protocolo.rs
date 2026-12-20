//! Integração do modo protocolo: sobe o binário, entrega o PDF por SCM_RIGHTS,
//! renderiza uma página e confere o memfd selado.

#![cfg(target_os = "linux")]

use std::os::fd::{AsFd, AsRawFd, FromRawFd, IntoRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use protocolo::{Pedido, Resposta};
use transporte::{SELOS_BITMAP, enviar, par, receber, selos_esperados};

const BIN: &str = env!("CARGO_BIN_EXE_cps-render");

const PDF: &[u8] = b"%PDF-1.4\n\
1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n\
2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n\
3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]>>endobj\n\
trailer<</Root 1 0 R/Size 4>>\n%%EOF\n";

fn quadro(id: u32, pedido: &Pedido) -> Vec<u8> {
    protocolo::codificar_pedido(id, pedido)
        .expect("codificar pedido")
        .to_vec()
}

fn ler_resposta(sock: &OwnedFd, esperado_id: u32) -> (Resposta, Option<OwnedFd>) {
    let mut buf = vec![0u8; protocolo::CABECALHO_LEN + protocolo::MAX_MENSAGEM];
    let (n, fd) = receber(sock, &mut buf).expect("receber resposta");
    let (id, resposta) = protocolo::decodificar_resposta(&buf[..n]).expect("decodificar resposta");
    assert_eq!(id, esperado_id, "id da resposta não casa com o pedido");
    (resposta, fd)
}

#[test]
fn serve_documento_por_socket_com_fd_e_memfd_selado() {
    let (gui, render) = par().expect("socketpair");

    let mut cmd = Command::new(BIN);
    cmd.arg("--socket")
        .arg("3")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    // SAFETY: pre_exec roda depois do fork; dup2 é async-signal-safe. O filho recebe o
    // socket do renderizador na posição 3, como o protocolo define.
    unsafe {
        cmd.pre_exec(move || {
            if libc::dup2(render.as_raw_fd(), 3) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut filho = cmd.spawn().expect("iniciar cps-render");
    drop(cmd);

    // PDF em disco temporário de teste; o filho recebe só o descritor.
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    std::fs::create_dir_all(&dir).expect("criar target/tmp");
    let caminho = dir.join("protocolo-uma-pagina.pdf");
    std::fs::write(&caminho, PDF).expect("gravar PDF");
    let arquivo = std::fs::File::open(&caminho).expect("abrir PDF");
    // SAFETY: o descritor é nosso e passa a ser do OwnedFd.
    let pdf = unsafe { OwnedFd::from_raw_fd(arquivo.into_raw_fd()) };

    enviar(
        &gui,
        &quadro(10, &Pedido::Abrir { senha: None }),
        Some(pdf.as_fd()),
    )
    .expect("enviar Abrir");
    let (resposta, anexo) = ler_resposta(&gui, 10);
    assert_eq!(
        resposta,
        Resposta::Aberto {
            paginas: 1,
            javascript: false,
            anexos: 0,
            midia: false
        }
    );
    assert!(anexo.is_none(), "Aberto não deve trazer fd");

    enviar(
        &gui,
        &quadro(
            11,
            &Pedido::Renderizar {
                pagina: 0,
                escala: 1.0,
            },
        ),
        None,
    )
    .expect("enviar Renderizar");
    let (resposta, anexo) = ler_resposta(&gui, 11);
    assert_eq!(
        resposta,
        Resposta::Pagina {
            pagina: 0,
            largura: 200,
            altura: 100,
            stride: 800
        }
    );
    let bitmap = anexo.expect("Pagina deve trazer o memfd");
    assert!(
        selos_esperados(bitmap.as_raw_fd(), SELOS_BITMAP).expect("ler selos"),
        "memfd do bitmap chegou sem os selos exigidos"
    );
    let bytes = std::fs::metadata(format!("/proc/self/fd/{}", bitmap.as_raw_fd()))
        .expect("metadata do memfd")
        .len();
    assert_eq!(bytes, 800 * 100);

    enviar(
        &gui,
        &quadro(
            12,
            &Pedido::Miniatura {
                pagina: 0,
                largura: 160,
            },
        ),
        None,
    )
    .expect("enviar Miniatura");
    let (resposta, anexo) = ler_resposta(&gui, 12);
    assert_eq!(
        resposta,
        Resposta::Miniatura {
            pagina: 0,
            largura: 160,
            altura: 80,
            stride: 640
        }
    );
    let miniatura = anexo.expect("miniatura deve trazer memfd");
    assert!(selos_esperados(miniatura.as_raw_fd(), SELOS_BITMAP).expect("selos"));

    enviar(
        &gui,
        &quadro(
            13,
            &Pedido::Tamanho {
                pagina: 0,
                escala: 1.0,
            },
        ),
        None,
    )
    .expect("enviar Tamanho");
    let (resposta, anexo) = ler_resposta(&gui, 13);
    assert_eq!(
        resposta,
        Resposta::Tamanho {
            pagina: 0,
            largura: 200,
            altura: 100
        }
    );
    assert!(anexo.is_none());

    enviar(
        &gui,
        &quadro(
            14,
            &Pedido::Tile {
                pagina: 0,
                escala: 1.0,
                x: 0,
                y: 0,
                largura: 512,
                altura: 512,
            },
        ),
        None,
    )
    .expect("enviar Tile");
    let (resposta, anexo) = ler_resposta(&gui, 14);
    assert_eq!(
        resposta,
        Resposta::Tile {
            pagina: 0,
            x: 0,
            y: 0,
            largura: 200,
            altura: 100,
            stride: 800,
            pagina_largura: 200,
            pagina_altura: 100,
        }
    );
    let tile = anexo.expect("tile deve trazer memfd");
    assert!(selos_esperados(tile.as_raw_fd(), SELOS_BITMAP).expect("selos"));

    enviar(
        &gui,
        &quadro(
            15,
            &Pedido::Tile {
                pagina: 0,
                escala: 1.0,
                x: 100,
                y: 50,
                largura: 512,
                altura: 512,
            },
        ),
        None,
    )
    .expect("enviar Tile recortado");
    let (resposta, _) = ler_resposta(&gui, 15);
    assert_eq!(
        resposta,
        Resposta::Tile {
            pagina: 0,
            x: 100,
            y: 50,
            largura: 100,
            altura: 50,
            stride: 400,
            pagina_largura: 200,
            pagina_altura: 100,
        }
    );

    enviar(&gui, &quadro(16, &Pedido::Encerrar), None).expect("enviar Encerrar");
    let status = filho.wait().expect("esperar o filho");
    assert!(status.success(), "cps-render saiu com {status}");
}

#[test]
fn recusa_renderizar_sem_documento() {
    let (gui, render) = par().expect("socketpair");
    let mut cmd = Command::new(BIN);
    cmd.arg("--socket")
        .arg("3")
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    // SAFETY: idem acima.
    unsafe {
        cmd.pre_exec(move || {
            if libc::dup2(render.as_raw_fd(), 3) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut filho = cmd.spawn().expect("iniciar cps-render");
    drop(cmd);

    enviar(
        &gui,
        &quadro(
            1,
            &Pedido::Renderizar {
                pagina: 0,
                escala: 1.0,
            },
        ),
        None,
    )
    .expect("enviar Renderizar");
    let (resposta, anexo) = ler_resposta(&gui, 1);
    assert_eq!(resposta, Resposta::Erro { codigo: 2 });
    assert!(anexo.is_none());

    enviar(&gui, &quadro(2, &Pedido::Encerrar), None).expect("enviar Encerrar");
    assert!(filho.wait().expect("esperar").success());
}

#[test]
fn recusa_abrir_sem_fd_anexado() {
    let (gui, render) = par().expect("socketpair");
    let mut cmd = Command::new(BIN);
    cmd.arg("--socket")
        .arg("3")
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    // SAFETY: idem acima.
    unsafe {
        cmd.pre_exec(move || {
            if libc::dup2(render.as_raw_fd(), 3) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut filho = cmd.spawn().expect("iniciar cps-render");
    drop(cmd);

    enviar(&gui, &quadro(7, &Pedido::Abrir { senha: None }), None).expect("enviar Abrir");
    let (resposta, anexo) = ler_resposta(&gui, 7);
    assert_eq!(resposta, Resposta::Erro { codigo: 1 });
    assert!(anexo.is_none());

    enviar(&gui, &quadro(8, &Pedido::Encerrar), None).expect("enviar Encerrar");
    assert!(filho.wait().expect("esperar").success());
}

const PDF_JS: &[u8] = b"%PDF-1.4\n\
1 0 obj<</Type/Catalog/Pages 2 0 R/OpenAction<</S/JavaScript/JS(app.alert\\(1\\))>>>>endobj\n\
2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n\
3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]>>endobj\n\
trailer<</Root 1 0 R/Size 4>>\n%%EOF\n";

fn abrir_documento(pdf: &[u8], nome: &str) -> (Resposta, std::process::Child) {
    let (gui, render) = par().expect("socketpair");
    let mut cmd = Command::new(BIN);
    cmd.arg("--socket")
        .arg("3")
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    // SAFETY: pre_exec após fork; dup2 é async-signal-safe.
    unsafe {
        cmd.pre_exec(move || {
            if libc::dup2(render.as_raw_fd(), 3) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let filho = cmd.spawn().expect("iniciar cps-render");
    drop(cmd);

    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    std::fs::create_dir_all(&dir).expect("target/tmp");
    let caminho = dir.join(nome);
    std::fs::write(&caminho, pdf).expect("gravar PDF");
    let arquivo = std::fs::File::open(&caminho).expect("abrir PDF");
    // SAFETY: descritor nosso.
    let fd = unsafe { OwnedFd::from_raw_fd(arquivo.into_raw_fd()) };
    enviar(
        &gui,
        &quadro(1, &Pedido::Abrir { senha: None }),
        Some(fd.as_fd()),
    )
    .expect("enviar Abrir");
    let (resposta, _) = ler_resposta(&gui, 1);
    std::mem::forget(gui);
    (resposta, filho)
}

#[test]
fn detecta_javascript_no_documento() {
    let (resposta, mut filho) = abrir_documento(PDF_JS, "com-js.pdf");
    assert_eq!(
        resposta,
        Resposta::Aberto {
            paginas: 1,
            javascript: true,
            anexos: 0,
            midia: false
        },
        "o renderizador precisa sinalizar JavaScript ao abrir"
    );
    let _ = filho.kill();
    let _ = filho.wait();
}

const PDF_ANEXO: &[u8] = b"%PDF-1.4\n\
1 0 obj<</Type/Catalog/Pages 2 0 R/Names<</EmbeddedFiles<</Names[(nota.txt) 4 0 R]>>>>>>endobj\n\
2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n\
3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]>>endobj\n\
4 0 obj<</Type/Filespec/F(nota.txt)/UF(nota.txt)/EF<</F 5 0 R>>>>endobj\n\
5 0 obj<</Type/EmbeddedFile/Length 3>>stream\n\
abc\n\
endstream\n\
endobj\n\
trailer<</Root 1 0 R/Size 6>>\n%%EOF\n";

#[test]
fn detecta_anexos_no_documento() {
    let (resposta, mut filho) = abrir_documento(PDF_ANEXO, "com-anexo.pdf");
    let Resposta::Aberto {
        anexos, javascript, ..
    } = resposta
    else {
        panic!("esperava Aberto, veio {resposta:?}");
    };
    assert!(anexos >= 1, "anexo embutido não detectado");
    assert!(!javascript);
    let _ = filho.kill();
    let _ = filho.wait();
}

const PDF_TEXTO: &[u8] = b"%PDF-1.4\n\
1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n\
2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n\
3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 100]/Resources<</Font<</F1 4 0 R>>>>/Contents 5 0 R>>endobj\n\
4 0 obj<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>endobj\n\
5 0 obj<</Length 52>>stream\n\
BT /F1 14 Tf 20 70 Td (Ola CountPDFSimple Seguro) Tj ET\n\
endstream\n\
endobj\n\
trailer<</Root 1 0 R/Size 6>>\n%%EOF\n";

#[test]
fn busca_e_seleciona_texto_por_memfd_selado() {
    let (gui, render) = par().expect("socketpair");
    let mut cmd = Command::new(BIN);
    cmd.arg("--socket")
        .arg("3")
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    // SAFETY: pre_exec após fork; dup2 é async-signal-safe.
    unsafe {
        cmd.pre_exec(move || {
            if libc::dup2(render.as_raw_fd(), 3) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut filho = cmd.spawn().expect("iniciar cps-render");
    drop(cmd);

    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    std::fs::create_dir_all(&dir).expect("target/tmp");
    let caminho = dir.join("com-texto.pdf");
    std::fs::write(&caminho, PDF_TEXTO).expect("gravar PDF");
    let arquivo = std::fs::File::open(&caminho).expect("abrir PDF");
    // SAFETY: descritor nosso.
    let fd = unsafe { OwnedFd::from_raw_fd(arquivo.into_raw_fd()) };
    enviar(
        &gui,
        &quadro(1, &Pedido::Abrir { senha: None }),
        Some(fd.as_fd()),
    )
    .expect("enviar Abrir");
    let _ = ler_resposta(&gui, 1);

    enviar(
        &gui,
        &quadro(
            2,
            &Pedido::Buscar {
                pagina: 0,
                termo: "CountPDFSimple".into(),
            },
        ),
        None,
    )
    .expect("enviar Buscar");
    let (resposta, anexo) = ler_resposta(&gui, 2);
    assert!(anexo.is_none());
    let Resposta::Achados {
        pagina,
        total,
        retangulos,
    } = resposta
    else {
        panic!("esperava Achados, veio {resposta:?}");
    };
    assert_eq!(pagina, 0);
    assert_eq!(total, 1);
    assert_eq!(retangulos.len(), 1);
    let r = retangulos[0];

    // Usa o retângulo encontrado pela busca para extrair o texto selecionado via memfd.
    enviar(
        &gui,
        &quadro(
            3,
            &Pedido::SelecionarTexto {
                pagina: 0,
                x1_pt: r.x1,
                y1_pt: r.y1,
                x2_pt: r.x2,
                y2_pt: r.y2,
            },
        ),
        None,
    )
    .expect("enviar SelecionarTexto");
    let (resposta, anexo) = ler_resposta(&gui, 3);
    let Resposta::TextoSelecionado { pagina, tamanho } = resposta else {
        panic!("esperava TextoSelecionado, veio {resposta:?}");
    };
    assert_eq!(pagina, 0);
    assert!(tamanho > 0, "texto selecionado não deveria vir vazio");
    let texto_fd = anexo.expect("TextoSelecionado com tamanho > 0 deve trazer memfd");
    assert!(selos_esperados(texto_fd.as_raw_fd(), SELOS_BITMAP).expect("selos"));
    let mem = transporte::Memfd::de_fd(texto_fd, tamanho as usize);
    let mapa = mem.mapear_para_leitura().expect("mapear texto");
    let texto = std::str::from_utf8(mapa.as_slice()).expect("UTF-8 válido");
    assert!(
        texto.contains("CountPDFSimple"),
        "texto extraído inesperado: {texto:?} (retângulo {r:?})"
    );

    enviar(&gui, &quadro(4, &Pedido::Encerrar), None).expect("enviar Encerrar");
    assert!(filho.wait().expect("esperar").success());
}

// ------------------------------------------------------------------ documentos com senha

/// PDFs gerados com qpdf (via pikepdf) em `tests/dados/`. A página diz "Segredo".
fn dado(nome: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/dados")
        .join(nome)
}

/// Um renderizador para vários `Abrir`: depois de um erro o laço continua, e cada pedido leva
/// um descritor novo do mesmo arquivo.
struct Sessao {
    gui: OwnedFd,
    filho: std::process::Child,
    id: u32,
}

impl Sessao {
    fn nova() -> Sessao {
        let (gui, render) = par().expect("socketpair");
        let mut cmd = Command::new(BIN);
        cmd.arg("--socket")
            .arg("3")
            .stdin(Stdio::null())
            .stdout(Stdio::null());
        // SAFETY: pre_exec após fork; dup2 é async-signal-safe.
        unsafe {
            cmd.pre_exec(move || {
                if libc::dup2(render.as_raw_fd(), 3) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let filho = cmd.spawn().expect("iniciar cps-render");
        Sessao { gui, filho, id: 0 }
    }

    fn abrir(&mut self, nome: &str, senha: Option<&str>) -> Resposta {
        self.id += 1;
        let arquivo = std::fs::File::open(dado(nome)).expect("abrir PDF de teste");
        let pedido = Pedido::Abrir {
            senha: senha.map(|s| protocolo::Senha::nova(s.into())),
        };
        enviar(&self.gui, &quadro(self.id, &pedido), Some(arquivo.as_fd())).expect("enviar");
        ler_resposta(&self.gui, self.id).0
    }

    fn encerrar(mut self) {
        self.id += 1;
        enviar(&self.gui, &quadro(self.id, &Pedido::Encerrar), None).expect("Encerrar");
        assert!(self.filho.wait().expect("esperar").success());
    }
}

const PEDE_SENHA: Resposta = Resposta::Erro {
    codigo: protocolo::ERRO_SENHA,
};

fn abriu(r: &Resposta) -> bool {
    matches!(r, Resposta::Aberto { paginas: 1, .. })
}

#[test]
fn documento_com_senha_pede_senha_e_abre_com_a_certa() {
    for (nome, certa) in [
        ("senha-aes256.pdf", "señha-çÃo 9"),
        ("senha-aes128.pdf", "abc123"),
        ("senha-rc4.pdf", "abc123"),
    ] {
        let mut s = Sessao::nova();
        assert_eq!(s.abrir(nome, None), PEDE_SENHA, "{nome}: sem senha");
        assert_eq!(s.abrir(nome, Some("")), PEDE_SENHA, "{nome}: vazia");
        assert_eq!(s.abrir(nome, Some("errada")), PEDE_SENHA, "{nome}: errada");
        // A senha com NUL não chega ao poppler (seria cortada nele): é recusada antes.
        let com_nul = format!("{certa}\0x");
        assert_eq!(s.abrir(nome, Some(&com_nul)), PEDE_SENHA, "{nome}: com NUL");
        let r = s.abrir(nome, Some(certa));
        assert!(abriu(&r), "{nome}: senha certa deu {r:?}");
        s.encerrar();
    }
}

#[test]
fn documento_com_senha_abre_e_desenha_a_pagina() {
    let mut s = Sessao::nova();
    assert!(abriu(&s.abrir("senha-aes256.pdf", Some("señha-çÃo 9"))));
    s.id += 1;
    enviar(
        &s.gui,
        &quadro(
            s.id,
            &Pedido::Renderizar {
                pagina: 0,
                escala: 1.0,
            },
        ),
        None,
    )
    .expect("enviar Renderizar");
    let (resposta, anexo) = ler_resposta(&s.gui, s.id);
    assert!(
        matches!(
            resposta,
            Resposta::Pagina {
                largura: 200,
                altura: 100,
                ..
            }
        ),
        "{resposta:?}"
    );
    assert!(anexo.is_some(), "o bitmap vem num memfd");
    s.encerrar();
}

#[test]
fn senha_so_de_dono_abre_sem_pedir_nada() {
    // Só restrições (copiar, imprimir): abre sem senha, como em qualquer leitor.
    let mut s = Sessao::nova();
    assert!(abriu(&s.abrir("dono-aes256.pdf", None)));
    s.encerrar();
}

#[test]
fn senha_latin1_digitada_em_utf8_abre() {
    // Em PDFs antigos (até AES-128) a senha é Latin-1; quem digita "ção" manda UTF-8. O
    // poppler tenta a conversão; o leitor só precisa entregar o texto como foi digitado.
    let mut s = Sessao::nova();
    let r = s.abrir("senha-latin1-aes128.pdf", Some("ção"));
    assert!(abriu(&r), "{r:?}");
    s.encerrar();
}

/// O poppler em uso é 26.05 ou mais novo: senha que o `g_convert` não converte para Latin-1
/// derrubaria o renderizador, então ele a recusa com `ERRO_SENHA_NAO_SUPORTADA`.
fn poppler_novo() -> bool {
    // SAFETY: string estática do poppler, terminada em NUL.
    let v = unsafe { std::ffi::CStr::from_ptr(poppler::ffi::poppler_get_version()) };
    let v = v.to_string_lossy();
    let mut p = v.split('.').map(|x| x.parse::<u32>().unwrap_or(0));
    (p.next().unwrap_or(0), p.next().unwrap_or(0)) >= (26, 5)
}

const NAO_SUPORTADA: Resposta = Resposta::Erro {
    codigo: protocolo::ERRO_SENHA_NAO_SUPORTADA,
};

#[test]
fn senha_fora_do_latin1_abre_ou_e_recusada_sem_derrubar() {
    // AES-256 aceita qualquer Unicode. Até o poppler 26.04 ela abre (a segunda tentativa vai em
    // UTF-8); a partir do 26.05 o renderizador recusa antes de chamar o poppler, com código 8.
    let mut s = Sessao::nova();
    let r = s.abrir("senha-unicode-aes256.pdf", Some("日本語-пароль"));
    if poppler_novo() {
        assert_eq!(r, NAO_SUPORTADA);
    } else {
        assert!(abriu(&r), "{r:?}");
    }
    let r = s.abrir("senha-aes128.pdf", Some("日本"));
    assert_eq!(
        r,
        if poppler_novo() {
            NAO_SUPORTADA
        } else {
            PEDE_SENHA
        }
    );
    // Latin-1 errada com acento: só "senha incorreta", nunca queda.
    let r = s.abrir("senha-aes128.pdf", Some("çã"));
    assert_eq!(r, PEDE_SENHA);
    s.encerrar();
}
