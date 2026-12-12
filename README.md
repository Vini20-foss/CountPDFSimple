<div align="center">

<img src="docs/manual/src/imagens/icone.svg" alt="" width="96">

# CountPDFSimple

**Leitor de PDF para Linux em que o código que interpreta o PDF nunca roda no processo da interface.**

[![CI](https://github.com/Vini20-foss/CountPDFSimple/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Vini20-foss/CountPDFSimple/actions/workflows/ci.yml)
[![Licença: GPL-3.0-or-later](https://img.shields.io/badge/licen%C3%A7a-GPL--3.0--or--later-blue)](LICENSE)
[![Rust 1.99+](https://img.shields.io/badge/rust-1.99%2B-orange?logo=rust)](https://www.rust-lang.org)
[![GTK 4 · libadwaita](https://img.shields.io/badge/GTK_4-libadwaita-4a86cf?logo=gnome)](https://gtk.org)
[![Linux x86_64 · aarch64](https://img.shields.io/badge/Linux-x86__64%20%C2%B7%20aarch64-lightgrey?logo=linux&logoColor=white)](#requisitos)

[Manual](docs/manual/src/introducao.md) ·
[Instalação](docs/manual/src/usuario/instalacao.md) ·
[Segurança](docs/manual/src/seguranca/modelo.md) ·
[Arquitetura](docs/manual/src/desenvolvimento/arquitetura.md) ·
[Contribuir](CONTRIBUTING.md) ·
[Mudanças](CHANGELOG.md)

<img src="docs/manual/src/imagens/busca.png" alt="CountPDFSimple com o painel de miniaturas e uma busca destacando as ocorrências" width="860">

</div>

## Por quê

Leitores de PDF comuns carregam o interpretador (poppler, PDFium, MuPDF) **no mesmo processo** que
desenha a janela, acessa seus arquivos e a área de transferência. Uma falha de memória no
interpretador herda tudo isso.

O CountPDFSimple separa os dois:

```text
 ┌───────────────────────────┐   socket SEQPACKET    ┌────────────────────────────┐
 │ cps — interface GTK 4     │ ── descritor do PDF ─▶ │ cps-render — poppler       │
 │ nunca lê bytes do PDF     │ ◀── pixels em memfd ── │ Landlock + seccomp         │
 │ valida tudo que recebe    │      selado            │ sem rede, exec, escrita    │
 └───────────────────────────┘                        └────────────────────────────┘
```

- O renderizador recebe **só o descritor** do arquivo, nunca o caminho.
- Ele se confina com **Landlock** e **seccomp** antes do primeiro byte do documento e, se o kernel
  não permitir, **recusa-se a abrir** (falha fechada).
- Os pixels voltam em **memória selada**, que o renderizador não pode mais alterar; a interface
  confere selos, tamanho e dimensões antes de usar.
- Cada garantia tem uma **sonda de fuga** automatizada, e um teste exige que a página confinada
  saia idêntica, byte a byte, à página sem confinamento.

Detalhes em [Modelo de segurança](docs/manual/src/seguranca/modelo.md).

## Recursos

- Rolagem contínua, zoom de 25% a 800% renderizado em ladrilhos, com cache
- Painel de miniaturas e salto direto para uma página
- Seleção e cópia de texto (higienizado antes da área de transferência)
- Busca sem acentos, com destaque das páginas e das ocorrências
- Aviso de JavaScript e anexos embutidos, que nunca são executados nem abertos
- Telemetria apenas local, sem conteúdo do documento, que pode ser desligada
- Instalação de usuário, sem root, com ícone e associação a PDF

**Ainda não:** links, sumário, PDFs com senha e impressão.

## Início rápido

**Binários prontos** (x86_64 e aarch64) ficam em **Releases**: `.deb` para Ubuntu 24.04+ e
Debian 13, e `.tar.gz` com `install.sh` para as demais distros. Confira o `SHA256SUMS` e siga o
capítulo [Instalação](docs/manual/src/usuario/instalacao.md).

```bash
sudo apt install ./countpdfsimple_*_amd64.deb                  # Debian/Ubuntu
tar xzf countpdfsimple-*-linux-x86_64.tar.gz && cd countpdfsimple-*/ && ./install.sh --usuario
```

**A partir do código-fonte:**

```bash
# Debian 13 / Ubuntu 24.04+
sudo apt install build-essential pkg-config libgtk-4-dev libadwaita-1-dev \
    libpoppler-glib-dev libcairo2-dev librsvg2-bin desktop-file-utils
rustup toolchain install 1.99

git clone https://github.com/Vini20-foss/CountPDFSimple.git
cd CountPDFSimple
make install                                   # instala em ~/.local, sem root
xdg-mime default org.countpdfsimple.CPS.desktop application/pdf   # opcional
```

Arch Linux e outras opções: [Instalação](docs/manual/src/usuario/instalacao.md).

## Requisitos

| | Mínimo |
|---|---|
| Sistema | Linux x86_64 ou aarch64, Landlock ABI ≥ 4 (kernel 6.7+) e seccomp |
| Bibliotecas | GTK 4.12, libadwaita 1.5, poppler-glib 21.12, cairo, fontconfig |
| Compilação | Rust 1.99 (edition 2024) |

Testado em execução real no CI: **Ubuntu 24.04** (x86_64 e aarch64), **Debian 13**, **Arch Linux**
e, de forma exploratória, **Flatpak** (GNOME 51). Veja
[Requisitos e compatibilidade](docs/manual/src/sistema/requisitos.md).

## Documentação

O manual fica em [`docs/manual/`](docs/manual/src/SUMMARY.md), no formato
[mdBook](https://rust-lang.github.io/mdBook/), e pode ser lido direto no GitHub ou compilado:

```bash
cargo install mdbook && mdbook serve docs/manual --open
```

| Parte | Para quem |
|---|---|
| [Guia do usuário](docs/manual/src/usuario/instalacao.md) | quem vai usar o leitor |
| [Instalação no sistema](docs/manual/src/sistema/requisitos.md) | quem empacota para uma distribuição |
| [Segurança](docs/manual/src/seguranca/modelo.md) | quem quer saber o que o isolamento garante |
| [Desenvolvimento](docs/manual/src/desenvolvimento/arquitetura.md) | quem contribui com código |
| [Referência](docs/manual/src/referencia/linha-de-comando.md) | linha de comando, variáveis, arquivos, códigos de erro |

## Estado do projeto

Versão **0.1.0**, ainda sem lançamento e sem pacotes. O isolamento limita o dano de um PDF
malicioso, mas a campanha contínua de fuzz com AddressSanitizer ainda falta: não trate PDFs de
origem desconhecida como rotina sem cautela. Riscos abertos em
[`docs/opencode/radar.md`](docs/opencode/radar.md).

## Contribuir

Leia o [guia de contribuição](CONTRIBUTING.md). Ele explica como preparar o ambiente, quais
portões de qualidade todo commit precisa passar e as regras para mexer no confinamento. Para
falhas de segurança, siga a [política de segurança](SECURITY.md), não abra uma issue pública.

## Licença

[GPL-3.0-or-later](LICENSE). O poppler, usado pelo renderizador, é GPL-2.0-or-later.
