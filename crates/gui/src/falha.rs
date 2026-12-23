//! Falha da interface que não se perde.
//!
//! O `cps.exe` de release é programa de janela: sem console, a mensagem de um pânico some e o
//! usuário só vê o programa fechar (foi assim que um travamento em modo administrador passou sem
//! rastro em 15/12, error_patterns EP-CPS-47). Aqui:
//!
//! - o gancho de pânico grava a mensagem, já higienizada (sem caminho, usuário nem computador),
//!   em `ultima-falha.txt` na pasta de dados do leitor;
//! - uma marca de sessão aberta acusa também falhas fora do Rust (acesso inválido numa biblioteca
//!   em C): se existir ao iniciar, a sessão anterior não terminou normalmente;
//! - no início seguinte o leitor mostra o erro e oferece Relatar problema;
//! - erro fatal do GLib/GTK (que chama `abort` sem passar pelo Rust) e exceção nativa do Windows
//!   (acesso inválido numa DLL) também gravam o arquivo: código da exceção, nome da DLL e
//!   deslocamento, mais os últimos avisos do GTK. Sem isso, uma queda nativa só deixava a marca de
//!   sessão, sem pista nenhuma (EP-CPS-50).
//!
//! Nada sai do computador sozinho, e o arquivo é lido como texto limitado, nunca interpretado.

use std::io::Read;
use std::path::{Path, PathBuf};

const ARQUIVO_FALHA: &str = "ultima-falha.txt";
const ARQUIVO_SESSAO: &str = "sessao-aberta";
const MAX_BYTES: u64 = 4096;
const MAX_CARACTERES: usize = 1500;

fn usuario() -> Option<String> {
    std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .ok()
}

fn computador() -> Option<String> {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
}

/// Texto que vai para o arquivo: local do pânico e mensagem, higienizados e limitados.
pub fn texto_da_falha(onde: Option<String>, mensagem: &str) -> String {
    let bruto = match onde {
        Some(o) => format!("falha interna em {o}: {mensagem}"),
        None => format!("falha interna: {mensagem}"),
    };
    let limpo = crate::relato::higienizar(&bruto, usuario().as_deref(), computador().as_deref());
    let mut s: String = limpo
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .take(MAX_CARACTERES)
        .collect();
    if limpo.chars().count() > MAX_CARACTERES {
        s.push('…');
    }
    s
}

/// Instala o gancho de pânico (mantém o anterior, que escreve no stderr quando há console).
pub fn instalar_gancho() {
    let anterior = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let mensagem = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "(sem mensagem)".into());
        // Só o arquivo-fonte relativo do crate e a linha: nada do disco do usuário.
        let onde = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()));
        if let Some(pasta) = crate::preferencias::pasta() {
            let _ = gravar(&pasta, &texto_da_falha(onde, &mensagem));
        }
        anterior(info);
    }));
}

const MAX_AVISOS: usize = 4;
const MAX_CARACTERES_AVISO: usize = 300;

/// Últimos avisos do GLib/GTK, já higienizados: vão junto se o programa cair logo depois.
static AVISOS: std::sync::Mutex<std::collections::VecDeque<String>> =
    std::sync::Mutex::new(std::collections::VecDeque::new());

/// Uma linha de aviso do GTK como pode ir para o arquivo: sem caminho nem nome de arquivo
/// (mensagens do GLib citam arquivos entre aspas tipográficas ou como `file:///…`).
pub fn linha_de_aviso(nivel: &str, dominio: &str, mensagem: &str) -> String {
    let normal = mensagem
        .replace(['\u{201C}', '\u{201D}', '\u{2018}', '\u{2019}'], "\"")
        .replace("file://", " ");
    let limpo = crate::relato::higienizar(&normal, usuario().as_deref(), computador().as_deref());
    let mut s: String = format!("{nivel} {dominio}: {limpo}")
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_CARACTERES_AVISO)
        .collect();
    s.truncate(s.trim_end().len());
    s
}

fn guardar_aviso(linha: String) {
    if let Ok(mut avisos) = AVISOS.try_lock() {
        if avisos.len() == MAX_AVISOS {
            avisos.pop_front();
        }
        avisos.push_back(linha);
    }
}

fn com_avisos(texto: String) -> String {
    let avisos = AVISOS
        .try_lock()
        .map(|a| a.iter().cloned().collect::<Vec<_>>());
    match avisos {
        Ok(a) if !a.is_empty() => format!("{texto}\nantes: {}", a.join("\n")),
        _ => texto,
    }
}

fn gravar_texto(texto: &str) {
    if let Some(pasta) = crate::preferencias::pasta() {
        let _ = gravar(&pasta, texto);
    }
}

/// Avisos e erros do GLib/GTK: guarda os últimos e, no erro fatal (o GLib chama `abort` logo
/// depois), grava a falha. A saída padrão do GLib continua igual. Chamar uma vez, cedo no `main`.
pub fn instalar_registro_glib() {
    use gtk4::glib::{LogLevel, log_set_writer_func, log_writer_default};
    log_set_writer_func(|nivel, campos| {
        let nome = match nivel {
            LogLevel::Error => Some("erro"),
            LogLevel::Critical => Some("crítico"),
            LogLevel::Warning => Some("aviso"),
            _ => None,
        };
        if let Some(nome) = nome {
            let campo = |chave: &str| {
                campos
                    .iter()
                    .find(|c| c.key() == chave)
                    .and_then(|c| c.value_str())
                    .unwrap_or("")
                    .to_string()
            };
            let linha = linha_de_aviso(nome, &campo("GLIB_DOMAIN"), &campo("MESSAGE"));
            if nivel == LogLevel::Error {
                gravar_texto(&com_avisos(texto_da_falha(None, &linha)));
            } else {
                guardar_aviso(linha);
            }
        }
        log_writer_default(nivel, campos)
    });
}

/// Exceção nativa que ninguém tratou (acesso inválido, pilha estourada…): grava código, DLL e
/// deslocamento antes de o Windows encerrar o processo. Só o nome do arquivo da DLL, nunca a pasta.
#[cfg(windows)]
pub fn instalar_filtro_nativo() {
    use windows_sys::Win32::System::Diagnostics::Debug::{
        EXCEPTION_POINTERS, SetUnhandledExceptionFilter,
    };
    use windows_sys::Win32::System::LibraryLoader::{
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
        GetModuleFileNameW, GetModuleHandleExW,
    };

    fn modulo_de(endereco: usize) -> String {
        let mut modulo = std::ptr::null_mut();
        // SAFETY: consulta sem efeito; o endereço só é usado para achar a DLL que o contém.
        let achou = unsafe {
            GetModuleHandleExW(
                GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS
                    | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                endereco as *const u16,
                &mut modulo,
            )
        } != 0;
        if !achou {
            return format!("endereço sem módulo +0x{endereco:X}");
        }
        let mut nome = [0u16; 260];
        // SAFETY: buffer local com o tamanho informado.
        let n = unsafe { GetModuleFileNameW(modulo, nome.as_mut_ptr(), nome.len() as u32) };
        let caminho = String::from_utf16_lossy(&nome[..n as usize]);
        let arquivo = caminho
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or("?")
            .to_string();
        format!("{arquivo}+0x{:X}", endereco.wrapping_sub(modulo as usize))
    }

    unsafe extern "system" fn filtro(info: *const EXCEPTION_POINTERS) -> i32 {
        // SAFETY: o Windows entrega ponteiros válidos durante a chamada do filtro.
        let (codigo, endereco) = unsafe {
            match info.as_ref().and_then(|i| i.ExceptionRecord.as_ref()) {
                Some(r) => (r.ExceptionCode as u32, r.ExceptionAddress as usize),
                None => (0, 0),
            }
        };
        let texto = format!("exceção nativa 0x{codigo:08X} em {}", modulo_de(endereco));
        gravar_texto(&com_avisos(texto_da_falha(None, &texto)));
        0 // EXCEPTION_CONTINUE_SEARCH: o Windows segue e encerra o processo como antes.
    }

    // SAFETY: troca o filtro do processo no começo do `main`; o anterior (nenhum) é descartado.
    unsafe {
        SetUnhandledExceptionFilter(Some(filtro));
    }
}

fn gravar(pasta: &Path, texto: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(pasta)?;
    std::fs::write(pasta.join(ARQUIVO_FALHA), texto)
}

/// O que aconteceu na sessão anterior, se ela não terminou bem. Apaga os registros lidos.
/// `None` = terminou normalmente (ou é a primeira vez).
pub fn recuperar_em(pasta: &Path) -> Option<String> {
    let falha_arquivo = pasta.join(ARQUIVO_FALHA);
    let sessao = pasta.join(ARQUIVO_SESSAO);
    let detalhe = std::fs::File::open(&falha_arquivo).ok().and_then(|f| {
        let mut bytes = Vec::new();
        f.take(MAX_BYTES).read_to_end(&mut bytes).ok()?;
        let t: String = String::from_utf8_lossy(&bytes)
            .chars()
            .filter(|c| !c.is_control() || *c == '\n')
            .take(MAX_CARACTERES)
            .collect();
        Some(t.trim().to_string()).filter(|t| !t.is_empty())
    });
    let sessao_aberta = sessao.exists();
    let _ = std::fs::remove_file(&falha_arquivo);
    let _ = std::fs::remove_file(&sessao);
    match (detalhe, sessao_aberta) {
        (Some(d), _) => Some(d),
        (None, true) => Some(crate::idioma::t("sem detalhes disponíveis").into()),
        (None, false) => None,
    }
}

/// Marca a sessão como aberta (chamar quando a instância principal iniciar).
pub fn marcar_sessao_em(pasta: &Path) {
    let _ = std::fs::create_dir_all(pasta);
    let _ = std::fs::write(pasta.join(ARQUIVO_SESSAO), b"");
}

/// Sessão encerrada normalmente.
pub fn encerrar_sessao_em(pasta: &Path) {
    let _ = std::fs::remove_file(pasta.join(ARQUIVO_SESSAO));
}

pub fn pasta() -> Option<PathBuf> {
    crate::preferencias::pasta()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pasta_teste(nome: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("cps-falha-{nome}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn aviso_do_gtk_sai_sem_caminho_nem_arquivo() {
        let l = linha_de_aviso(
            "crítico",
            "Gtk",
            "Error opening file \u{201C}C:\\Users\\Fulano\\Documentos\\contrato.pdf\u{201D}: \
             Permission denied",
        );
        assert!(l.starts_with("crítico Gtk: "), "{l}");
        assert!(!l.contains("contrato") && !l.contains("Fulano"), "{l}");
        assert!(l.contains("Permission denied"), "{l}");
        let u = linha_de_aviso("aviso", "GLib-GIO", "falhou file:///C:/x/segredo.pdf: erro");
        assert!(!u.contains("segredo"), "{u}");
    }

    /// Roda este mesmo teste num processo filho com `CPS_TESTE_QUEDA` e a pasta de dados
    /// trocada; o filho cai de verdade e o pai lê o que ficou gravado.
    fn queda_em_filho(nome_teste: &str, tipo: &str) -> String {
        let dados = pasta_teste(tipo);
        let saida = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", nome_teste, "--nocapture", "--test-threads=1"])
            .env("CPS_TESTE_QUEDA", tipo)
            .env("LOCALAPPDATA", &dados)
            .env("XDG_CONFIG_HOME", &dados)
            .output()
            .unwrap();
        assert!(!saida.status.success(), "o filho deveria ter caído");
        let pasta = dados.join("CountPDFSimple");
        let texto = std::fs::read_to_string(pasta.join(ARQUIVO_FALHA)).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dados);
        texto
    }

    #[test]
    fn erro_fatal_do_glib_fica_gravado() {
        if std::env::var("CPS_TESTE_QUEDA").as_deref() == Ok("glib") {
            instalar_registro_glib();
            gtk4::glib::g_warning!("Gtk", "aviso antes em C:\\pasta\\doc.pdf: x");
            gtk4::glib::g_error!("Gtk", "teste de queda");
            return;
        }
        let t = queda_em_filho("falha::tests::erro_fatal_do_glib_fica_gravado", "glib");
        assert!(t.contains("erro Gtk: teste de queda"), "{t}");
        assert!(
            t.contains("aviso Gtk: aviso antes") && !t.contains("doc.pdf"),
            "{t}"
        );
    }

    #[cfg(windows)]
    #[test]
    fn excecao_nativa_fica_gravada() {
        if std::env::var("CPS_TESTE_QUEDA").as_deref() == Ok("nativa") {
            instalar_filtro_nativo();
            // SAFETY: não é seguro de propósito: provoca o acesso inválido que o filtro registra.
            unsafe { std::ptr::read_volatile(std::ptr::null::<u8>()) };
            return;
        }
        let t = queda_em_filho("falha::tests::excecao_nativa_fica_gravada", "nativa");
        assert!(t.contains("exceção nativa 0xC0000005 em "), "{t}");
        assert!(t.contains(".exe+0x"), "{t}");
    }

    #[test]
    fn aviso_longo_ou_com_controle_fica_numa_linha_curta() {
        let l = linha_de_aviso("aviso", "Gdk", &format!("a\nb\u{7}{}", "x".repeat(900)));
        assert!(!l.contains('\n') && !l.contains('\u{7}'));
        assert!(l.chars().count() <= MAX_CARACTERES_AVISO);
    }

    #[test]
    fn sessao_normal_nao_acusa_nada() {
        let p = pasta_teste("normal");
        assert_eq!(recuperar_em(&p), None);
        marcar_sessao_em(&p);
        encerrar_sessao_em(&p);
        assert_eq!(recuperar_em(&p), None);
        std::fs::remove_dir_all(&p).unwrap();
    }

    #[test]
    fn sessao_que_nao_terminou_e_acusada_uma_vez() {
        let p = pasta_teste("aberta");
        marcar_sessao_em(&p);
        assert!(recuperar_em(&p).unwrap().contains("sem detalhes"));
        assert_eq!(recuperar_em(&p), None, "acusada uma vez só");
        std::fs::remove_dir_all(&p).unwrap();
    }

    #[test]
    fn detalhe_do_panico_vem_limitado_e_sem_controle() {
        let p = pasta_teste("detalhe");
        marcar_sessao_em(&p);
        let longo = format!("a\u{1b}[31m{}", "x".repeat(10_000));
        gravar(&p, &longo).unwrap();
        let r = recuperar_em(&p).unwrap();
        assert!(!r.contains('\u{1b}'));
        assert!(r.chars().count() <= MAX_CARACTERES);
        assert!(!p.join(ARQUIVO_FALHA).exists() && !p.join(ARQUIVO_SESSAO).exists());
        std::fs::remove_dir_all(&p).unwrap();
    }

    #[test]
    fn texto_da_falha_esconde_caminho() {
        let t = texto_da_falha(
            Some("crates\\gui\\src\\main.rs:10".into()),
            r"abrir C:\Users\Ana\contrato.pdf: negado",
        );
        assert!(!t.contains("Ana"), "{t}");
        assert!(t.contains("falha interna em"));
    }
}
