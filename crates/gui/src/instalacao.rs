//! A instalação do leitor no Windows contra malware sem privilégio de administrador
//! (`docs/seguranca.md`, seção 2.8: autoverificação e ambiente saneado).
//!
//! - [`limpar_ambiente`]: variáveis de ambiente do usuário são graváveis por qualquer processo
//!   dele. Várias fazem o GTK, o GLib, o GdkPixbuf ou o fontconfig carregar módulos ou
//!   configurações de outra pasta (`GIO_EXTRA_MODULES`, `GDK_PIXBUF_MODULE_FILE`,
//!   `GTK_EXE_PREFIX`, `XDG_DATA_DIRS`...). Saem todas antes de o GTK iniciar, e cada biblioteca
//!   volta a achar seus arquivos ao lado das próprias DLLs, na pasta protegida do programa.
//! - [`conferir`]: se o usuário comum consegue alterar a pasta do programa, um malware sem
//!   privilégio também consegue, e o leitor mostra um aviso permanente.
//!
//! Fora do Windows quase nada daqui é usado (`conferir` devolve `NaoConferida`): no Linux a
//! instalação é do gerenciador de pacotes e a busca de bibliotecas é a do sistema.
#![cfg_attr(not(windows), allow(dead_code))]

use std::path::Path;

/// Prefixos e nomes que mudam de onde o GTK e suas bibliotecas carregam código ou dados.
const PREFIXOS_REMOVIDOS: &[&str] = &[
    "GIO_",
    "GTK_",
    "GDK_PIXBUF_",
    "GSETTINGS_",
    "GST_",
    "GOBJECT_",
    "GI_",
    "FONTCONFIG_",
    "FC_",
];
const NOMES_REMOVIDOS: &[&str] = &["XDG_DATA_DIRS", "XDG_CONFIG_DIRS", "PANGOCAIRO_BACKEND"];

/// A variável sai do ambiente antes de o GTK iniciar? Nomes no Windows não diferenciam caixa.
pub fn deve_remover(nome: &str) -> bool {
    let nome = nome.to_ascii_uppercase();
    PREFIXOS_REMOVIDOS.iter().any(|p| nome.starts_with(p))
        || NOMES_REMOVIDOS.iter().any(|n| nome == *n)
}

/// Remove do próprio processo as variáveis de [`deve_remover`]. Chamar no começo do `main`,
/// antes de criar qualquer thread e antes do GTK.
#[cfg(windows)]
pub fn limpar_ambiente() {
    let nomes: Vec<std::ffi::OsString> = std::env::vars_os()
        .map(|(k, _)| k)
        .filter(|k| k.to_str().is_none_or(deve_remover))
        .collect();
    for k in nomes {
        // SAFETY: chamado no começo do `main`, antes de qualquer outra thread existir; nada lê
        // o ambiente ao mesmo tempo.
        unsafe { std::env::remove_var(k) };
    }
}

/// Mensagem quando se tenta abrir um documento com o leitor rodando como administrador.
pub const RECUSA_ELEVADO: &str = crate::idioma::n_(
    "Por segurança, o CountPDFSimple não abre documentos como \
     administrador. Feche esta janela e abra o leitor pelo atalho do menu Iniciar ou da área de \
     trabalho.",
);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Estado {
    /// Nenhuma parte da instalação pode ser alterada pelo usuário atual.
    Protegida,
    /// O leitor roda como administrador: a conferência não diz nada.
    Elevado,
    /// Quantos arquivos ou pastas da instalação o usuário atual consegue alterar.
    Gravavel(usize),
    /// Build de desenvolvimento (a pasta `target` é sempre gravável) ou outro sistema.
    NaoConferida,
    /// O Windows recusou restringir a busca de DLL (`SetDefaultDllDirectories`).
    DllSemRestricao,
}

impl Estado {
    /// Linha do relato de problema: sem caminho, só o fato.
    pub fn para_relato(&self) -> String {
        match self {
            Estado::Protegida => "protegida".into(),
            Estado::Elevado => "rodando como administrador".into(),
            Estado::Gravavel(n) => format!("{n} local(is) alterável(is) sem administrador"),
            Estado::NaoConferida => "não conferida".into(),
            Estado::DllSemRestricao => "busca de DLL não restrita".into(),
        }
    }

    /// Texto da faixa de aviso, se houver o que avisar.
    pub fn aviso(&self) -> Option<&'static str> {
        match self {
            Estado::Gravavel(_) => Some(crate::idioma::t(
                "Esta cópia do CountPDFSimple está numa pasta que outros programas podem \
                 alterar. Para sua segurança, instale-o pelo instalador oficial.",
            )),
            Estado::Elevado => Some(crate::idioma::t(
                "O CountPDFSimple está aberto como administrador. Por segurança, ele não abre \
                 documentos assim: feche e abra de novo pelo atalho.",
            )),
            Estado::DllSemRestricao => Some(crate::idioma::t(
                "O Windows não aceitou uma proteção do CountPDFSimple ao carregar componentes. \
                 Use Relatar problema para nos avisar.",
            )),
            Estado::Protegida | Estado::NaoConferida => None,
        }
    }
}

/// Pastas, relativas à raiz da instalação, que guardam código ou dados que o GTK carrega.
pub const PASTAS_CONFERIDAS: &[&str] = &[
    "",
    "bin",
    "lib",
    "lib\\gdk-pixbuf-2.0\\2.10.0",
    "lib\\gdk-pixbuf-2.0\\2.10.0\\loaders",
    "share",
    "share\\glib-2.0\\schemas",
    "share\\icons",
    "etc",
    "etc\\fonts",
];

/// Arquivos a conferir: todo `.exe`, `.dll` e `.cache` de `bin` e dos módulos.
pub fn arquivos_conferidos(raiz: &Path) -> Vec<String> {
    let mut lista = Vec::new();
    for pasta in [
        "bin",
        "lib\\gdk-pixbuf-2.0\\2.10.0",
        "lib\\gdk-pixbuf-2.0\\2.10.0\\loaders",
    ] {
        let Ok(itens) = std::fs::read_dir(raiz.join(pasta)) else {
            continue;
        };
        for item in itens.flatten() {
            let nome = item.file_name().to_string_lossy().into_owned();
            let ext = Path::new(&nome)
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase());
            if matches!(ext.as_deref(), Some("exe" | "dll" | "cache")) {
                lista.push(format!("{pasta}\\{nome}"));
            }
        }
    }
    lista
}

/// Confere a instalação em que o `cps.exe` está (a raiz é a pasta acima de `bin`). Em build de
/// desenvolvimento só confere com `CPS_VERIFICAR_INSTALACAO=1` (a variável só liga a
/// conferência; desligar não depende dela).
#[cfg(windows)]
pub fn conferir() -> Estado {
    if cfg!(debug_assertions) && std::env::var_os("CPS_VERIFICAR_INSTALACAO").is_none() {
        return Estado::NaoConferida;
    }
    if confinamento::instalacao::processo_elevado() {
        return Estado::Elevado;
    }
    let Some(bin) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    else {
        return Estado::Gravavel(1);
    };
    let raiz = bin.parent().map_or(bin.clone(), Path::to_path_buf);
    let arquivos = arquivos_conferidos(&raiz);
    let arquivos: Vec<&str> = arquivos.iter().map(String::as_str).collect();
    let mut achados = confinamento::instalacao::locais_graveis(&raiz, PASTAS_CONFERIDAS, &arquivos);
    // A pasta do próprio executável sempre (cópia solta, sem a estrutura bin/lib/share).
    if !achados.contains(&bin) && confinamento::instalacao::pasta_gravavel(&bin) {
        achados.push(bin);
    }
    match achados.len() {
        0 => Estado::Protegida,
        n => Estado::Gravavel(n),
    }
}

#[cfg(not(windows))]
pub fn conferir() -> Estado {
    Estado::NaoConferida
}

/// Proteções que não puderam ser ligadas neste Windows, só pelo nome (R-68). O programa instalado
/// não tem console: sem isto, a falha não chegava a ninguém.
static FALHAS: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());

pub fn anotar_falha(qual: &'static str) {
    if let Ok(mut f) = FALHAS.lock()
        && !f.contains(&qual)
    {
        f.push(qual);
    }
}

fn texto_das_falhas(falhas: &[&str]) -> Option<String> {
    (!falhas.is_empty()).then(|| format!("sem proteção de {}", falhas.join(", ")))
}

/// Linha da instalação no relato de problema: o estado e as proteções que faltaram.
pub fn para_relato() -> String {
    let estado = estado().para_relato();
    match FALHAS.lock().ok().and_then(|f| texto_das_falhas(&f)) {
        Some(f) => format!("{estado}; {f}"),
        None => estado,
    }
}

/// Avisos permanentes da janela: o da instalação e o das proteções que faltaram.
pub fn avisos() -> Vec<&'static str> {
    let faltou = FALHAS.lock().is_ok_and(|f| !f.is_empty());
    estado()
        .aviso()
        .into_iter()
        .chain(faltou.then(|| {
            crate::idioma::t(
                "Parte da proteção contra outros programas não pôde ser ligada neste Windows. \
                 Evite abrir PDFs com senha e use Relatar problema para nos avisar.",
            )
        }))
        .collect()
}

static ESTADO: std::sync::OnceLock<Estado> = std::sync::OnceLock::new();

/// Guarda o resultado da conferência feita no `main` (uma vez por processo).
pub fn definir_estado(estado: Estado) {
    let _ = ESTADO.set(estado);
}

/// O resultado guardado; sem conferência, `NaoConferida`.
pub fn estado() -> &'static Estado {
    ESTADO.get_or_init(|| Estado::NaoConferida)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variaveis_que_carregam_codigo_ou_dados_saem() {
        for v in [
            "GIO_EXTRA_MODULES",
            "gio_module_dir",
            "GDK_PIXBUF_MODULE_FILE",
            "GDK_PIXBUF_MODULEDIR",
            "GTK_EXE_PREFIX",
            "GTK_DATA_PREFIX",
            "GTK_PATH",
            "GTK_DEBUG",
            "GTK_THEME",
            "GSETTINGS_SCHEMA_DIR",
            "GSETTINGS_BACKEND",
            "GST_PLUGIN_PATH",
            "FONTCONFIG_FILE",
            "FONTCONFIG_PATH",
            "XDG_DATA_DIRS",
            "xdg_config_dirs",
            "PANGOCAIRO_BACKEND",
        ] {
            assert!(deve_remover(v), "{v}");
        }
    }

    #[test]
    fn variaveis_do_sistema_e_do_leitor_ficam() {
        for v in [
            "PATH",
            "SystemRoot",
            "windir",
            "LOCALAPPDATA",
            "USERPROFILE",
            "TEMP",
            "LANG",
            "CPS_TELEMETRIA",
            "GSK_RENDERER",
            "GDK_SCALE",
            "XDG_DATA_HOME",
            "GTKX",
        ] {
            assert!(!deve_remover(v), "{v}");
        }
    }

    #[test]
    fn protecao_que_falta_aparece_no_relato() {
        assert_eq!(texto_das_falhas(&[]), None);
        assert_eq!(
            texto_das_falhas(&["carga de DLL", "teclado da senha"]).as_deref(),
            Some("sem proteção de carga de DLL, teclado da senha")
        );
    }

    #[test]
    fn avisos_e_relato_nao_levam_caminho() {
        for e in [
            Estado::Protegida,
            Estado::Elevado,
            Estado::Gravavel(3),
            Estado::NaoConferida,
            Estado::DllSemRestricao,
        ] {
            let r = e.para_relato();
            assert!(!r.contains(':') && !r.contains('\\'), "{r}");
        }
        assert!(Estado::Protegida.aviso().is_none());
        assert!(Estado::NaoConferida.aviso().is_none());
        assert!(
            Estado::Gravavel(1)
                .aviso()
                .unwrap()
                .contains("instalador oficial")
        );
    }

    // Caminhos com `\`, como o Windows os mostra; o `join` do Linux usaria `/`.
    #[cfg(windows)]
    #[test]
    fn arquivos_conferidos_acha_exe_dll_e_cache() {
        let raiz = std::env::temp_dir().join(format!("cps-conferidos-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&raiz);
        let mods = raiz
            .join("lib")
            .join("gdk-pixbuf-2.0")
            .join("2.10.0")
            .join("loaders");
        std::fs::create_dir_all(&mods).unwrap();
        std::fs::create_dir_all(raiz.join("bin")).unwrap();
        for f in ["bin/cps.exe", "bin/libgtk.dll", "bin/LEIAME.txt"] {
            std::fs::write(raiz.join(f), b"x").unwrap();
        }
        std::fs::write(mods.join("libpixbufloader-png.dll"), b"x").unwrap();
        std::fs::write(mods.parent().unwrap().join("loaders.cache"), b"x").unwrap();
        let mut achados = arquivos_conferidos(&raiz);
        achados.sort();
        std::fs::remove_dir_all(&raiz).unwrap();
        assert_eq!(
            achados,
            [
                "bin\\cps.exe",
                "bin\\libgtk.dll",
                "lib\\gdk-pixbuf-2.0\\2.10.0\\loaders.cache",
                "lib\\gdk-pixbuf-2.0\\2.10.0\\loaders\\libpixbufloader-png.dll",
            ]
        );
    }
}
