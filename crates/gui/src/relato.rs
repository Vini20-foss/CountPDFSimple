//! "Relatar problema": monta um relatório de diagnóstico e o endereço de uma issue nova do
//! GitHub já preenchida com ele. O leitor não usa rede: quem envia é o usuário, no navegador,
//! depois de ver o texto exato que vai sair.
//!
//! Privacidade: o relatório é público. Nunca leva conteúdo, nome ou caminho do documento. A
//! telemetria já vem filtrada (`telemetria::eventos_para_relato`); o texto livre que sobra (a
//! última mensagem de erro e o nome do sistema) passa por `higienizar`, que troca caminhos,
//! nome de usuário e nome do computador por marcadores.

/// Repositório que recebe as issues.
pub const REPOSITORIO: &str = "Vini20-foss/CountPDFSimple";

/// Teto do endereço inteiro. O GitHub recusa URLs muito longas (por volta de 8 KiB); o
/// relatório perde os eventos mais antigos até caber.
pub const MAX_URL: usize = 7_000;

/// Quantos eventos da telemetria entram, no máximo.
pub const MAX_EVENTOS: usize = 30;

const CAMINHO: &str = "<caminho>";
const USUARIO: &str = "<usuário>";
const COMPUTADOR: &str = "<computador>";

#[derive(Debug, Clone, Default)]
pub struct Dados {
    pub versao: String,
    pub sistema: String,
    pub arquitetura: String,
    pub gtk: String,
    pub adwaita: String,
    pub tema: String,
    pub escala: Option<f64>,
    /// Resultado do teste do confinamento (renderizador subindo preso e se conferindo).
    pub confinamento: String,
    /// Estado da autoverificação da instalação (sem caminhos).
    pub instalacao: String,
    pub ultimo_erro: Option<String>,
    /// Linhas JSON já filtradas, da mais antiga para a mais nova.
    pub eventos: Vec<String>,
    /// Nomes a esconder em qualquer texto livre (usuário e computador).
    pub usuario: Option<String>,
    pub computador: Option<String>,
}

/// Troca caminhos, nome de usuário e nome do computador por marcadores.
///
/// Caminho: começa em `X:\`, `X:/`, `\\` ou numa `/` no início de palavra, e vai até `": "`
/// (o separador das mensagens de erro), fim de linha ou fim do texto. Assim um caminho com
/// espaços some inteiro, e o motivo depois dos dois pontos continua legível.
pub fn higienizar(texto: &str, usuario: Option<&str>, computador: Option<&str>) -> String {
    let mut saida = String::with_capacity(texto.len());
    let bytes = texto.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if inicio_de_caminho(bytes, i) {
            let resto = &texto[i..];
            let fim = [resto.find(": "), resto.find('\n')]
                .into_iter()
                .flatten()
                .min()
                .unwrap_or(resto.len());
            saida.push_str(CAMINHO);
            i += fim;
            continue;
        }
        let c = texto[i..].chars().next().expect("índice em limite de char");
        saida.push(c);
        i += c.len_utf8();
    }
    for (nome, marcador) in [(usuario, USUARIO), (computador, COMPUTADOR)] {
        if let Some(nome) = nome.filter(|n| n.chars().count() >= 2) {
            saida = trocar_sem_caixa(&saida, nome, marcador);
        }
    }
    saida
}

fn inicio_de_caminho(b: &[u8], i: usize) -> bool {
    let inicio_de_palavra =
        i == 0 || matches!(b[i - 1], b' ' | b'\t' | b'\n' | b'"' | b'\'' | b'(' | b'`');
    if !inicio_de_palavra {
        return false;
    }
    let unidade = b.len() > i + 2
        && b[i].is_ascii_alphabetic()
        && b[i + 1] == b':'
        && matches!(b[i + 2], b'\\' | b'/');
    let unc = b.len() > i + 1 && b[i] == b'\\' && b[i + 1] == b'\\';
    let unix = b[i] == b'/' && b.len() > i + 1 && b[i + 1].is_ascii_alphanumeric();
    unidade || unc || unix
}

/// Troca toda ocorrência de `nome`, sem diferenciar caixa, comparando caractere a caractere no
/// próprio texto. (Comparar índices de `to_lowercase()` com os do original quebra: "İ" ganha um
/// byte em minúsculas e "Ω" perde um, e o índice cai no meio de um caractere.)
fn trocar_sem_caixa(texto: &str, nome: &str, marcador: &str) -> String {
    if nome.is_empty() {
        return texto.to_string();
    }
    let mut saida = String::with_capacity(texto.len());
    let mut resto = texto;
    while let Some(c) = resto.chars().next() {
        match casar_sem_caixa(resto, nome) {
            Some(tamanho) => {
                saida.push_str(marcador);
                resto = resto.get(tamanho..).unwrap_or_default();
            }
            None => {
                saida.push(c);
                resto = resto.get(c.len_utf8()..).unwrap_or_default();
            }
        }
    }
    saida
}

/// Se `texto` começa com `nome` (sem diferenciar caixa), devolve quantos bytes de `texto` casaram.
fn casar_sem_caixa(texto: &str, nome: &str) -> Option<usize> {
    let mut letras = texto.char_indices();
    for esperado in nome.chars() {
        let (_, c) = letras.next()?;
        if !c.to_lowercase().eq(esperado.to_lowercase()) {
            return None;
        }
    }
    Some(letras.next().map_or(texto.len(), |(fim, _)| fim))
}

/// Codificação percentual de um componente de URL (RFC 3986: só os não reservados ficam).
pub fn codificar(texto: &str) -> String {
    let mut saida = String::with_capacity(texto.len() * 3);
    for b in texto.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            saida.push(b as char);
        } else {
            saida.push_str(&format!("%{b:02X}"));
        }
    }
    saida
}

fn titulo(d: &Dados) -> String {
    let h = |t: &str| higienizar(t, d.usuario.as_deref(), d.computador.as_deref());
    match &d.ultimo_erro {
        Some(e) => {
            let e = h(e);
            let curto: String = e.chars().take(80).collect();
            if curto.len() < e.len() {
                format!("Erro: {curto}…")
            } else {
                format!("Erro: {curto}")
            }
        }
        None => "Relato de problema".into(),
    }
}

/// Corpo da issue em Markdown, com os `n` eventos mais recentes.
fn corpo(d: &Dados, n: usize) -> String {
    let h = |t: &str| higienizar(t, d.usuario.as_deref(), d.computador.as_deref());
    let mut s = String::new();
    s.push_str("**O que você estava fazendo:** (opcional, uma linha)\n\n");
    s.push_str("### Diagnóstico gerado pelo CountPDFSimple\n\n");
    s.push_str(&format!("- Versão: {}\n", d.versao));
    s.push_str(&format!(
        "- Sistema: {} ({})\n",
        h(&d.sistema),
        d.arquitetura
    ));
    s.push_str(&format!("- GTK {} · libadwaita {}\n", d.gtk, d.adwaita));
    match d.escala {
        Some(e) => s.push_str(&format!("- Tema: {} · escala da tela {e}\n", d.tema)),
        None => s.push_str(&format!("- Tema: {}\n", d.tema)),
    }
    s.push_str(&format!(
        "- Confinamento do renderizador: {}\n",
        h(&d.confinamento)
    ));
    if !d.instalacao.is_empty() {
        s.push_str(&format!("- Instalação: {}\n", h(&d.instalacao)));
    }
    match &d.ultimo_erro {
        Some(e) => s.push_str(&format!("- Último erro: `{}`\n", h(e).replace('`', "'"))),
        None => s.push_str("- Último erro: nenhum nesta sessão\n"),
    }
    let inicio = d.eventos.len().saturating_sub(n);
    let eventos = &d.eventos[inicio..];
    if !eventos.is_empty() {
        s.push_str(&format!(
            "\n<details><summary>Últimos {} eventos (sem conteúdo, nome ou caminho do documento)</summary>\n\n```\n",
            eventos.len()
        ));
        for e in eventos {
            s.push_str(&h(e));
            s.push('\n');
        }
        s.push_str("```\n</details>\n");
    }
    s
}

fn url(titulo: &str, corpo: &str) -> String {
    format!(
        "https://github.com/{REPOSITORIO}/issues/new?title={}&body={}",
        codificar(titulo),
        codificar(corpo)
    )
}

/// Relatório pronto: o corpo que o usuário vê e o endereço que abre a issue com esse mesmo
/// corpo. Tira eventos antigos até o endereço caber em `MAX_URL`; o corpo mostrado é sempre o
/// que vai no endereço.
pub fn preparar(d: &Dados) -> (String, String) {
    let titulo = titulo(d);
    let mut n = d.eventos.len().min(MAX_EVENTOS);
    loop {
        let corpo = corpo(d, n);
        let endereco = url(&titulo, &corpo);
        if endereco.len() <= MAX_URL || n == 0 {
            if endereco.len() <= MAX_URL {
                return (corpo, endereco);
            }
            // Sem eventos e ainda grande (erro enorme): corta o corpo por caracteres.
            let mut corpo: String = corpo.chars().collect();
            while url(&titulo, &corpo).len() > MAX_URL && !corpo.is_empty() {
                let novo = corpo.chars().count() * 9 / 10;
                corpo = corpo.chars().take(novo).collect();
            }
            let endereco = url(&titulo, &corpo);
            return (corpo, endereco);
        }
        n -= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nomes_com_unicode_que_muda_de_tamanho_nao_derrubam_nem_vazam() {
        // "İ" ganha um byte em minúsculas e "Ω" (sinal de ohm) perde um: o total fica igual,
        // mas as posições dos caracteres não casam mais.
        for (texto, nome) in [
            ("İxyΩ", "xy"),
            ("İxyΩİ", "XY"),
            ("İxΩ ana", "ana"),
            ("ΩİANAΩİ", "ana"),
            ("\u{212A}elvin ana \u{130}", "ANA"),
            ("ana \u{130}\u{130} b", "\u{130}\u{130}"),
            ("ßana", "ana"),
        ] {
            let saida = higienizar(texto, Some(nome), None);
            assert!(
                !saida.to_lowercase().contains(&nome.to_lowercase()),
                "{nome:?} vazou em {saida:?}"
            );
        }
        // Nome com acentos, em caixa diferente.
        let saida = higienizar("erro de JOÃO na máquina", Some("joão"), None);
        assert_eq!(saida, "erro de <usuário> na máquina");
    }

    #[test]
    fn higienizar_nunca_entra_em_panico() {
        // Varredura de combinações de caracteres que costumam quebrar índices de bytes.
        let pecas = [
            "C:\\", "\\\\", "/", "a", "Ω", "İ", "\u{212A}", "ß", "🙂", ": ", "\n", " ", "\"", "x:",
        ];
        for a in pecas {
            for b in pecas {
                for c in pecas {
                    let texto = format!("{a}{b}{c}{a}");
                    let _ = higienizar(&texto, Some("İΩ"), Some("ß🙂"));
                    let _ = higienizar(&texto, Some(a), Some(b));
                }
            }
        }
    }

    fn dados() -> Dados {
        Dados {
            versao: "0.1.0".into(),
            sistema: "Windows 11 (build 26100)".into(),
            arquitetura: "x86_64".into(),
            gtk: "4.24.2".into(),
            adwaita: "1.10.0".into(),
            tema: "Fluent, claro".into(),
            escala: Some(1.5),
            confinamento: "ok".into(),
            instalacao: "protegida".into(),
            ultimo_erro: Some(
                r"abrir C:\Users\Ana Maria\Documentos\contrato final.pdf: Acesso negado. (os error 5)"
                    .into(),
            ),
            eventos: vec![r#"{"ts":1,"evento":"sessao_iniciada","versao":"0.1.0"}"#.into()],
            usuario: Some("Ana Maria".into()),
            computador: Some("PC-DA-ANA".into()),
        }
    }

    #[test]
    fn caminho_com_espacos_some_inteiro_e_o_motivo_fica() {
        let h = higienizar(
            r"abrir C:\Users\Ana Maria\Documentos\contrato final.pdf: Acesso negado.",
            None,
            None,
        );
        assert_eq!(h, "abrir <caminho>: Acesso negado.");
    }

    #[test]
    fn unc_unix_e_barra_normal_tambem_somem() {
        assert_eq!(
            higienizar(r"ler \\servidor\pasta\a.pdf: x", None, None),
            "ler <caminho>: x"
        );
        assert_eq!(
            higienizar("ler /home/ana/a.pdf: x", None, None),
            "ler <caminho>: x"
        );
        assert_eq!(higienizar("C:/dados/a.pdf", None, None), "<caminho>");
        // Barra no meio de palavra não é caminho.
        assert_eq!(higienizar("e/ou 3/4", None, None), "e/ou 3/4");
    }

    #[test]
    fn usuario_e_computador_somem_sem_diferenciar_caixa() {
        let h = higienizar(
            "sessão de ana maria em pc-da-ana",
            Some("Ana Maria"),
            Some("PC-DA-ANA"),
        );
        assert_eq!(h, "sessão de <usuário> em <computador>");
        // Nome de uma letra não é trocado (estragaria o texto inteiro).
        assert_eq!(higienizar("abc", Some("a"), None), "abc");
    }

    #[test]
    fn relatorio_nao_leva_nada_do_documento_nem_da_pessoa() {
        let (corpo, endereco) = preparar(&dados());
        for vazamento in ["Ana", "ana", "contrato", "Documentos", "PC-DA"] {
            assert!(
                !corpo.contains(vazamento),
                "{vazamento} vazou no corpo:\n{corpo}"
            );
            assert!(!endereco.contains(vazamento), "{vazamento} vazou na URL");
        }
        assert!(corpo.contains("Acesso negado"), "{corpo}");
        assert!(corpo.contains("Windows 11 (build 26100)"), "{corpo}");
        assert!(corpo.contains("- Instalação: protegida"), "{corpo}");
    }

    #[test]
    fn endereco_aponta_para_issue_nova_com_corpo_igual_ao_mostrado() {
        let (corpo, endereco) = preparar(&dados());
        let prefixo = format!("https://github.com/{REPOSITORIO}/issues/new?title=");
        assert!(endereco.starts_with(&prefixo), "{endereco}");
        assert!(endereco.ends_with(&format!("&body={}", codificar(&corpo))));
        assert!(endereco.len() <= MAX_URL);
    }

    #[test]
    fn codificacao_percentual_cobre_utf8_e_reservados() {
        assert_eq!(codificar("a b&c=d"), "a%20b%26c%3Dd");
        assert_eq!(codificar("ç"), "%C3%A7");
        assert_eq!(codificar("-_.~"), "-_.~");
    }

    #[test]
    fn muitos_eventos_cabem_tirando_os_mais_antigos() {
        let mut d = dados();
        d.eventos = (0..200)
            .map(|i| {
                format!(r#"{{"ts":{i},"evento":"tile_chegou","pagina":{i},"tx":0,"ty":0,"ms":4}}"#)
            })
            .collect();
        let (corpo, endereco) = preparar(&d);
        assert!(endereco.len() <= MAX_URL, "{}", endereco.len());
        assert!(corpo.contains(r#""ts":199"#), "o mais novo tem de ficar");
        assert!(!corpo.contains(r#""ts":0,"#), "o mais antigo sai primeiro");
    }

    #[test]
    fn erro_gigante_ainda_cabe() {
        let mut d = dados();
        d.ultimo_erro = Some("x".repeat(50_000));
        let (_, endereco) = preparar(&d);
        assert!(endereco.len() <= MAX_URL, "{}", endereco.len());
    }
}
