//! Mede o tempo do detector de JavaScript em entradas adversariais (auditoria, camada 7).
//! Uso: cargo run --release -p render --example js_estresse [MiB]   (padrão 16)
use std::time::Instant;

fn medir(nome: &str, dados: &[u8]) {
    let t = Instant::now();
    let r = render::javascript::contem_javascript(dados);
    println!(
        "{nome:<40} {:>6} MiB  {:>8.2?}  js={r}",
        dados.len() >> 20,
        t.elapsed()
    );
}

fn main() {
    let mib: usize = std::env::args()
        .nth(1)
        .and_then(|a| a.parse().ok())
        .unwrap_or(16);
    let n = mib << 20;
    medir("'stream\\n' repetido", &b"stream\n".repeat(n / 7));
    medir("'<<' + 'stream\\n' repetido", &b"<<stream\n".repeat(n / 9));
    medir("'/a' repetido (nomes curtos)", &b"/a".repeat(n / 2));
    medir("'/J' repetido", &b"/J".repeat(n / 2));
    medir("'/#4A#53x' repetido (escapes)", &b"/#4A#53x ".repeat(n / 9));
    medir("zeros", &vec![0u8; n]);
    let objstm = b"1 0 obj<</Type/ObjStm/Filter/FlateDecode>>stream\nxx\nendstream\n";
    medir("ObjStm mínimo repetido", &objstm.repeat(n / objstm.len()));
    // Volta longa: 16 KiB de `>` antes de cada `stream` (gasta a janela inteira a cada vez).
    let mut volta = b"<<".to_vec();
    volta.extend(std::iter::repeat_n(b'>', 16 * 1024));
    volta.extend_from_slice(b"stream\n");
    medir(
        "'>' x 16 KiB + 'stream' repetido",
        &volta.repeat(n / volta.len()),
    );
    // Dicionário de ObjStm válido seguido de dados que não são zlib.
    let lixo = b"<</Type/ObjStm/Filter/FlateDecode>>stream\n\xff\xfe garbage\nendstream\n";
    medir(
        "ObjStm com dados inválidos repetido",
        &lixo.repeat(n / lixo.len()),
    );
}
