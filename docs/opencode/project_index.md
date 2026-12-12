<!-- @v:0.4 @h:cps1 @t:project_index @s:ativo @c:docs/opencode/project_index.md fixes: - deps: docs/opencode/contracts.md -->
# project_index — CountPDFSimple

| Caminho | Domínio | Estado | Depende de |
|---|---|---|---|
| `crates/protocolo` | mensagens, limites, (de)serialização | 23 testes + proptest; mutação 157/157 | serde, postcard |
| `crates/transporte` | socketpair, SCM_RIGHTS, memfd selado | 19 testes; fds extras/`MSG_CTRUNC`; selos antes do tamanho | libc |
| `crates/confinamento` | Landlock, seccomp, rlimits, higiene | x86_64 + aarch64 (clippy); ABI 4–9 simuladas; 12 testes; 9 sondas (com `chmod`) | libc |
| `crates/render` | `cps-render`, servidor, corpus, sonda | servidor + corpus 8/8 + fuzz 833 mil | protocolo, poppler-rs 0.26, cairo-rs 0.22 |
| `crates/gui` | binário `cps` | tier A: leitura, busca, seleção, instância única | protocolo, gtk4 0.11, libadwaita 0.9 |
| `fuzz/` | alvos libFuzzer (decodificador, renderizador) | ativo via `scripts/pesado.sh` | cargo-fuzz |
| `scripts/pesado.sh` | executor de campanhas pesadas (cgroup + SSD separado) | validado | systemd-run |
| `docs/opencode` | estado, contratos, radar, dossiê de auditoria, UX | ativo | — |
| `Makefile` | portões `check`, `security`, `miri`, `fuzz`, instalação | ativo | — |

Convenções: Rust stable 1.100.1 (mínimo 1.99), edition 2024, GPL-3.0-or-later, `Cargo.lock` versionado.
Alvos: x86_64 e aarch64 Linux; GTK ≥ 4.12, libadwaita ≥ 1.5; Landlock ABI ≥ 4.
Proibido: dependência de poppler no crate `gui` (portão `make no-poppler`).
Campanha pesada (fuzz, mutação) só via `scripts/pesado.sh`, com TMPDIR no disco separado.
