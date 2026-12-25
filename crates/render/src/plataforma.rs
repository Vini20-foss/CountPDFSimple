//! O que muda entre sistemas no modo protocolo do renderizador: como o canal chega, como os
//! buffers de resposta são feitos e entregues, e como o PDF é aberto. O laço de pedidos em
//! `servidor.rs` é o mesmo nos dois.

#[cfg(target_os = "linux")]
pub use linux::*;
#[cfg(windows)]
pub use windows::*;

/// Teto do arquivo examinado pelo detector (o mesmo limite de documento da GUI).
const MAX_ARQUIVO: u64 = 512 * 1024 * 1024;

/// A senha do documento num buffer C nosso (terminado em NUL), zerado ao sair de escopo.
///
/// O caminho do poppler-rs (`Option<&str>` → `CString` temporária) deixaria uma cópia solta no
/// heap; aqui a única cópia fora do poppler é esta, e ela some logo depois da abertura.
/// `Err` quando a senha tem NUL: não há como entregá-la ao poppler e ela não pode estar certa.
fn senha_em_c(
    senha: Option<&protocolo::Senha>,
) -> Result<Option<zeroize::Zeroizing<Vec<u8>>>, glib::Error> {
    let Some(senha) = senha else {
        return Ok(None);
    };
    if senha.como_str().as_bytes().contains(&0) {
        return Err(glib::Error::new(
            poppler::Error::Encrypted,
            "senha inválida",
        ));
    }
    let mut c = zeroize::Zeroizing::new(Vec::with_capacity(senha.len() + 1));
    c.extend_from_slice(senha.como_str().as_bytes());
    c.push(0);
    Ok(Some(c))
}

/// Abre um documento **com senha** a partir dos bytes já lidos, pelo único caminho do
/// poppler-glib que repete a tentativa de senha com segurança.
///
/// O poppler-glib tenta a senha duas vezes: convertida para Latin-1 (`g_convert`) e, se falhar,
/// como veio (UTF-8). Na segunda tentativa, `new_from_fd` reaproveita um fluxo cujo arquivo já foi
/// fechado (24.02 e 26.12) e `new_from_bytes` derreferencia um ponteiro nulo (24.02): uma senha
/// errada derrubaria o renderizador ou viraria "documento danificado". `new_from_stream` com um
/// `GMemoryInputStream` copia o fluxo com a própria referência e funciona nas duas versões.
///
/// Antes de chamar o poppler, [`conversao_segura`] garante que o `g_convert` dele não vai
/// devolver nulo, o que a partir do 26.05 derruba o processo.
fn abrir_com_senha(
    bytes: Vec<u8>,
    senha: &protocolo::Senha,
) -> Result<poppler::Document, glib::Error> {
    let c = senha_em_c(Some(senha))?;
    #[cfg(windows)]
    preparar_conversao();
    if !conversao_segura(senha.como_str()) {
        return Err(glib::Error::new(
            glib::ConvertError::IllegalSequence,
            "senha fora do Latin-1 com este poppler",
        ));
    }
    let dados = glib::Bytes::from_owned(bytes);
    // Cada bloco que o poppler libera daqui em diante é zerado na hora.
    let zerando = crate::liberacao::Zerando::novo();
    let doc = tentar_senha(&dados, ponteiro(&c));
    drop(c);
    limpar_pilha();
    // A troca do `free` não pegou: limpa depois, no que der.
    if zerando.is_none() {
        limpar_heap_livre(senha.len());
    }
    doc
}

/// Pilha abaixo de quem chama que [`limpar_pilha`] sobrescreve. A derivação da chave do AES-256
/// no poppler (`revision6Hash`) usa dois buffers de 15 KiB; o resto é folga para a profundidade.
const PILHA_LIMPA: usize = 256 * 1024;

/// Sobrescreve a pilha que o poppler acabou de usar.
///
/// O poppler devolve sem zerar os buffers locais em que copiou a senha (só o `revision6Hash`
/// deixa dezenas de cópias). Depois que ele retorna, essa memória é pilha livre do nosso processo:
/// um quadro grande no mesmo lugar a cobre com zeros, sem precisar alterar o poppler.
#[inline(never)]
fn limpar_pilha() {
    let mut quadro = [std::mem::MaybeUninit::<u64>::uninit(); PILHA_LIMPA / 8];
    for v in &mut quadro {
        // SAFETY: referência válida e alinhada; escrita volátil, que o compilador não elimina.
        unsafe { std::ptr::write_volatile(v.as_mut_ptr(), 0) };
    }
    std::hint::black_box(&quadro);
}

/// Reocupa com zeros os blocos pequenos que o poppler liberou: o plano B de `liberacao`.
///
/// Senha com mais de 15 bytes não cabe dentro do `std::string` e vai para o heap; o poppler libera
/// essas cópias sem zerar. Mexer num bloco livre corromperia o heap: em vez disso, pede blocos
/// zerados de todos os tamanhos que uma cópia pode ter, em quantidade para esgotar os livres, e
/// devolve tudo. É o melhor esforço possível de fora do alocador, não uma garantia.
#[allow(clippy::slow_vector_initialization)] // a escrita explícita é o objetivo (ver abaixo)
fn limpar_heap_livre(tamanho_senha: usize) {
    /// Total por tamanho. O poppler usa muitos blocos pequenos (nomes, dicionários), e o alocador
    /// do Windows escolhe um livre ao acaso: com 16 KiB por tamanho ainda sobravam cópias.
    const POR_TAMANHO: usize = 512 * 1024;
    // Uma cópia ocupa do tamanho da senha até o dobro (crescimento do `std::string`); 160 cobre o
    // objeto `GooString` e o buffer de 72 bytes + identificador do arquivo do `makeFileKey2`.
    let maior = (2 * tamanho_senha + 64).max(160);
    let mut blocos = Vec::new();
    for tamanho in (16..=maior).step_by(16) {
        for _ in 0..POR_TAMANHO / tamanho {
            // Escrita explícita: `vec![0; n]` pede memória já zerada, e aqui o bloco é reusado.
            let mut b: Vec<u8> = Vec::with_capacity(tamanho);
            b.resize(tamanho, 0);
            blocos.push(std::hint::black_box(b));
        }
    }
}

/// Se entregar `senha` ao poppler-glib é seguro.
///
/// Ele converte a senha com `g_convert(…, "ISO-8859-1", "UTF-8")` e monta uma string C++ com o
/// resultado. Até o 26.04, resultado nulo (conversão impossível) virava senha vazia e a segunda
/// tentativa, em UTF-8, seguia normalmente; do 26.05 em diante é `std::string` de ponteiro nulo:
/// exceção C++ atravessando a FFI e o renderizador abortado. A conversão só falha se a senha tiver
/// caractere acima de U+00FF ou se o conversor não estiver disponível (ver [`preparar_conversao`]);
/// as duas coisas são conferidas aqui, sem copiar a senha.
fn conversao_segura(senha: &str) -> bool {
    if poppler_tolera_conversao_nula() {
        return true;
    }
    senha.chars().all(|ch| u32::from(ch) <= 0xFF) && conversor_latin1_funciona()
}

/// O conversor UTF-8 → ISO-8859-1 da GLib responde, testado com um texto fixo (nunca a senha).
fn conversor_latin1_funciona() -> bool {
    matches!(
        glib::convert("ç".as_bytes(), "ISO-8859-1", "UTF-8"),
        Ok((latin1, _)) if latin1.as_ref() == [0xE7]
    )
}

/// Versão do poppler em execução anterior à 26.05 (ver [`conversao_segura`]).
fn poppler_tolera_conversao_nula() -> bool {
    // SAFETY: devolve uma string estática do poppler, terminada em NUL.
    let versao = unsafe { std::ffi::CStr::from_ptr(poppler::ffi::poppler_get_version()) };
    versao_anterior_a_26_05(&versao.to_string_lossy())
}

fn versao_anterior_a_26_05(versao: &str) -> bool {
    let mut partes = versao.split('.').map(|p| p.parse::<u32>().ok());
    match (partes.next().flatten(), partes.next().flatten()) {
        (Some(maior), Some(menor)) => (maior, menor) < (26, 5),
        // Formato desconhecido: assume o comportamento novo, que é o que exige cuidado.
        _ => false,
    }
}

/// Deixa o conversor Latin-1 pronto antes do confinamento e diz se ele funciona.
///
/// Linux: a glibc lê a tabela de conversores (`gconv-modules.cache`) na primeira conversão e a
/// mantém na memória; depois do Landlock esses arquivos não são mais legíveis. Uma conversão
/// feita antes de confinar resolve sem abrir exceção no confinamento.
///
/// Windows: a GLib usa o `win_iconv`, que consulta `IsValidCodePage(28591)`; dentro do
/// AppContainer LPAC essa consulta falha (o registro não é legível, erro 1009), mas `GetCPInfo`
/// carrega a tabela NLS e a consulta seguinte passa a valer. O renderizador já nasce confinado,
/// então isto roda antes de cada abertura com senha.
pub fn preparar_conversao() -> bool {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCPInfo(codepage: u32, lpcpinfo: *mut std::ffi::c_void) -> i32;
        }
        const ISO_8859_1: u32 = 28591;
        // CPINFO: MaxCharSize (u32), DefaultChar[2], LeadByte[12] = 18 bytes; 5 u32 cobrem.
        let mut info = [0u32; 5];
        // SAFETY: `info` tem 20 bytes, mais que os 18 do CPINFO.
        unsafe { GetCPInfo(ISO_8859_1, info.as_mut_ptr().cast()) };
    }
    conversor_latin1_funciona()
}

#[cfg(test)]
mod testes_senha {
    use super::*;

    /// Os mesmos casos de `tests/protocolo.rs`, mas dentro deste processo e sem confinar: é por aqui
    /// que o ASan e o Valgrind veem a abertura com senha (os limites de memória do confinamento não
    /// deixam nenhum dos dois rodar).
    #[cfg(target_os = "linux")]
    #[test]
    fn abre_com_senha_neste_processo() {
        #[cfg(not(cps_asan))]
        let _vez = crate::liberacao::REVEZAMENTO
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let pasta = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/dados");
        for (nome, senha, abre) in [
            ("senha-aes256.pdf", "señha-çÃo 9", true),
            ("senha-aes128.pdf", "dono-forte", true),
            ("senha-rc4.pdf", "abc123", true),
            ("senha-latin1-aes128.pdf", "ção", true),
            (
                "senha-aes256.pdf",
                "errada-e-longa-para-ir-ao-heap-0987654321",
                false,
            ),
            ("senha-rc4.pdf", "", false),
        ] {
            let arquivo = std::fs::File::open(pasta.join(nome)).expect("PDF de teste");
            let senha = protocolo::Senha::nova(senha.to_owned());
            let (doc, _) = super::linux::abrir(arquivo.into(), Some(&senha));
            assert_eq!(doc.is_ok(), abre, "{nome}");
            if let Ok(doc) = doc {
                assert_eq!(doc.n_pages(), 1, "{nome}");
            }
        }
    }

    #[test]
    fn versoes_do_poppler() {
        assert!(versao_anterior_a_26_05("24.02.0"));
        assert!(versao_anterior_a_26_05("26.04.0"));
        assert!(!versao_anterior_a_26_05("26.05.0"));
        assert!(!versao_anterior_a_26_05("26.11.0"));
        assert!(!versao_anterior_a_26_05("27.01.0"));
        assert!(!versao_anterior_a_26_05("lixo"));
        assert!(!versao_anterior_a_26_05(""));
    }
}

/// Uma tentativa por `new_from_stream`, com um fluxo novo sobre os mesmos bytes.
fn tentar_senha(
    dados: &glib::Bytes,
    senha: *const std::ffi::c_char,
) -> Result<poppler::Document, glib::Error> {
    use gio::prelude::*;
    use glib::translate::{ToGlibPtr, from_glib_full};

    let fluxo = gio::MemoryInputStream::from_bytes(dados);
    let fluxo: &gio::InputStream = fluxo.upcast_ref();
    let mut erro = std::ptr::null_mut();
    // SAFETY: `fluxo` é um GInputStream válido (o poppler guarda a própria referência); `senha`
    // é uma string C válida que vive além desta chamada; sem cancelamento; `erro` começa nulo.
    unsafe {
        let ret = poppler::ffi::poppler_document_new_from_stream(
            fluxo.to_glib_none().0,
            dados.len() as i64,
            senha,
            std::ptr::null_mut(),
            &mut erro,
        );
        if erro.is_null() {
            Ok(from_glib_full(ret))
        } else {
            Err(from_glib_full(erro))
        }
    }
}

/// Ponteiro para o poppler: nulo sem senha.
fn ponteiro(senha: &Option<zeroize::Zeroizing<Vec<u8>>>) -> *const std::ffi::c_char {
    senha
        .as_ref()
        .map_or(std::ptr::null(), |c| c.as_ptr().cast())
}

#[cfg(target_os = "linux")]
mod linux {
    use std::ffi::CStr;
    use std::io;
    use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, IntoRawFd, OwnedFd};

    use transporte::{Mapeamento, Memfd};

    use render::javascript::Conteudo;

    use super::MAX_ARQUIVO;

    pub type Canal = OwnedFd;
    pub type Buffer = Memfd;
    pub type Recebido = OwnedFd;

    /// Confinamento **antes** de qualquer byte do PDF ser interpretado; o socket chega como
    /// fd por contrato (posição 3). Falha no confinamento encerra: o modo protocolo nunca roda
    /// sem Landlock/seccomp.
    pub fn iniciar(fd: i32) -> io::Result<Canal> {
        // Antes de confinar: depois, a tabela de conversores não é mais legível. Se falhar, as
        // senhas que dependem da conversão são recusadas com código próprio, sem derrubar nada.
        super::preparar_conversao();
        if let Err(e) = confinamento::aplicar() {
            return Err(io::Error::other(format!("confinamento: {e}")));
        }
        // SAFETY: o fd chegou do processo pai por contrato e passa a ser nosso; o pai não o
        // usa mais depois do exec.
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }

    pub fn criar_buffer(nome: &CStr, bytes: usize) -> io::Result<Buffer> {
        Memfd::criar(nome, bytes)
    }

    pub fn mapear_escrita(buffer: &Buffer) -> io::Result<Mapeamento> {
        buffer.mapear_para_escrita()
    }

    /// Sela o memfd (só depois de todo mapeamento de escrita morrer).
    pub fn finalizar(buffer: &Buffer) -> io::Result<()> {
        buffer.selar()
    }

    pub fn enviar(canal: &Canal, quadro: &[u8], anexo: Option<&Buffer>) -> io::Result<()> {
        transporte::enviar(canal, quadro, anexo.map(Memfd::fd))
    }

    /// `(0, _)` = a GUI fechou a ponta dela.
    pub fn receber(canal: &Canal, buf: &mut [u8]) -> io::Result<(usize, Option<Recebido>)> {
        transporte::receber(canal, buf)
    }

    /// Detector próprio de conteúdo ativo (EP-CPS-24, R-36) e depois o poppler, que assume o fd.
    pub fn abrir(
        pdf: Recebido,
        senha: Option<&protocolo::Senha>,
    ) -> (Result<poppler::Document, glib::Error>, Conteudo) {
        use glib::translate::from_glib_full;

        if senha.is_some() {
            return abrir_da_memoria(pdf, senha);
        }
        let achado = conteudo_no_arquivo(pdf.as_fd());
        let c = match super::senha_em_c(senha) {
            Ok(c) => c,
            Err(e) => return (Err(e), achado),
        };
        let raw = pdf.into_raw_fd();
        let mut erro = std::ptr::null_mut();
        // SAFETY: `raw` passa a ser do poppler (ele o fecha); a senha é uma string C válida
        // (ou nula) que vive até o fim desta chamada; `erro` começa nulo, como o GLib exige.
        let doc = unsafe {
            let ret =
                poppler::ffi::poppler_document_new_from_fd(raw, super::ponteiro(&c), &mut erro);
            if erro.is_null() {
                Ok(from_glib_full(ret))
            } else {
                Err(from_glib_full(erro))
            }
        };
        drop(c);
        (doc, achado)
    }

    /// Com senha, o documento é lido para a memória e aberto de lá (ver `abrir_com_senha`).
    fn abrir_da_memoria(
        pdf: Recebido,
        senha: Option<&protocolo::Senha>,
    ) -> (Result<poppler::Document, glib::Error>, Conteudo) {
        use std::io::Read;

        // Só `read(2)`: `read_to_end` do std pediria `statx`/`lseek`, fora da allowlist do
        // seccomp, e o renderizador morreria.
        let mut arquivo = std::fs::File::from(pdf);
        let mut bytes = Vec::new();
        let mut pedaco = vec![0u8; 64 * 1024];
        let lido = loop {
            match arquivo.read(&mut pedaco) {
                Ok(0) => break Ok(()),
                Ok(n) if (bytes.len() + n) as u64 > MAX_ARQUIVO => break Err(()),
                Ok(n) => bytes.extend_from_slice(&pedaco[..n]),
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => break Err(()),
            }
        };
        if lido.is_err() || bytes.is_empty() {
            let erro = glib::Error::new(glib::FileError::Failed, "PDF ilegível ou grande demais");
            return (Err(erro), Conteudo::default());
        }
        let achado = render::javascript::examinar(&bytes);
        let Some(senha) = senha else {
            unreachable!("só chamado com senha");
        };
        (super::abrir_com_senha(bytes, senha), achado)
    }

    /// Mapeia o documento somente leitura e procura conteúdo ativo. Roda já confinado; usa só
    /// `fstat`, `mmap` e `munmap`, que estão na allowlist do seccomp. Qualquer falha devolve
    /// nada achado e o resultado do poppler continua valendo.
    fn conteudo_no_arquivo(fd: BorrowedFd<'_>) -> Conteudo {
        let mut st = std::mem::MaybeUninit::<libc::stat>::uninit();
        // SAFETY: fd válido emprestado; `st` é um buffer do tamanho de `stat`.
        if unsafe { libc::fstat(fd.as_raw_fd(), st.as_mut_ptr()) } != 0 {
            return Conteudo::default();
        }
        // SAFETY: fstat retornou 0, então preencheu `st`.
        let tamanho = unsafe { st.assume_init() }.st_size;
        let Ok(tamanho) = u64::try_from(tamanho) else {
            return Conteudo::default();
        };
        if tamanho == 0 || tamanho > MAX_ARQUIVO {
            return Conteudo::default();
        }
        let tamanho = tamanho as usize;
        // SAFETY: mapeamento novo, privado e só de leitura; o endereço é escolhido pelo kernel.
        let base = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                tamanho,
                libc::PROT_READ,
                libc::MAP_PRIVATE,
                fd.as_raw_fd(),
                0,
            )
        };
        if base == libc::MAP_FAILED {
            return Conteudo::default();
        }
        // SAFETY: `base` aponta para `tamanho` bytes legíveis até o munmap abaixo, e nada mais
        // escreve no mapeamento privado. (Se outro processo truncar o arquivo durante a
        // leitura, o acesso gera SIGBUS e o renderizador morre: falha fechada, a GUI mostra
        // erro.)
        let bytes = unsafe { std::slice::from_raw_parts(base.cast::<u8>(), tamanho) };
        let achou = render::javascript::examinar(bytes);
        // SAFETY: desfaz exatamente o mapeamento criado acima; `bytes` não é usado depois.
        unsafe { libc::munmap(base, tamanho) };
        achou
    }
}

#[cfg(windows)]
mod windows {
    use std::ffi::CStr;
    use std::io::{self, Read};
    use std::os::windows::io::{AsHandle, FromRawHandle, RawHandle};

    use transporte::{ACESSO_LEITURA_SECAO, MapeamentoSecao, Secao};

    use render::javascript::Conteudo;

    use super::MAX_ARQUIVO;

    pub type Canal = transporte::Canal;
    pub type Buffer = Secao;
    /// Número de um handle **deste** processo, posto aqui pela GUI.
    pub type Recebido = u64;

    /// O canal chega por stdin/stdout. O confinamento (AppContainer, job object, mitigações,
    /// sem processos filhos) foi aplicado por quem criou o processo; aqui só se confere, e sem
    /// ele o renderizador recusa servir (falha fechada).
    pub fn iniciar() -> io::Result<Canal> {
        confinamento::windows::verificar()
            .map_err(|e| io::Error::other(format!("renderizador sem sandbox: {e}")))?;
        // O processo e a thread principal já nasceram fechados aos outros programas da conta; aqui
        // ficam as threads que o carregador abriu e as que o poppler e a GLib vierem a criar. Uma
        // thread que termina no meio da lista pode atrapalhar a primeira volta: tenta de novo.
        if !confinamento::blindagem::fechar_threads() && !confinamento::blindagem::fechar_threads()
        {
            return Err(io::Error::other("threads do renderizador sem proteção"));
        }
        transporte::Canal::de_stdio()
    }

    pub fn criar_buffer(_nome: &CStr, bytes: usize) -> io::Result<Buffer> {
        Secao::criar(bytes)
    }

    pub fn mapear_escrita(buffer: &Buffer) -> io::Result<MapeamentoSecao> {
        buffer.mapear_para_escrita()
    }

    /// Não há selos no Windows: a GUI copia a seção antes de validar e usar.
    pub fn finalizar(_buffer: &Buffer) -> io::Result<()> {
        Ok(())
    }

    /// O anexo vai como um handle **novo**, só de leitura, deste processo; a GUI o puxa com
    /// `DUPLICATE_CLOSE_SOURCE`. O `Buffer` original continua nosso e fecha no `Drop`.
    pub fn enviar(canal: &Canal, quadro: &[u8], anexo: Option<&Buffer>) -> io::Result<()> {
        let numero = match anexo {
            Some(b) => Some(transporte::duplicar_para(
                transporte::processo_atual(),
                b.handle().as_handle(),
                ACESSO_LEITURA_SECAO,
            )?),
            None => None,
        };
        canal.enviar(quadro, numero)
    }

    /// `(0, _)` = a GUI fechou a ponta dela.
    pub fn receber(canal: &Canal, buf: &mut [u8]) -> io::Result<(usize, Option<Recebido>)> {
        match canal.receber(buf) {
            Err(e)
                if e.kind() == io::ErrorKind::UnexpectedEof
                    || e.kind() == io::ErrorKind::BrokenPipe =>
            {
                Ok((0, None))
            }
            outro => outro,
        }
    }

    /// Lê o PDF inteiro do handle (a GUI o duplicou só com leitura), roda o detector próprio e
    /// abre no poppler a partir da memória.
    pub fn abrir(
        pdf: Recebido,
        senha: Option<&protocolo::Senha>,
    ) -> (Result<poppler::Document, glib::Error>, Conteudo) {
        use glib::translate::{ToGlibPtr, from_glib_full};

        // SAFETY: a GUI pôs este número aqui por contrato, para este pedido; passa a ser nosso.
        let arquivo = unsafe { std::fs::File::from_raw_handle(pdf as usize as RawHandle) };
        let mut bytes = Vec::new();
        let lido = arquivo.take(MAX_ARQUIVO + 1).read_to_end(&mut bytes);
        if lido.is_err() || bytes.is_empty() || bytes.len() as u64 > MAX_ARQUIVO {
            let erro = glib::Error::new(glib::FileError::Failed, "PDF ilegível ou grande demais");
            return (Err(erro), Conteudo::default());
        }
        let achado = render::javascript::examinar(&bytes);
        if let Some(senha) = senha {
            return (super::abrir_com_senha(bytes, senha), achado);
        }
        let c: Option<zeroize::Zeroizing<Vec<u8>>> = None;
        let dados = glib::Bytes::from_owned(bytes);
        let mut erro = std::ptr::null_mut();
        // SAFETY: `dados` vive até o fim da chamada (o poppler guarda a própria referência); a
        // senha é uma string C válida (ou nula); `erro` começa nulo, como o GLib exige.
        let doc = unsafe {
            let ret = poppler::ffi::poppler_document_new_from_bytes(
                dados.to_glib_none().0,
                super::ponteiro(&c),
                &mut erro,
            );
            if erro.is_null() {
                Ok(from_glib_full(ret))
            } else {
                Err(from_glib_full(erro))
            }
        };
        drop(c);
        (doc, achado)
    }
}
