#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    // Detector próprio de JavaScript: varredura de nomes + inflate de object streams com
    // orçamento. Procura pânico, laço infinito e consumo de memória acima do orçamento.
    let _ = render::javascript::contem_javascript(data);
});
