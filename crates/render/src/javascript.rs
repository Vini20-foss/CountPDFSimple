//! Detecção própria de JavaScript num PDF, independente da versão do poppler. Também acha
//! anexos (inclusive os presos a anotações, que o poppler não conta) e mídia (vídeo, som,
//! RichMedia, 3D), pelos mesmos nomes e com os mesmos orçamentos; ver `Conteudo`.
//!
//! `poppler_document_has_javascript` só olha a árvore `/Names/JavaScript` até o poppler 25.03;
//! JavaScript na ação de abertura (`/OpenAction`), em ações de página/anotação (`/AA`, `/A`) ou
//! de campos passa despercebido (EP-CPS-24, R-36). Este detector procura os **nomes** PDF `/JS`
//! e `/JavaScript` — a chave que carrega o código e o tipo de ação — em qualquer lugar:
//!
//! - nos bytes do arquivo, decodificando escapes `#xx` dos nomes (`/J#53` = `/JS`), que é o truque
//!   comum para escapar de buscas ingênuas;
//! - dentro de *object streams* (`/Type/ObjStm` + `/FlateDecode`), onde PDFs 1.5+ guardam o
//!   catálogo e as ações comprimidos. Só esses streams são descomprimidos: o código JavaScript
//!   em si pode estar num stream qualquer, mas a chave `/JS` que aponta para ele mora num
//!   dicionário, e dicionários só existem no corpo do arquivo ou em object streams.
//!
//! O erro é sempre para o lado do aviso: um `/JS` dentro de uma string literal também conta.
//! Falso positivo custa uma faixa de aviso; falso negativo esconde do usuário um documento ativo.
//! O leitor nunca executa JavaScript de qualquer forma — isto só alimenta o aviso.
//!
//! Limites contra entrada hostil (auditoria de 12/12: antes deles, 15 MiB de `stream\n` repetido
//! levavam 130 s): descompressão total limitada a `ORCAMENTO_DESCOMPRIMIDO` (bomba de compressão),
//! no máximo `MAX_OBJSTM` object streams e `MAX_STREAMS` palavras `stream`, e volta de no máximo
//! `JANELA_DICIONARIO` bytes por stream com `ORCAMENTO_VOLTA` bytes no total. **Orçamento esgotado
//! conta como JavaScript**: senão bastaria encher o arquivo de lixo para gastar o orçamento e
//! esconder o object stream com o script depois dele. Documentos criptografados têm os
//! object streams cifrados; aí vale só o que estiver em claro (e o resultado do poppler, que o
//! chamador combina com este).

#![forbid(unsafe_code)]

use miniz_oxide::inflate::decompress_to_vec_zlib_with_limit;

/// Soma máxima de bytes descomprimidos de object streams por documento.
pub const ORCAMENTO_DESCOMPRIMIDO: usize = 64 * 1024 * 1024;
/// Número máximo de object streams examinados.
pub const MAX_OBJSTM: usize = 4096;
/// Número máximo de palavras `stream` examinadas (PDFs reais têm milhares, não milhões).
pub const MAX_STREAMS: usize = 1_000_000;
/// Quanto voltar, no máximo, de `stream` até o início do dicionário.
const JANELA_DICIONARIO: usize = 16 * 1024;
/// Soma máxima de bytes percorridos para trás procurando dicionários.
pub const ORCAMENTO_VOLTA: usize = 64 * 1024 * 1024;

/// Conteúdo ativo encontrado pelos nomes PDF (em claro ou em object streams).
///
/// - `javascript`: `/JS`, `/JavaScript`;
/// - `anexos`: `/EmbeddedFile(s)` e `/FileAttachment` — inclusive o anexo preso a uma anotação,
///   que o `n_attachments` do poppler não conta;
/// - `midia`: `/RichMedia`, `/Movie`, `/Screen`, `/Sound`, `/Rendition`, `/3D`.
///
/// Orçamento esgotado marca só `javascript` (é o aviso mais grave e o comportamento já aceito
/// no R-40); anexos e mídia ficam com o que foi visto até ali.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Conteudo {
    pub javascript: bool,
    pub anexos: bool,
    pub midia: bool,
}

impl Conteudo {
    fn tudo(self) -> bool {
        self.javascript && self.anexos && self.midia
    }

    fn somar(&mut self, outro: Conteudo) {
        self.javascript |= outro.javascript;
        self.anexos |= outro.anexos;
        self.midia |= outro.midia;
    }
}

/// `true` se o PDF contém os nomes `/JS` ou `/JavaScript` em claro ou em object streams.
pub fn contem_javascript(pdf: &[u8]) -> bool {
    examinar(pdf).javascript
}

/// Procura JavaScript, anexos e mídia (ver `Conteudo`), com os orçamentos do módulo.
pub fn examinar(pdf: &[u8]) -> Conteudo {
    let mut achado = nomes_ativos(pdf);
    if achado.tudo() {
        return achado;
    }
    let esgotado = |mut a: Conteudo| {
        a.javascript = true; // orçamento esgotado: avisa (ver doc do módulo)
        a
    };
    let mut orcamento = ORCAMENTO_DESCOMPRIMIDO;
    let mut volta = ORCAMENTO_VOLTA;
    let mut vistos = 0usize;
    let mut streams = 0usize;
    let mut busca = 0usize;
    while let Some(rel) = achar(&pdf[busca..], b"stream") {
        let inicio_palavra = busca + rel;
        busca = inicio_palavra + 6;
        streams += 1;
        if streams > MAX_STREAMS {
            return esgotado(achado);
        }
        // `endstream` também contém "stream": ignora.
        if inicio_palavra >= 3 && &pdf[inicio_palavra - 3..inicio_palavra] == b"end" {
            continue;
        }
        // Depois de `stream` vem CRLF ou LF (tolera CR sozinho, como o poppler).
        let mut dados = inicio_palavra + 6;
        match pdf.get(dados) {
            Some(b'\r') => {
                dados += 1;
                if pdf.get(dados) == Some(&b'\n') {
                    dados += 1;
                }
            }
            Some(b'\n') => dados += 1,
            _ => continue,
        }
        let (dicionario, percorrido) = dicionario_antes(pdf, inicio_palavra);
        volta = match volta.checked_sub(percorrido) {
            Some(v) => v,
            None => return esgotado(achado),
        };
        let Some(dicionario) = dicionario else {
            continue;
        };
        if !eh_objstm_flate(dicionario) {
            continue;
        }
        vistos += 1;
        if vistos > MAX_OBJSTM || orcamento == 0 {
            return esgotado(achado);
        }
        let fim = achar(&pdf[dados..], b"endstream").map_or(pdf.len(), |f| dados + f);
        let comprimido = &pdf[dados..fim];
        let saida = match decompress_to_vec_zlib_with_limit(comprimido, orcamento) {
            Ok(v) => v,
            // Truncado, corrompido ou acima do orçamento: examina o que saiu.
            Err(e) => e.output,
        };
        orcamento = orcamento.saturating_sub(saida.len().max(1));
        achado.somar(nomes_ativos(&saida));
        if achado.tudo() {
            return achado;
        }
        busca = fim;
    }
    achado
}

/// Classifica nomes PDF (após decodificar `#xx`) nas classes de `Conteudo`.
fn nomes_ativos(dados: &[u8]) -> Conteudo {
    let mut achado = Conteudo::default();
    let mut i = 0;
    while let Some(rel) = dados[i..].iter().position(|&b| b == b'/') {
        let inicio = i + rel + 1;
        let mut fim = inicio;
        while fim < dados.len() && regular(dados[fim]) {
            fim += 1;
        }
        // Nomes relevantes são curtos e começam com uma das iniciais abaixo ou com um escape
        // `#`: só esses são decodificados (sem alocar para cada nome do arquivo).
        if fim - inicio <= 32
            && matches!(
                dados.get(inicio),
                Some(b'J' | b'E' | b'F' | b'R' | b'M' | b'S' | b'3' | b'#')
            )
        {
            let bruto = &dados[inicio..fim];
            let decodificado;
            let nome = if bruto.contains(&b'#') {
                decodificado = decodificar_nome(bruto);
                decodificado.as_slice()
            } else {
                bruto
            };
            match nome {
                b"JS" | b"JavaScript" => achado.javascript = true,
                b"EmbeddedFile" | b"EmbeddedFiles" | b"FileAttachment" => achado.anexos = true,
                b"RichMedia" | b"Movie" | b"Screen" | b"Sound" | b"Rendition" | b"3D" => {
                    achado.midia = true;
                }
                _ => {}
            }
            if achado.tudo() {
                return achado;
            }
        }
        i = fim.max(inicio);
    }
    achado
}

/// Caractere regular de PDF: nem espaço em branco nem delimitador (ISO 32000-1, 7.2.2).
fn regular(b: u8) -> bool {
    !matches!(
        b,
        b'\0'
            | b'\t'
            | b'\n'
            | b'\x0c'
            | b'\r'
            | b' '
            | b'('
            | b')'
            | b'<'
            | b'>'
            | b'['
            | b']'
            | b'{'
            | b'}'
            | b'/'
            | b'%'
    )
}

fn decodificar_nome(bruto: &[u8]) -> Vec<u8> {
    let mut nome = Vec::with_capacity(bruto.len());
    let mut i = 0;
    while i < bruto.len() {
        if bruto[i] == b'#'
            && i + 2 < bruto.len()
            && let (Some(a), Some(b)) = (hex(bruto[i + 1]), hex(bruto[i + 2]))
        {
            nome.push((a << 4) | b);
            i += 3;
            continue;
        }
        nome.push(bruto[i]);
        i += 1;
    }
    nome
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// O dicionário que precede a palavra `stream`: do `<<` que casa com o último `>>` antes dela.
/// Devolve também quantos bytes foram percorridos (para o orçamento). Volta no máximo
/// `JANELA_DICIONARIO` bytes (dicionários de stream são pequenos).
fn dicionario_antes(pdf: &[u8], palavra: usize) -> (Option<&[u8]>, usize) {
    let janela_ini = palavra.saturating_sub(JANELA_DICIONARIO);
    let janela = &pdf[janela_ini..palavra];
    let Some(p) = rachar(janela, b">>") else {
        return (None, janela.len());
    };
    let fim = p + 2;
    let mut profundidade = 0i32;
    let mut j = fim;
    while j >= 2 {
        match &janela[j - 2..j] {
            b">>" => {
                profundidade += 1;
                j -= 2;
            }
            b"<<" => {
                profundidade -= 1;
                j -= 2;
                if profundidade == 0 {
                    return (Some(&janela[j..fim]), janela.len() - j);
                }
            }
            _ => j -= 1,
        }
    }
    (None, janela.len())
}

/// Dicionário de stream com `/Type /ObjStm` e filtro único `/FlateDecode` (nomes decodificados).
fn eh_objstm_flate(dicionario: &[u8]) -> bool {
    let nomes = nomes(dicionario);
    let tipo_objstm = nomes
        .windows(2)
        .any(|par| par[0] == b"Type" && par[1] == b"ObjStm");
    let flate = nomes.iter().any(|n| n == b"FlateDecode" || n == b"Fl");
    tipo_objstm && flate
}

fn nomes(dados: &[u8]) -> Vec<Vec<u8>> {
    let mut lista = Vec::new();
    let mut i = 0;
    while let Some(rel) = dados[i..].iter().position(|&b| b == b'/') {
        let inicio = i + rel + 1;
        let mut fim = inicio;
        while fim < dados.len() && regular(dados[fim]) {
            fim += 1;
        }
        lista.push(decodificar_nome(&dados[inicio..fim]));
        i = fim.max(inicio);
    }
    lista
}

fn achar(dados: &[u8], agulha: &[u8]) -> Option<usize> {
    dados.windows(agulha.len()).position(|w| w == agulha)
}

fn rachar(dados: &[u8], agulha: &[u8]) -> Option<usize> {
    dados.windows(agulha.len()).rposition(|w| w == agulha)
}

#[cfg(test)]
mod tests {
    use super::*;
    use miniz_oxide::deflate::compress_to_vec_zlib;

    const CABECALHO: &[u8] = b"%PDF-1.7\n";

    fn pdf(corpo: &[u8]) -> Vec<u8> {
        [CABECALHO, corpo, b"\ntrailer<</Root 1 0 R>>\n%%EOF\n"].concat()
    }

    /// PDF 1.5 com o catálogo (e a ação) dentro de um object stream comprimido.
    fn pdf_objstm(objeto: &[u8], tipo: &[u8], filtro: &[u8]) -> Vec<u8> {
        let comprimido = compress_to_vec_zlib(objeto, 6);
        let mut v = CABECALHO.to_vec();
        v.extend_from_slice(b"5 0 obj\n<</Type");
        v.extend_from_slice(tipo);
        v.extend_from_slice(b"/N 1/First 4/Filter");
        v.extend_from_slice(filtro);
        v.extend_from_slice(format!("/Length {}>>\nstream\r\n", comprimido.len()).as_bytes());
        v.extend_from_slice(&comprimido);
        v.extend_from_slice(b"\r\nendstream\nendobj\n%%EOF\n");
        v
    }

    #[test]
    fn open_action_em_claro() {
        let doc =
            pdf(b"1 0 obj<</Type/Catalog/OpenAction<</S/JavaScript/JS(app.alert\\(1\\))>>>>endobj");
        assert!(contem_javascript(&doc));
    }

    #[test]
    fn nome_com_escape_hex_nao_escapa() {
        // /J#53 = /JS; /J#61vaScript = /JavaScript.
        assert!(contem_javascript(&pdf(
            b"1 0 obj<</OpenAction<</S/Launch/J#53 3 0 R>>>>endobj"
        )));
        assert!(contem_javascript(&pdf(
            b"1 0 obj<</OpenAction<</S/J#61vaScript>>>>endobj"
        )));
    }

    #[test]
    fn javascript_dentro_de_object_stream_comprimido() {
        let objeto = b"1 0 <</Type/Catalog/OpenAction<</S/JavaScript/JS 9 0 R>>>>";
        assert!(contem_javascript(&pdf_objstm(
            objeto,
            b"/ObjStm",
            b"/FlateDecode"
        )));
        // Nome do tipo e do filtro com escape hex também contam.
        assert!(contem_javascript(&pdf_objstm(
            objeto,
            b"/Obj#53tm",
            b"/Flate#44ecode"
        )));
    }

    #[test]
    fn documento_sem_javascript() {
        let limpo = pdf(
            b"1 0 obj<</Type/Catalog/Pages 2 0 R/OpenAction[3 0 R/Fit]>>endobj\n\
            2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n\
            3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]>>endobj",
        );
        assert!(!contem_javascript(&limpo));
        // Nomes parecidos não contam: /JSX, /JavaScriptX, /XJS.
        assert!(!contem_javascript(&pdf(
            b"1 0 obj<</JSX 1/JavaScriptX 2/XJS 3>>endobj"
        )));
        let objeto = b"1 0 <</Type/Catalog/Pages 2 0 R>>";
        assert!(!contem_javascript(&pdf_objstm(
            objeto,
            b"/ObjStm",
            b"/FlateDecode"
        )));
    }

    #[test]
    fn stream_que_nao_e_objstm_nao_e_descomprimido() {
        // Um content stream com "/JS" no texto comprimido não é dicionário: não conta.
        let objeto = b"BT /JS 12 Tf (x) Tj ET";
        assert!(!contem_javascript(&pdf_objstm(
            objeto,
            b"/XObject",
            b"/FlateDecode"
        )));
    }

    #[test]
    fn bomba_de_compressao_esgota_o_orcamento_e_avisa() {
        // 80 MiB de zeros comprimem para ~80 KiB; a descompressão para no orçamento (64 MiB), e
        // orçamento esgotado conta como JavaScript: senão a bomba esconderia o object stream
        // com o script que viesse depois dela.
        let zeros = vec![0u8; 80 * 1024 * 1024];
        let mut doc = pdf_objstm(&zeros, b"/ObjStm", b"/FlateDecode");
        let objeto = b"1 0 <</Type/Catalog/OpenAction<</S/JavaScript/JS 9 0 R>>>>";
        doc.extend_from_slice(&pdf_objstm(objeto, b"/ObjStm", b"/FlateDecode"));
        assert!(contem_javascript(&doc));
    }

    #[test]
    fn lixo_que_esgota_a_volta_avisa_em_vez_de_travar() {
        // Antes do orçamento: 15 MiB disto levavam 130 s. Agora para no orçamento e avisa.
        let lixo = b"stream\n".repeat(16 * 1024 * 1024 / 7);
        assert!(contem_javascript(&lixo));
        let muitas = b"<<>>stream\n".repeat(MAX_STREAMS + 1);
        assert!(contem_javascript(&muitas));
    }

    #[test]
    fn pdf_comum_com_muitos_streams_nao_dispara_o_orcamento() {
        // 20 mil content streams com dicionário logo antes: custo baixo, sem aviso.
        let mut doc = CABECALHO.to_vec();
        for i in 0..20_000 {
            doc.extend_from_slice(
                format!(
                    "{i} 0 obj<</Length 8/Filter/FlateDecode>>stream\nxxxxxxxx\nendstream endobj\n"
                )
                .as_bytes(),
            );
        }
        assert!(!contem_javascript(&doc));
    }

    #[test]
    fn mutacoes_aleatorias_nao_entram_em_panico() {
        // Gerador congruente determinístico: reproduzível, sem dependência nova.
        let mut estado: u64 = 0x2545_f491_4f6c_dd1d;
        let mut proximo = move || {
            estado = estado
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (estado >> 33) as usize
        };
        let objeto = b"1 0 <</Type/Catalog/OpenAction<</S/JavaScript/JS 9 0 R>>>>";
        let sementes = [
            pdf(b"1 0 obj<</OpenAction<</S/JavaScript/J#53(x)>>>>endobj"),
            pdf_objstm(objeto, b"/ObjStm", b"/FlateDecode"),
        ];
        for semente in &sementes {
            for _ in 0..3000 {
                let mut v = semente.clone();
                for _ in 0..1 + proximo() % 8 {
                    let i = proximo() % v.len();
                    match proximo() % 3 {
                        0 => v[i] = proximo() as u8,
                        1 => {
                            v.remove(i);
                        }
                        _ => v.insert(i, *b"/#<>stream\n".get(proximo() % 12).unwrap_or(&b'/')),
                    }
                }
                let _ = contem_javascript(&v);
            }
        }
    }

    #[test]
    fn anexos_e_midia_em_claro_e_em_object_stream() {
        let anexo_lista =
            pdf(b"1 0 obj<</Names<</EmbeddedFiles<</Names[(a.cmd) 2 0 R]>>>>>>endobj");
        let anexo_anotacao = pdf(b"5 0 obj<</Type/Annot/Subtype/FileAttachment/FS 6 0 R>>endobj");
        let anexo_escondido = pdf(b"5 0 obj<</Subtype/File#41ttachment>>endobj");
        for doc in [&anexo_lista, &anexo_anotacao, &anexo_escondido] {
            let c = examinar(doc);
            assert!(c.anexos && !c.midia && !c.javascript, "{c:?}");
        }
        for nome in ["RichMedia", "Movie", "Screen", "Sound", "Rendition", "3D"] {
            let doc = pdf(format!("5 0 obj<</Subtype/{nome}>>endobj").as_bytes());
            let c = examinar(&doc);
            assert!(c.midia && !c.anexos, "{nome}: {c:?}");
        }
        let objeto = b"5 0 <</Type/Annot/Subtype/Screen/A<</S/Rendition>>>>";
        let c = examinar(&pdf_objstm(objeto, b"/ObjStm", b"/FlateDecode"));
        assert!(c.midia, "{c:?}");
    }

    #[test]
    fn nomes_parecidos_nao_contam_como_anexo_nem_midia() {
        let doc = pdf(
            b"1 0 obj<</Type/Catalog/Pages 2 0 R/Font/F1/Filter/FlateDecode/Subtype/Image\
              /EmbeddedFileX 1/MovieClip 2/Screens 3/S/Sounds/RichMediaX/3DX>>endobj",
        );
        assert_eq!(examinar(&doc), Conteudo::default());
    }

    #[test]
    fn tudo_junto_e_achado_mesmo_em_object_streams_diferentes() {
        let mut doc = pdf_objstm(b"1 0 <</S/JavaScript>>", b"/ObjStm", b"/FlateDecode");
        doc.extend_from_slice(&pdf_objstm(
            b"2 0 <</EF<<>>/Type/EmbeddedFile>>",
            b"/ObjStm",
            b"/FlateDecode",
        ));
        doc.extend_from_slice(&pdf_objstm(
            b"3 0 <</Subtype/RichMedia>>",
            b"/ObjStm",
            b"/FlateDecode",
        ));
        assert_eq!(
            examinar(&doc),
            Conteudo {
                javascript: true,
                anexos: true,
                midia: true
            }
        );
    }

    #[test]
    fn entrada_corrompida_nao_entra_em_panico() {
        for doc in [
            &b""[..],
            b"/",
            b"/#",
            b"/#4",
            b"stream",
            b">>stream\n",
            b"<<>>stream\r",
            b"<</Type/ObjStm/Filter/FlateDecode>>stream\nlixo",
            b"<</Type/ObjStm/Filter/FlateDecode>>stream\n\x78\x9c\xff\xff",
            b"endstream stream endstream",
        ] {
            let _ = contem_javascript(doc);
        }
    }
}
