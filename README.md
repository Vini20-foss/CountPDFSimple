# CountPDFSimple

Leitor de PDF com interface GTK4/libadwaita em que **o código que interpreta o PDF nunca roda no
processo da interface**: a GUI (`cps`) fala com um renderizador poppler (`cps-render`) por
`socketpair` SEQPACKET, passa **só o descritor** do arquivo e recebe pixels em `memfd` selado.

Projeto em `/home/error/opencode/CountPDFSimple`.
Estado (11/12/2026): leitura com rolagem contínua, zoom, miniaturas, ladrilhos com cache, seleção/cópia,
busca, instalação de usuário e PDF padrão. Confinamento endurecido (chmod, ambiente, selos) e portado
para aarch64 e kernels com Landlock ABI ≥ 4 — execução em Debian 13 e ARM reais ainda pendente (R-35).
Falta para paridade com leitores comuns: links, sumário, senha, impressão (ver `docs/PROCESSO.md` §8).

## Documentação

| Documento | Conteúdo |
|---|---|
| [`docs/GUIA.md`](docs/GUIA.md) | compilar, abrir, atalhos, zoom, painel, limites, problemas comuns |
| [`docs/ARQUITETURA.md`](docs/ARQUITETURA.md) | processos, protocolo, memfd, ladrilhos, confinamento, por que sem GPU |
| [`docs/PROCESSO.md`](docs/PROCESSO.md) | processo criativo, decisões, problemas/resoluções, diferencial |
| [`docs/seguranca-pdf.md`](docs/seguranca-pdf.md) | vetores de conteúdo ativo e mitigações |
| [`docs/CI-HANDOFF.md`](docs/CI-HANDOFF.md) | passagem para CI (GitHub Actions) e pacotes Debian/Arch/Flatpak |
| [`docs/fase0/RELATORIO.md`](docs/fase0/RELATORIO.md) | verificação experimental (ABI, fontconfig, seccomp, userns) |

## Uso rápido

```bash
cd /home/error/opencode/CountPDFSimple
make install
xdg-mime default org.countpdfsimple.CPS.desktop application/pdf
```

`make install` põe `cps` em `~/.local/bin` e o renderizador em `~/.local/libexec/countpdfsimple`,
com `.desktop` e ícone. Alternativa sem instalar: `cargo build --release` e
`./target/release/cps documento.pdf`.

O `cps` procura o `cps-render` ao lado dele. `Ctrl+O` abrir · `Ctrl+B` painel · `Ctrl+±` zoom ·
arrastar com botão esquerdo move o documento ampliado · campo `pág.` salta para a página.

Seleção/cópia (`Ctrl+C`) e busca no painel (`Ctrl+F`) estão descritas no guia.

## Requisitos

Linux x86_64 ou aarch64, kernel com Landlock ABI ≥ 4 (6.7+) e seccomp; GTK ≥ 4.12, libadwaita ≥ 1.5,
poppler-glib ≥ 21.12, cairo, fontconfig. Mínimos verificados por compilação; execução em Debian 13 e
em ARM real ainda pendente (ver `docs/opencode/radar.md`, R-35).
Para compilar: Rust ≥ 1.99 (no Debian 13, o `rustc` do trixie-backports; o do trixie é 1.85).

## Licença

GPL-3.0-or-later (poppler é GPL-2.0-or-later). Texto integral em [`LICENSE`](LICENSE).
