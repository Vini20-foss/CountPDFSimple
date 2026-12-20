<div align="center">

<img src="docs/manual/src/imagens/icone.svg" alt="" width="96">

# CountPDFSimple

**Leitor de PDF para Linux e Windows em que o código que interpreta o PDF nunca roda no processo da interface.**

[![Licença: GPL-3.0-or-later](https://img.shields.io/badge/licen%C3%A7a-GPL--3.0--or--later-blue)](LICENSE)
[![Rust 1.99+](https://img.shields.io/badge/rust-1.99%2B-orange?logo=rust)](https://www.rust-lang.org)
[![GTK 4 · libadwaita](https://img.shields.io/badge/GTK_4-libadwaita-4a86cf?logo=gnome)](https://gtk.org)
[![Windows 10 1809+ · 11 · x64](https://img.shields.io/badge/Windows-10%201809%2B%20%C2%B7%2011%20%C2%B7%20x64-0078d4)](#requisitos)

[Manual](docs/manual/src/introducao.md) ·
[Instalação](docs/manual/src/usuario/instalacao.md#windows) ·
[Segurança](docs/manual/src/seguranca/modelo.md) ·
[Arquitetura](docs/manual/src/desenvolvimento/arquitetura.md) ·
[Contribuir](CONTRIBUTING.md) ·
[Mudanças](CHANGELOG.md)

<img src="docs/manual/src/imagens/windows/busca.png" alt="CountPDFSimple no Windows com o painel de miniaturas e uma busca destacando as ocorrências" width="860">

</div>

> Este repositório integra o **fork para Windows** do CountPDFSimple ao trabalho Linux original.
> Neste ambiente, **Linux é a plataforma principal de teste** (Landlock/seccomp, voz interna,
> manual e CI); o código Windows (AppContainer LPAC, instalador, PowerShell/Inno) é preservado
> sem alteração e validado no CI/VM Windows.

## Por quê

Leitores de PDF comuns carregam o interpretador (poppler, PDFium, MuPDF) **no mesmo processo** que
desenha a janela, acessa seus arquivos e a área de transferência. Uma falha de memória no
interpretador herda tudo isso.

O CountPDFSimple separa os dois:

```text
 ┌───────────────────────────┐     pipe anônimo     ┌──────────────────────────────┐
 │ cps.exe — interface GTK 4 │ ── handle do PDF ──▶ │ cps-render.exe — poppler     │
 │ nunca lê bytes do PDF     │ ◀── pixels numa ──── │ AppContainer LPAC + job      │
 │ valida tudo que recebe    │   seção de memória   │ sem rede, arquivos, registro,│
 └───────────────────────────┘                      │ tela, teclado nem filhos     │
                                                    └──────────────────────────────┘
```

- O renderizador recebe **só um handle somente leitura** do arquivo, nunca o caminho.
- Ele roda num **AppContainer menos privilegiado (LPAC)**, numa estação de janelas e num desktop
  só dele, dentro de um *job object* que proíbe processos filhos e limita CPU e memória. Sem
  essas barreiras, ele **se recusa a abrir** o documento.
- Os pixels voltam numa seção de memória que a interface mapeia só para leitura e copia antes de
  validar (tamanho, dimensões, memória realmente existente), para que o renderizador não possa
  trocá-los depois da conferência.
- Cada barreira tem uma **sonda de fuga** automatizada: rede, arquivos, registro, tela, teclado,
  área de transferência, janelas e caminhos de rede.

Detalhes em [Modelo de segurança](docs/manual/src/seguranca/modelo.md).

## Recursos

| | |
|---|---|
| <img src="docs/manual/src/imagens/windows/aparencia.png" alt="Menu Aparência com temas, ajuste de visão e idioma" width="420"> | **Aparência**: temas Automático, Claro, Escuro, Leitura confortável e Neon; **ajuste de visão** para daltonismo (protanopia, deuteranopia, tritanopia), alto contraste e tons de cinza; **idioma** da interface. |
| <img src="docs/manual/src/imagens/windows/ler-em-voz-alta.png" alt="Menu do botão direito com Ler em voz alta" width="420"> | **Ler em voz alta**: selecione o texto e use o botão direito ou `Ctrl+Shift+U`. Usa a voz do próprio Windows, sem internet, sempre como texto puro. |
| <img src="docs/manual/src/imagens/windows/impressao-previa.png" alt="Pré-visualização de impressão" width="420"> | **Imprimir** com pré-visualização nas cores originais, a até 300 dpi, por um segundo renderizador isolado. |
| <img src="docs/manual/src/imagens/windows/apresentacao.png" alt="Modo apresentação em tela cheia" width="420"> | **Modo apresentação** (`F5`): tela cheia, avanço manual ou automático de 1 s a 1 h por página. |
| <img src="docs/manual/src/imagens/windows/idioma-arabe.png" alt="Interface em árabe, da direita para a esquerda" width="420"> | **9 idiomas**: português do Brasil, inglês, espanhol, chinês simplificado, russo, coreano, japonês, árabe (da direita para a esquerda) e hindi. Segue o Windows; sem tradução, inglês. |
| <img src="docs/manual/src/imagens/windows/relatar-problema.png" alt="Diálogo Relatar problema" width="420"> | **Relatar problema**: testa o isolamento e monta uma issue do GitHub sem conteúdo, nome ou caminho do documento. Nada é enviado sem você clicar. |

E também:

- Rolagem contínua, zoom de 25% a 800% renderizado em ladrilhos, painel de miniaturas.
- Seleção e cópia de texto higienizado; busca sem acentos, com destaque.
- Aviso de JavaScript, anexos e vídeo/áudio embutidos, que nunca são executados nem abertos.
- Telemetria apenas local, sem conteúdo do documento, que pode ser desligada.

**Ainda não:** links, sumário e PDFs com senha. A janela ainda não é lida por leitores de tela
(o GTK no Windows não expõe a interface a eles); o **Ler em voz alta** cobre o texto do documento.

## Instalar

Baixe da página **Releases** o `CountPDFSimple-<versão>-instalador-x64.exe` e os arquivos
`SHA384SUMS` e `SHA3-512SUMS`. Confira o hash antes de abrir:

```powershell
(Get-FileHash .\CountPDFSimple-0.1.0-instalador-x64.exe -Algorithm SHA384).Hash.ToLower()
Get-Content .\SHA384SUMS
```

As duas sequências têm de ser iguais. O instalador instala em `C:\Program Files\CountPDFSimple`,
com atalho no menu Iniciar e "Abrir com" para PDF. A **primeira abertura** depois de instalar leva
alguns segundos enquanto o Windows verifica os arquivos novos; é normal e não se repete. Passo a
passo em [Instalação](docs/manual/src/usuario/instalacao.md#windows).

## Compilar

A bancada usa MSYS2 UCRT64 (GTK 4, libadwaita, poppler) e Rust 1.99. O passo a passo, os scripts
de empacotamento e de instalador e os testes de confinamento estão em
[Bancada no Windows](docs/manual/src/desenvolvimento/bancada-windows.md).

```powershell
cargo test --locked -p gui
scripts\windows\gerar-instalador.ps1
```

## Requisitos

| | Mínimo |
|---|---|
| Sistema | Windows 10 versão 1809 ou mais novo, Windows 11; 64 bits (x64) |
| Instalação | uma conta de administrador, uma vez |
| Compilação | Rust 1.99 (edition 2024), MSYS2 UCRT64 |

## Documentação

O manual fica em [`docs/manual/`](docs/manual/src/SUMMARY.md), no formato
[mdBook](https://rust-lang.github.io/mdBook/), e pode ser lido direto no GitHub.

| Parte | Para quem |
|---|---|
| [Guia do usuário](docs/manual/src/usuario/instalacao.md) | quem vai usar o leitor |
| [Segurança](docs/manual/src/seguranca/modelo.md) | quem quer saber o que o isolamento garante |
| [Desenvolvimento](docs/manual/src/desenvolvimento/arquitetura.md) | quem contribui com código |
| [Referência](docs/manual/src/referencia/linha-de-comando.md) | linha de comando, variáveis, arquivos, códigos de erro |
| [`docs/opencode/`](docs/opencode/radar.md) | registro de engenharia: riscos, contratos, erros e diário |

## Estado do projeto

Versão **0.1.0**, ainda sem lançamento oficial. Estado em 19/12/2026: árvore do branch Windows
`79ecde8` integrada sobre a `main` (`porte-windows-79ecde8`), com o fix Linux de isolamento X11
reaplicado (`EP-CPS-61`) e `cargo test --workspace --locked` verde no Linux; Windows preservado
byte a byte. O isolamento limita o dano de um PDF malicioso, mas a campanha contínua de fuzz ainda
falta e o instalador ainda não tem assinatura digital de código: não trate PDFs de origem
desconhecida como rotina sem cautela. Riscos abertos em
[`docs/opencode/radar.md`](docs/opencode/radar.md).

## Contribuir

Leia o [guia de contribuição](CONTRIBUTING.md). Para falhas de segurança, siga a
[política de segurança](SECURITY.md), não abra uma issue pública.

## Licença

[GPL-3.0-or-later](LICENSE). O poppler, usado pelo renderizador, é GPL-2.0-or-later.
