#![no_main]
use libfuzzer_sys::fuzz_target;

// O arquivo direto, não o crate `render`: ele puxaria o poppler, que não existe para o MSVC.
#[allow(dead_code)]
#[path = "../../crates/render/src/javascript.rs"]
mod javascript;

fuzz_target!(|data: &[u8]| {
    // Detector próprio de JavaScript: varredura de nomes + inflate de object streams com
    // orçamento. Procura pânico, laço infinito e consumo de memória acima do orçamento.
    let _ = javascript::examinar(data);
});
