# Compilar e testar

## Preparar o ambiente

Instale as dependências do [capítulo de instalação](../usuario/instalacao.md) e o Rust 1.99:

```bash
rustup toolchain install 1.99 -c clippy,rustfmt
```

## Organização do código

| Crate | Papel | Observação |
|---|---|---|
| `protocolo` | mensagens, tetos, (de)serialização | puro, `forbid(unsafe_code)`, sem GUI nem poppler |
| `transporte` | socketpair, `SCM_RIGHTS`, memfd selado | FFI de sockets e memfd |
| `confinamento` | Landlock, seccomp, higiene, rlimits | revisado para x86_64 e aarch64 |
| `render` | binário `cps-render`: poppler + cairo + servidor | testes de integração em `tests/` |
| `telemetria` | registro local de eventos | `forbid(unsafe_code)` |
| `gui` | binário `cps`: GTK 4/libadwaita | não pode linkar poppler |

## Compilar

```bash
cargo build              # depuração
cargo build --release    # otimizado
./target/release/cps documento.pdf
```

## Portões de qualidade

Todo commit precisa passar por estes portões, os mesmos que o CI executa:

| Comando | Verifica |
|---|---|
| `make fmt` | formatação (`cargo fmt --check`) |
| `make clippy` | lints, com avisos tratados como erro |
| `make test` | todos os testes |
| `make no-poppler` | o `cps` não linka poppler |
| `make audit` | vulnerabilidades conhecidas nas dependências (RustSec) |
| `make deny` | licenças, origens e versões retiradas das dependências |

`make check` roda todos. `audit` e `deny` precisam de rede e dos binários `cargo-audit` e
`cargo-deny` (`cargo install --locked cargo-audit cargo-deny`).

## Testes de segurança

```bash
cargo test -p render --test sonda -- --nocapture       # sondas de fuga
cargo test -p confinamento -- --nocapture              # ABIs do Landlock e filtro seccomp
cargo test -p render --test comparacao -- --nocapture  # bitmap confinado x livre
```

| Suíte | O que prova |
|---|---|
| `render/tests/sonda.rs` | o que o confinamento bloqueia (veja [Modelo de segurança](../seguranca/modelo.md)) |
| `render/tests/comparacao.rs` | que o confinamento **não** degrada o render (fontes, rasterização) |
| `render/tests/protocolo.rs` | protocolo ponta a ponta, selos dos memfd, detecção de conteúdo ativo |
| `render/tests/corpus.rs` | PDFs malformados não derrubam o processo por sinal nem travam |
| `confinamento` (unitários) | direitos por ABI (4 a 9), conjunto de syscalls, valores de referência por arquitetura |

O teste `caminhos_de_abi_antiga_confinam_neste_kernel` exercita só as ABIs menores ou iguais à do
kernel em que roda.

## Regras ao mexer no confinamento

- **Nunca** afrouxe a allowlist do seccomp, as regras do Landlock ou a falha fechada para um teste
  passar. Um teste de confinamento que falha é um **achado**: registre e investigue.
- Ao alterar a allowlist do seccomp, compare o bitmap renderizado sob confinamento antes e depois,
  na mesma máquina. "Não travou" não basta.
- Constantes que dependem de arquitetura precisam de valor de referência por arquitetura, e só um
  executor nativo prova o caminho (emulação com `qemu-user` não aplica o seccomp de outra
  arquitetura).

## Capturas de tela da documentação

```bash
scripts/capturas.sh
```

Gera `docs/manual/src/imagens/leitor.png` e `busca.png` com o leitor real, num X virtual (`Xvfb`),
a partir de um PDF de exemplo. Requer `xvfb`, `xdotool`, `imagemagick` e `python3-gi`.
