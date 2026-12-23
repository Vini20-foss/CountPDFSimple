//! Integração do modo protocolo no Windows real: sobe o `cps-render.exe` **confinado**
//! (AppContainer, job object, mitigações), liga os pipes ao stdin/stdout dele, entrega o PDF por
//! handle duplicado só com leitura, renderiza uma página e confere os pixels da seção puxada com
//! `DUPLICATE_CLOSE_SOURCE` e copiada. Fora do confinamento ele tem de recusar servir.

#![cfg(windows)]

use std::ffi::OsString;
use std::os::windows::io::AsHandle;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use confinamento::windows::Processo;

use protocolo::{Pedido, Resposta};

const BIN: &str = env!("CARGO_BIN_EXE_cps-render");

/// Página 200x100 pt com um quadrado preto de 50 pt em (10, 10) a partir do canto inferior.
fn pdf() -> Vec<u8> {
    let conteudo = b"0 0 0 rg 10 10 50 50 re f\n";
    let mut pdf = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n");
    pdf.extend_from_slice(b"1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n");
    pdf.extend_from_slice(b"2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n");
    pdf.extend_from_slice(
        b"3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]/Contents 4 0 R>>endobj\n",
    );
    pdf.extend_from_slice(format!("4 0 obj<</Length {}>>stream\n", conteudo.len()).as_bytes());
    pdf.extend_from_slice(conteudo);
    pdf.extend_from_slice(b"endstream\nendobj\n");
    pdf.extend_from_slice(b"trailer<</Root 1 0 R/Size 5>>\n%%EOF\n");
    pdf
}

/// Como a GUI faz: ambiente mínimo (o `PATH` só porque no CI as DLLs ficam no MSYS2) e pasta
/// própria do AppContainer como `TEMP`.
fn iniciar_confinado() -> (transporte::Canal, Processo) {
    let (gui, render) = transporte::par().expect("pipes");
    let (entrada, saida) = render.em_handles();
    let pasta = confinamento::windows::pasta_do_conteiner().expect("pasta do AppContainer");
    let mut ambiente: Vec<(OsString, OsString)> = ["SystemRoot", "windir", "PATH"]
        .iter()
        .filter_map(|k| std::env::var_os(k).map(|v| (OsString::from(k), v)))
        .collect();
    for k in ["TEMP", "TMP", "LOCALAPPDATA"] {
        ambiente.push((k.into(), pasta.clone().into_os_string()));
    }
    let bin = std::env::var_os("CPS_RENDER_BIN").map_or_else(|| PathBuf::from(BIN), PathBuf::from);
    let bin = bin.as_path();
    let filho = confinamento::windows::iniciar(confinamento::windows::Pedido {
        programa: bin,
        argumentos: &["--stdio"],
        ambiente,
        diretorio: bin.parent().expect("pasta do binário"),
        entrada,
        saida,
        erro: None,
    })
    .expect("iniciar cps-render confinado");
    (gui, filho)
}

/// Código com que o renderizador terminou (ex.: 0xC0000005 = acesso inválido).
fn codigo_de_saida(filho: &Processo) -> u32 {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
    let h = filho.as_handle().as_raw_handle();
    let mut codigo = 0;
    // SAFETY: handle do processo que este teste criou.
    unsafe {
        WaitForSingleObject(h, 5000);
        GetExitCodeProcess(h, &mut codigo);
    }
    codigo
}

fn trocar(
    canal: &transporte::Canal,
    filho: &Processo,
    id: u32,
    pedido: &Pedido,
    anexo: Option<u64>,
) -> (Resposta, Option<std::os::windows::io::OwnedHandle>) {
    let quadro = protocolo::codificar_pedido(id, pedido).expect("codificar");
    canal.enviar(&quadro, anexo).expect("enviar");
    let mut buf = vec![0u8; protocolo::CABECALHO_LEN + protocolo::MAX_MENSAGEM];
    let (n, numero) = canal.receber(&mut buf).unwrap_or_else(|e| {
        panic!(
            "o renderizador morreu ({e}), saída 0x{:08X}",
            codigo_de_saida(filho)
        )
    });
    let secao = numero.map(|v| transporte::puxar_de(filho.as_handle(), v).expect("puxar seção"));
    let (id_resposta, resposta) = protocolo::decodificar_resposta(&buf[..n]).expect("decodificar");
    assert_eq!(id_resposta, id);
    (resposta, secao)
}

fn arquivo_pdf(nome: &str) -> std::fs::File {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    std::fs::create_dir_all(&dir).expect("criar target/tmp");
    let caminho = dir.join(nome);
    std::fs::write(&caminho, pdf()).expect("gravar PDF");
    std::fs::File::open(&caminho).expect("abrir PDF")
}

#[test]
fn serve_documento_confinado_por_pipes_com_handle_e_secao_copiada() {
    let (canal, mut filho) = iniciar_confinado();
    let arquivo = arquivo_pdf("protocolo-windows.pdf");
    let numero = transporte::duplicar_para(
        filho.as_handle(),
        arquivo.as_handle(),
        transporte::ACESSO_LEITURA_ARQUIVO,
    )
    .expect("entregar PDF");
    drop(arquivo);

    let (aberto, _) = trocar(
        &canal,
        &filho,
        1,
        &Pedido::Abrir { senha: None },
        Some(numero),
    );
    assert!(
        matches!(
            aberto,
            Resposta::Aberto {
                paginas: 1,
                javascript: false,
                ..
            }
        ),
        "{aberto:?}"
    );

    let (pagina, secao) = trocar(
        &canal,
        &filho,
        2,
        &Pedido::Renderizar {
            pagina: 0,
            escala: 1.0,
        },
        None,
    );
    let Resposta::Pagina {
        largura,
        altura,
        stride,
        ..
    } = pagina
    else {
        panic!("esperava Pagina, veio {pagina:?}");
    };
    assert_eq!((largura, altura, stride), (200, 100, 800));
    let secao = secao.expect("a página vem com seção anexada");
    let bytes = transporte::copiar_secao(&secao, 80_000, protocolo::MAX_BITMAP_BYTES as usize)
        .expect("copiar seção");
    let pixel = |x: usize, y: usize| &bytes[y * 800 + x * 4..y * 800 + x * 4 + 4];
    // BGRA: dentro do quadrado (y de cima = 100 - 35) preto; fora, branco.
    assert_eq!(pixel(30, 65), [0, 0, 0, 255], "dentro do quadrado");
    assert_eq!(pixel(150, 20), [255, 255, 255, 255], "fora do quadrado");

    let quadro = protocolo::codificar_pedido(3, &Pedido::Encerrar).expect("codificar");
    canal.enviar(&quadro, None).expect("enviar Encerrar");
    assert_eq!(
        filho.wait().expect("esperar"),
        0,
        "o renderizador saiu com erro"
    );
}

#[test]
fn sem_sandbox_o_renderizador_recusa_servir() {
    // Processo comum, como alguém rodando o binário à mão: tem de recusar servir.
    let (canal, render) = transporte::par().expect("pipes");
    let (leitura, escrita) = render.em_handles();
    let filho = Command::new(BIN)
        .arg("--stdio")
        .stdin(Stdio::from(leitura))
        .stdout(Stdio::from(escrita))
        .stderr(Stdio::piped())
        .spawn()
        .expect("iniciar cps-render");
    drop(canal);
    let saida = filho.wait_with_output().expect("esperar");
    assert_eq!(saida.status.code(), Some(1));
    let erro = String::from_utf8_lossy(&saida.stderr);
    assert!(erro.contains("sem sandbox"), "stderr: {erro}");
}

// --- PDFs com senha -----------------------------------------------------------------------------
// Os mesmos arquivos e casos do teste do Linux (`protocolo.rs`). Cada pedido `Abrir` vai a um
// renderizador novo, como a GUI faz depois de uma senha errada.

const PEDE_SENHA: Resposta = Resposta::Erro {
    codigo: protocolo::ERRO_SENHA,
};

fn abrir_dado(nome: &str, senha: Option<&str>) -> Resposta {
    let (canal, mut filho) = iniciar_confinado();
    let caminho = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("dados")
        .join(nome);
    let arquivo = std::fs::File::open(&caminho).expect("abrir PDF de teste");
    let numero = transporte::duplicar_para(
        filho.as_handle(),
        arquivo.as_handle(),
        transporte::ACESSO_LEITURA_ARQUIVO,
    )
    .expect("entregar PDF");
    drop(arquivo);
    let pedido = Pedido::Abrir {
        senha: senha.map(|s| protocolo::Senha::nova(s.to_owned())),
    };
    let (resposta, _) = trocar(&canal, &filho, 1, &pedido, Some(numero));
    if matches!(resposta, Resposta::Aberto { .. }) {
        let (pagina, secao) = trocar(
            &canal,
            &filho,
            2,
            &Pedido::Renderizar {
                pagina: 0,
                escala: 1.0,
            },
            None,
        );
        assert!(
            matches!(
                pagina,
                Resposta::Pagina {
                    largura: 200,
                    altura: 100,
                    ..
                }
            ),
            "{nome}: {pagina:?}"
        );
        assert!(secao.is_some(), "{nome}: página sem seção");
    }
    let quadro = protocolo::codificar_pedido(9, &Pedido::Encerrar).expect("codificar");
    let _ = canal.enviar(&quadro, None);
    let _ = filho.wait();
    resposta
}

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
        for errada in [None, Some(""), Some("errada"), Some("abc\0x")] {
            assert_eq!(
                abrir_dado(nome, errada),
                PEDE_SENHA,
                "{nome} com {errada:?}"
            );
        }
        let r = abrir_dado(nome, Some(certa));
        assert!(abriu(&r), "{nome}: {r:?}");
    }
}

#[test]
fn senha_latin1_digitada_em_utf8_abre() {
    let r = abrir_dado("senha-latin1-aes128.pdf", Some("ção"));
    assert!(abriu(&r), "{r:?}");
}

#[test]
fn senha_so_de_dono_abre_sem_pedir_nada() {
    let r = abrir_dado("dono-aes256.pdf", None);
    assert!(abriu(&r), "{r:?}");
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
    let r = abrir_dado("senha-unicode-aes256.pdf", Some("日本語-пароль"));
    if poppler_novo() {
        assert_eq!(r, NAO_SUPORTADA);
    } else {
        assert!(abriu(&r), "{r:?}");
    }
    let r = abrir_dado("senha-aes128.pdf", Some("日本"));
    assert_eq!(
        r,
        if poppler_novo() {
            NAO_SUPORTADA
        } else {
            PEDE_SENHA
        }
    );
    assert_eq!(abrir_dado("senha-aes128.pdf", Some("çã")), PEDE_SENHA);
}

// --- Restos da senha na memória do renderizador -------------------------------------------------

/// Conta cada agulha na memória do renderizador, como faria outro processo do usuário. Fica de fora
/// só o que nunca pode ter a senha: páginas de DLL e de arquivo mapeado que ninguém escreve.
fn ocorrencias(filho: &Processo, agulhas: &[&[u8]]) -> Vec<usize> {
    use std::io::BufRead;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_PRIVATE, MEMORY_BASIC_INFORMATION, PAGE_GUARD, PAGE_NOACCESS,
        PAGE_READWRITE, VirtualQueryEx,
    };

    let processo = filho.as_handle().as_raw_handle();
    let mut endereco = 0usize;
    let (mut total, mut lidos) = (vec![0; agulhas.len()], 0usize);
    loop {
        // SAFETY: estrutura C só com inteiros e ponteiros; zero é um valor válido.
        let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: consulta sobre um processo que este teste criou; `info` tem o tamanho informado.
        let n = unsafe {
            VirtualQueryEx(
                processo,
                endereco as *const _,
                &mut info,
                size_of::<MEMORY_BASIC_INFORMATION>(),
            )
        };
        if n == 0 {
            break;
        }
        let base = info.BaseAddress as usize;
        if info.State == MEM_COMMIT
            && info.Protect & (PAGE_GUARD | PAGE_NOACCESS) == 0
            && (info.Type == MEM_PRIVATE || info.Protect & PAGE_READWRITE != 0)
        {
            let mut bytes = vec![0u8; info.RegionSize];
            let mut lido = 0usize;
            // SAFETY: `bytes` tem `RegionSize` bytes; a leitura não altera o outro processo.
            let ok = unsafe {
                ReadProcessMemory(
                    processo,
                    info.BaseAddress,
                    bytes.as_mut_ptr().cast(),
                    bytes.len(),
                    &mut lido,
                )
            };
            if ok != 0 {
                lidos += lido;
                for (agulha, n) in agulhas.iter().zip(&mut total) {
                    // `skip_until` usa a busca já otimizada da std; `windows` em debug leva minutos.
                    let mut resto = &bytes[..lido];
                    while !resto.is_empty() {
                        let antes = resto;
                        let pulou = resto.skip_until(agulha[0]).expect("memória");
                        *n += usize::from(antes[pulou - 1..].starts_with(agulha));
                    }
                }
            }
        }
        endereco = base + info.RegionSize;
    }
    assert!(lidos > 1024 * 1024, "varredura leu só {lidos} bytes");
    total
}

/// Depois de responder ao `Abrir`, o renderizador não tem mais a senha em lugar nenhum: nem a que
/// abriu, nem uma errada, nem a de usuário que o poppler recupera a partir da de dono. Vale com o
/// poppler oficial, que não zera os próprios buffers (`plataforma::limpar_pilha`).
#[test]
fn senha_nao_fica_na_memoria_do_renderizador() {
    // Passa dos 15 bytes que cabem dentro do `std::string`, então vai também para o heap. O heap
    // reusa o começo de um bloco liberado: procura-se também um trecho do meio.
    const LONGA: &str = "frase-longa-que-passa-dos-quinze-bytes-0987654321";
    const MEIO: &[u8] = b"passa-dos-quinze-bytes";
    // `abc123` seguida do começo do preenchimento padrão do PDF.
    const RECUPERADA: &[u8] = b"abc123\x28\xbf\x4e\x5e";
    let casos: [(&str, &str, bool, &[&[u8]]); 6] = [
        (
            "senha-aes256.pdf",
            "señha-çÃo 9",
            true,
            &["señha-çÃo 9".as_bytes()],
        ),
        ("senha-aes256.pdf", LONGA, false, &[LONGA.as_bytes(), MEIO]),
        ("senha-aes128.pdf", LONGA, false, &[LONGA.as_bytes(), MEIO]),
        ("senha-rc4.pdf", LONGA, false, &[LONGA.as_bytes(), MEIO]),
        (
            "senha-aes128.pdf",
            "dono-forte",
            true,
            &[b"dono-forte", RECUPERADA],
        ),
        ("senha-rc4.pdf", "abc123", true, &[RECUPERADA]),
    ];
    let restos: Vec<String> = std::thread::scope(|s| {
        let tarefas = casos.map(|(nome, senha, abre, agulhas)| {
            // Fora da thread: criar o perfil do AppContainer várias vezes ao mesmo tempo falha.
            let (canal, mut filho) = iniciar_confinado();
            s.spawn(move || {
                let caminho = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("tests/dados")
                    .join(nome);
                let arquivo = std::fs::File::open(&caminho).expect("abrir PDF de teste");
                let numero = transporte::duplicar_para(
                    filho.as_handle(),
                    arquivo.as_handle(),
                    transporte::ACESSO_LEITURA_ARQUIVO,
                )
                .expect("entregar PDF");
                let pedido = Pedido::Abrir {
                    senha: Some(protocolo::Senha::nova(senha.to_owned())),
                };
                let (r, _) = trocar(&canal, &filho, 1, &pedido, Some(numero));
                assert_eq!(abriu(&r), abre, "{nome}: {r:?}");
                let contagem = ocorrencias(&filho, agulhas);
                let quadro = protocolo::codificar_pedido(9, &Pedido::Encerrar).expect("codificar");
                let _ = canal.enviar(&quadro, None);
                let _ = filho.wait();
                agulhas
                    .iter()
                    .zip(contagem)
                    .filter(|(_, n)| *n > 0)
                    .map(|(a, n)| format!("{nome}: {n} de {}", String::from_utf8_lossy(a)))
                    .collect::<Vec<_>>()
            })
        });
        tarefas
            .into_iter()
            .flat_map(|t| t.join().expect("caso"))
            .collect()
    });
    assert!(restos.is_empty(), "restos da senha: {restos:#?}");
}

/// Nenhuma thread do renderizador em serviço aceita ser desviada por outro programa da conta, seja a
/// principal, as do carregador do Windows ou as que o poppler e a GLib criaram.
#[test]
fn threads_do_renderizador_ficam_fechadas_a_outros() {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
    };
    use windows_sys::Win32::System::Threading::{
        OpenThread, THREAD_SET_CONTEXT, THREAD_SUSPEND_RESUME,
    };
    if confinamento::instalacao::processo_elevado() {
        eprintln!("rodando elevado: administrador abre tudo, teste sem sentido aqui");
        return;
    }
    let (canal, mut filho) = iniciar_confinado();
    let arquivo = arquivo_pdf("threads.pdf");
    let numero = transporte::duplicar_para(
        filho.as_handle(),
        arquivo.as_handle(),
        transporte::ACESSO_LEITURA_ARQUIVO,
    )
    .expect("entregar PDF");
    let (r, _) = trocar(
        &canal,
        &filho,
        1,
        &Pedido::Abrir { senha: None },
        Some(numero),
    );
    assert!(abriu(&r), "{r:?}");
    let (mut vistas, mut abertas) = (0, 0);
    // SAFETY: fotografia das threads do sistema, com o tamanho da estrutura declarado; cada handle
    // aberto é fechado logo.
    unsafe {
        let foto = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        assert_ne!(foto, INVALID_HANDLE_VALUE);
        let mut t: THREADENTRY32 = std::mem::zeroed();
        t.dwSize = size_of::<THREADENTRY32>() as u32;
        let mut ha = Thread32First(foto, &mut t) != 0;
        while ha {
            if t.th32OwnerProcessID == filho.id() {
                vistas += 1;
                for acesso in [THREAD_SET_CONTEXT, THREAD_SUSPEND_RESUME, 0x0004_0000] {
                    let h = OpenThread(acesso, 0, t.th32ThreadID);
                    if !h.is_null() {
                        abertas += 1;
                        CloseHandle(h);
                    }
                }
            }
            ha = Thread32Next(foto, &mut t) != 0;
        }
        CloseHandle(foto);
    }
    let quadro = protocolo::codificar_pedido(9, &Pedido::Encerrar).expect("codificar");
    let _ = canal.enviar(&quadro, None);
    let _ = filho.wait();
    assert!(vistas > 0, "nenhuma thread encontrada");
    assert_eq!(abertas, 0, "acessos abertos em {vistas} threads");
}
