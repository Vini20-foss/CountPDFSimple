#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    // Fronteira de confiança: qualquer byte deve virar Ok/Err, nunca pânico.
    let _ = protocolo::decodificar_pedido(data);
    let _ = protocolo::decodificar_resposta(data);
});
