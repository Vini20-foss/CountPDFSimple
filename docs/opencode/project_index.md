<!-- @v:0.5 @h:cps1 @t:project_index @s:ativo @c:docs/opencode/project_index.md fixes: - deps: docs/opencode/contracts.md, Cargo.toml -->
# project_index — CountPDFSimple

Estado após o porte do branch `79ecde8` (19/12/2026); Linux é a plataforma principal de teste,
Windows preservado sem alteração de código.

| Caminho | Domínio | Estado | Depende de |
|---|---|---|---|
| `crates/protocolo` | mensagens, limites, (de)serialização; `Aberto.midia` | 25 testes + proptest; mutação 157/157 (antes do `midia`) | serde, postcard, proptest (dev) |
| `crates/transporte` | socketpair, SCM_RIGHTS, memfd selado (Linux); pipes/handles/seções (Windows) | 19 testes Linux + 19 Windows | libc (Linux), windows-sys (Windows) |
| `crates/confinamento` | Landlock/seccomp/higiene (Linux); AppContainer LPAC/job/instalação (Windows) | 12 testes Linux + 4 Windows + 3 instalação | libc / windows-sys |
| `crates/render` | `cps-render`, detector JS/anexos/mídia, servidor, corpus, sondas | 50 testes Linux (unidades + cli/comparacao/corpus/protocolo/sonda 5/5); fuzz 833 mil; novos: `comparacao`, `javascript`, `hostil_windows` (0 no Linux) | protocolo, poppler-rs 0.26, cairo-rs 0.22, miniz_oxide |
| `crates/telemetria` | eventos/latências locais, filtro do relato | 14 testes; `%LOCALAPPDATA%` no Windows | serde, serde_json |
| `crates/voz` | voz interna Linux (`cps-voz`, eSpeak NG confinado), pacotes `.cpsvoz`, protocolo próprio | 36 testes de unidade; `cps_voz` exige feature `motor` (0 no teste padrão); formato e manifesto SHA-384 | sha2, transporte, confinamento (Linux) |
| `crates/gui` | `cps`: canal de páginas, busca/seleção, temas/visão, impressão, apresentação, voz, i18n (9 idiomas), Pix, relato, dicas, HiDPI/Wayland, Windows | 112 testes; `build.rs` (ícone/VERSIONINFO no Windows) | gtk4 0.11, libadwaita 0.9, protocolo, transporte, telemetria; Windows: confinamento, windows-sys; Linux: libc, voz |
| `fuzz/` | alvos libFuzzer (decodificador, renderizador, javascript) | ativo via `scripts/pesado.sh` | cargo-fuzz |
| `scripts/` | `pesado.sh`, `empacotar.sh`, pacote/Arch/Flatpak, Wayland, voz, doação, Windows (PowerShell/Inno) | `testar-arch.sh`, `conferir-instalado.sh` e `conferir-flatpak.sh` rodam no CI; Windows na VM | bash/python/pwsh |
| `empacotamento/` | PKGBUILD Arch, manifesto Flatpak | Arch: `testar-arch.sh` (makepkg, namcap, instalar, remover); Flatpak: `conferir-flatpak.sh` | — |
| `.github/` | CI (Linux/ARM/Arch/Flatpak/Wayland/Windows/manual/auditoria) e release | preservado do zip | GitHub Actions |
| `docs/manual/` | manual mdBook (usuário, segurança, desenvolvimento, referência) | 47 arquivos, 17 capturas Windows | mdBook |
| `docs/opencode/` | estado, contratos, radar, padrões de erro, dossiê, journal, relatórios | atualizado em 19/12 | — |
| `Makefile` | `check`, `security`, `miri`, `fuzz`, `voz`, `manual`, `install` (`LIBEXECDIR`, `VOZ`) | ativo | cargo, rsvg-convert, mdbook |

Convenções: Rust stable 1.100.1 (mínimo 1.99), edition 2024, GPL-3.0-or-later, `Cargo.lock` versionado.
Alvos Linux: x86_64 e aarch64; GTK ≥ 4.12, libadwaita ≥ 1.5; Landlock ABI ≥ 4.
Alvo Windows: x64, MSYS2 UCRT64 + Rust 1.99 (código preservado; não compilado neste ambiente).
Proibido: dependência de poppler no crate `gui` (portão `make no-poppler`).
Campanha pesada (fuzz, mutação) só via `scripts/pesado.sh`, com TMPDIR no disco separado.
