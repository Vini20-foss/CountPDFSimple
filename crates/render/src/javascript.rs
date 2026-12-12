//! Detecção própria de JavaScript num PDF, independente da versão do poppler.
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
//! Limites contra entrada hostil: descompressão total limitada a `ORCAMENTO_DESCOMPRIMIDO`
//! (bomba de compressão) e no máximo `MAX_OBJSTM` streams. Documentos criptografados têm os
//! object streams cifrados; aí vale só o que estiver em claro (e o resultado do poppler, que o
//! chamador combina com este).

use miniz_oxide::inflate::decompress_to_vec_zlib_with_limit;

/// Soma máxima de bytes descomprimidos de object streams por documento.
pub const ORCAMENTO_DESCOMPRIMIDO: usize = 64 * 1024 * 1024;
/// Número máximo de object streams examinados.
pub const MAX_OBJSTM: usize = 4096;

/// `true` se o PDF contém os nomes `/JS` ou `/JavaScript` em claro ou em object streams.
pub fn contem_javascript(pdf: &[u8]) -> bool {
    if tem_nome_js(pdf) {
        return true;
    }
    let mut orcamento = ORCAMENTO_DESCOMPRIMIDO;
    let mut vistos = 0usize;
    let mut busca = 0usize;
    while let Some(rel) = achar(&pdf[busca..], b"stream") {
        let inicio_palavra = busca + rel;
        busca = inicio_palavra + 6;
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
        let Some(dicionario) = dicionario_antes(pdf, inicio_palavra) else {
            continue;
        };
        if !eh_objstm_flate(dicionario) {
            continue;
        }
        vistos += 1;
        if vistos > MAX_OBJSTM || orcamento == 0 {
            break;
        }
        let fim = achar(&pdf[dados..], b"endstream").map_or(pdf.len(), |f| dados + f);
        let comprimido = &pdf[dados..fim];
        let saida = match decompress_to_vec_zlib_with_limit(comprimido, orcamento) {
            Ok(v) => v,
            // Truncado, corrompido ou acima do orçamento: examina o que saiu.
            Err(e) => e.output,
        };
        orcamento = orcamento.saturating_sub(saida.len().max(1));
        if tem_nome_js(&saida) {
            return true;
        }
        busca = fim;
    }
    false
}

/// Procura nomes PDF iguais a `JS` ou `JavaScript` (após decodificar `#xx`).
fn tem_nome_js(dados: &[u8]) -> bool {
    let mut i = 0;
    while let Some(rel) = dados[i..].iter().position(|&b| b == b'/') {
        let inicio = i + rel + 1;
        let mut fim = inicio;
        while fim < dados.len() && regular(dados[fim]) {
            fim += 1;
        }
        // Nomes relevantes são curtos; não decodifica nomes gigantes à toa.
        if fim - inicio <= 32 {
            let nome = decodificar_nome(&dados[inicio..fim]);
            if nome == b"JS" || nome == b"JavaScript" {
                return true;
            }
        }
        i = fim.max(inicio);
    }
    false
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
/// Volta no máximo 64 KiB (dicionários de stream são pequenos).
fn dicionario_antes(pdf: &[u8], palavra: usize) -> Option<&[u8]> {
    let janela_ini = palavra.saturating_sub(64 * 1024);
    let janela = &pdf[janela_ini..palavra];
    let fim = rachar(janela, b">>")? + 2;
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
                    return Some(&janela[j..fim]);
                }
            }
            _ => j -= 1,
        }
    }
    None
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
    fn bomba_de_compressao_respeita_o_orcamento() {
        // 80 MiB de zeros comprimem para ~80 KiB; a descompressão para no orçamento (64 MiB).
        let zeros = vec![0u8; 80 * 1024 * 1024];
        let doc = pdf_objstm(&zeros, b"/ObjStm", b"/FlateDecode");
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
