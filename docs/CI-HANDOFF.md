<!-- @v 1.0 · 2026-12-11 -->
<!-- @C 1.0 · 2026-12-11: passagem para montar CI (GitHub Actions) e empacotamento -->
# Passagem: CI no GitHub Actions e empacotamento

Documento para quem vai continuar o projeto no GitHub (por exemplo, Claude no claude.ai). Ler antes
de tudo: `README.md`, `docs/manual/src/desenvolvimento/arquitetura.md`, `docs/opencode/radar.md` (R-35) e
`docs/opencode/error_patterns.md`. O código veio de `git archive` do commit indicado no nome do zip
(sem histórico).

## Objetivo

Validar em **execução real** o que até agora só foi provado por compilação e simulação (radar R-35), e
preparar pacotes:

1. Userland Debian 13 (GTK 4.18, libadwaita 1.7, poppler 25.03).
2. Kernel com Landlock ABI antiga (Ubuntu 24.04 ≈ ABI 4–6): o renderizador pede só os direitos que a ABI
   conhece (`direitos_fs`, EP-CPS-19) — falta ver um kernel antigo real aceitar.
3. aarch64 real: filtro seccomp com números da libc ARM (EP-CPS-20); a libc ARM pode chamar syscalls fora
   da lista (viram `EPERM` e podem degradar o render em silêncio — EP-CPS-03).
4. Flatpak: descobrir se Landlock + seccomp do renderizador funcionam dentro do sandbox do Flatpak (bwrap +
   seccomp do Flatpak). Se funcionarem, **não** é preciso variante menos segura.
5. Pacotes `.deb` e Arch (PKGBUILD).

## Regras (não negociáveis)

- Repositório **privado**. Sem segredos no CI; `permissions: contents: read`; ações fixadas por SHA.
- **Nunca** afrouxar o confinamento para o CI passar (allowlist do seccomp, regras do Landlock, falha
  fechada). Teste de confinamento que falha é **achado**: registrar em `docs/opencode/radar.md` /
  `error_patterns.md` e investigar a causa.
- Sem `continue-on-error` em testes de segurança. Sem `|| true` em sondas.
- Uma mudança coerente por commit, com o porquê.
- Ao mexer na allowlist do seccomp: comparar o bitmap renderizado sob confinamento antes/depois
  (mesma máquina), não só "não crashou".

## Tarefa 1 (necessária para qualquer pacote): onde a GUI procura o renderizador

`crates/gui/src/main.rs`, `candidatos_renderizador`: hoje procura ao lado do `cps`, em
`~/.local/libexec/countpdfsimple/` e em `/usr/local/libexec/countpdfsimple/`. Pacote Debian/Arch instala
em `/usr/libexec/countpdfsimple/` e Flatpak em `/app/libexec/countpdfsimple/` — **não seriam achados**.
Sugestão: caminho de libexec definido na compilação (`option_env!("CPS_LIBEXECDIR")`) como candidato
fixo, mantendo os atuais; atualizar o teste `candidatos_do_renderizador_em_ordem`.

## Matriz sugerida

| Job | Executor | O que prova |
|---|---|---|
| ubuntu-x86 | `ubuntu-24.04` nativo | kernel com Landlock antigo; GTK/libadwaita do Ubuntu 24.04 (de memória ≈ 4.14/1.5, a conferir) perto dos mínimos 4.12/1.5 |
| ubuntu-arm | `ubuntu-24.04-arm` nativo | aarch64 real (seccomp/Landlock no kernel ARM) |
| debian13 | container `debian:trixie` no ubuntu-24.04 | userland Debian 13; kernel é o do executor |
| arch | container `archlinux:latest` | bibliotecas mais novas; base do PKGBUILD |
| flatpak | flatpak-builder (runtime GNOME) | confinamento dentro do Flatpak (exploratório) |

Hipóteses a confirmar (não verificadas aqui):
- Executores ARM podem não estar disponíveis/gratuitos em repositório privado.
- O seccomp padrão do Docker pode bloquear `landlock_*`/`seccomp` dentro do container; nesse caso
  `options: --security-opt seccomp=unconfined` no container (isso só remove o filtro **externo** do
  Docker; o filtro do próprio renderizador continua). Registrar qual foi o caso.
- Flatpak-builder em CI costuma exigir container `--privileged`.

## Dependências

- Debian/Ubuntu: `build-essential pkg-config libgtk-4-dev libadwaita-1-dev libpoppler-glib-dev
  libcairo2-dev librsvg2-bin desktop-file-utils` + Rust por rustup (o `rustc` do Debian 13 é 1.85; o
  projeto pede ≥ 1.99; trixie-backports tem 1.99).
- Arch: `base-devel gtk4 libadwaita poppler-glib cairo librsvg rustup`.
- Ferramentas de portão: `cargo-audit`, `cargo-deny` (o `make check` chama os dois; precisam de rede).

## Passos de cada job (Linux)

```bash
uname -r; cat /sys/kernel/security/lsm            # registrar kernel e LSMs
make fmt clippy test no-poppler                   # portões básicos
cargo test -p render --test sonda -- --nocapture  # sondas de fuga (sempre)
cargo test -p confinamento -- --nocapture         # inclui ABIs 4..9 simuladas e teste dourado x86_64
make install DESTDIR=$PWD/destdir PREFIX=/usr     # instalação de teste, conferir arquivos
```

Registrar a ABI do Landlock do executor (o teste `caminhos_de_abi_antiga_confinam_neste_kernel` só
exercita ABIs ≤ a do kernel). Os testes da GUI não precisam de display.

## Fatos já estabelecidos (não refazer)

- Landlock não controla `chmod`/`chown`/`utime`/`xattr`; o seccomp os nega (EP-CPS-17).
- `qemu-aarch64` (modo usuário) **não** valida o seccomp de ARM (EP-CPS-21) — use executor ARM real.
- Ícones: PNG 16..512 + SVG em hicolor (spec freedesktop §7). No pacote, **não** incluir o
  `icon-theme.cache` que o `make install` gera; quem atualiza é o gerenciador de pacotes (EP-CPS-23).
- O PDF nunca deve ir ao CUPS na impressão futura (filtros interpretariam o arquivo fora do
  confinamento) — `docs/manual/src/apendices/processo.md` §8.

## Saída esperada

- `.github/workflows/ci.yml` com a matriz acima, verde ou com falhas **explicadas**.
- Relatório curto em `docs/opencode/` com, por job: kernel, ABI do Landlock, resultado das sondas e o
  que divergiu. Atualizar R-35 no radar.
- Depois: `packaging/debian/` e `packaging/arch/PKGBUILD`; Flatpak só após o resultado do job exploratório.
