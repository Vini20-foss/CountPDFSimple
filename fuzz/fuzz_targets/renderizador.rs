#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    // Parser + rasterização do poppler em processo; limite de tamanho dentro da função.
    render::fuzz_render(data);
});
