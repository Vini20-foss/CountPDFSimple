# Fuzz e ferramentas de análise

## Ferramentas

| Ferramenta | Para quê | Como |
|---|---|---|
| `cargo-audit` | vulnerabilidades conhecidas (RustSec) | `make audit` |
| `cargo-deny` | licenças, origens, versões retiradas | `make deny` |
| `cargo-geiger` | inventário de `unsafe` (informativo, não é portão) | `make unsafe-audit` |
| `cargo-mutants` | testes que realmente detectam bugs | `make mutants` |
| `cargo-fuzz` (libFuzzer) | pânico e crash com entrada hostil | `make fuzz` |
| `miri` (nightly) | comportamento indefinido no código sem FFI | `make miri` |

`make security` roda `audit` e `deny`. O `cargo-geiger` sai com código 2 quando encontra `unsafe`,
o que é esperado aqui (libc, syscalls, FFI); o alvo do Makefile trata isso.

## Fuzz

Alvos em `fuzz/fuzz_targets/`:

| Alvo | Entrada |
|---|---|
| `decodificador` | bytes arbitrários no decodificador do protocolo |
| `javascript` | bytes arbitrários no detector de JavaScript |
| `renderizador` | PDFs arbitrários no renderizador; precisa do poppler: `--features poppler`, só no Linux |

```bash
cargo +nightly fuzz run -s none decodificador -- -max_total_time=600
```

Resultados até agora: decodificador com 134 milhões de execuções e renderizador com 833 mil, sem
crash. Essa campanha roda com `-s none` (sem sanitizer), porque o AddressSanitizer não iniciou no
kernel da máquina de desenvolvimento. Ela pega pânico, SIGSEGV e travamento, mas não corrupção
silenciosa de memória. Onde o sanitizer inicia, troque por `-s address`: rodadas curtas dos três alvos
passaram. O poppler vem compilado pela distribuição, sem instrumentação: a cobertura e o sanitizer
enxergam o código Rust e as chamadas ao poppler, não o interior dele.

PDFs com senha, corrompidos, contra o renderizador de verdade (confinado, no Linux):

```bash
CPS_MUTACOES_S=60 cargo test -p render --release --test protocolo -- --ignored --nocapture mutacoes
```

## AddressSanitizer e Valgrind (Linux)

O renderizador exporta o próprio `free`, que zera a senha, e o ASan também define o dele. A opção
`--cfg cps_asan` deixa o nosso de fora:

```bash
RUSTFLAGS="-Zsanitizer=address --cfg cps_asan" cargo +nightly test --target x86_64-unknown-linux-gnu -p protocolo -p transporte -p render --lib --bins
```

O Valgrind examina o nosso `free`, desde que não o substitua. Passe a ele
`--soname-synonyms=somalloc=nouserintercepts` e o executável de testes do `cps-render`.

O `cargo-mutants` pula funções `unsafe` e não segue `cfg_attr(path)`: não vê `liberacao_linux.rs`.

## Executor de testes pesados

`scripts/pesado.sh` roda campanhas longas (fuzz, mutação, corpus grande) com tetos de memória, CPU,
processos e E/S via cgroup do systemd, um comando por vez e com os temporários fora do disco do
sistema.

```bash
scripts/pesado.sh cargo +nightly fuzz run -s none decodificador -- -max_total_time=600
```

| Variável | Ajusta |
|---|---|
| `CPS_MEM`, `CPS_CPU`, `CPS_JOBS` | memória, CPU e paralelismo |
| `CPS_IO_WRITE_MB`, `CPS_IO_READ_MB`, `CPS_IO_*_IOPS`, `CPS_IO_DEV` | teto de E/S |
| `CPS_TMPDIR`, `CPS_LIVRE_GB` | diretório temporário e espaço livre exigido |
| `CPS_NET=1` | libera a rede (o padrão é sem rede) |

> O script foi feito para a máquina do autor: o `TMPDIR` padrão aponta para um disco específico e
> o teto de E/S exige o controlador `io` delegado ao `user@.service`. Ajuste as variáveis antes de
> usar em outra máquina.
