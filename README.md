<div align="center">

<img src="docs/manual/src/imagens/icone.svg" alt="" width="96">

# CountPDFSimple

**Leitor de PDF confiável, com acesso mais democrático e interface amigável.**
<br>Para Linux e Windows. Livre, gratuito e sem internet.

[![Licença: GPL-3.0-or-later](https://img.shields.io/badge/licen%C3%A7a-GPL--3.0--or--later-blue)](LICENSE)
[![Linux · Windows](https://img.shields.io/badge/plataformas-Linux%20%C2%B7%20Windows-4a86cf)](#instalar)
[![Rust 1.99+](https://img.shields.io/badge/rust-1.99%2B-orange?logo=rust)](https://www.rust-lang.org)

[Manual](docs/manual/src/introducao.md) ·
[Instalação](docs/manual/src/usuario/instalacao.md) ·
[Segurança](docs/seguranca.md) ·
[Contribuir](CONTRIBUTING.md) ·
[Mudanças](CHANGELOG.md)

<img src="docs/manual/src/imagens/windows/busca.png" alt="CountPDFSimple com o painel de miniaturas e uma busca destacando as ocorrências" width="860">

</div>

## Para quem é

Para quem quer **só ler PDF**, sem anúncios, sem conta, sem enviar nada para a internet, e com
uma interface que se adapta a quem lê:

- **Acessível:** 9 idiomas, temas claros e escuros, ajuste de cores para daltonismo, alto
  contraste e **leitura em voz alta**.
- **Simples:** abrir, rolar, ampliar, buscar, copiar, imprimir e apresentar. Nada além do
  necessário.
- **Livre:** código aberto (GPL), gratuito, para Linux e Windows.

## Seguro sem complicar

Um PDF pode esconder códigos feitos para atacar o leitor. Por isso o CountPDFSimple abre cada
documento numa **área isolada**, como uma sala fechada:

- 🔒 o PDF é aberto por um processo à parte, **sem acesso aos seus arquivos nem à internet**;
- 🪟 a janela que você vê só recebe a página pronta e **confere tudo** antes de mostrar;
- 🚫 scripts, anexos e vídeos embutidos **nunca são executados**: o leitor só avisa que existem;
- 📴 o aplicativo **não se conecta à internet** e não coleta seus dados.

Nenhum programa é à prova de tudo, e não prometemos isso. O que o desenho garante é que uma
falha ao ler um PDF fique presa nessa área isolada. Os detalhes, os testes e os limites
conhecidos estão em [Segurança](docs/seguranca.md).

## Recursos

| | |
|---|---|
| <img src="docs/manual/src/imagens/windows/aparencia.png" alt="Menu Aparência com temas, ajuste de visão e idioma" width="420"> | **Aparência**: temas Automático, Claro, Escuro, Leitura confortável e Neon; **ajuste de visão** para daltonismo (protanopia, deuteranopia, tritanopia), alto contraste e tons de cinza; **idioma** da interface. |
| <img src="docs/manual/src/imagens/windows/ler-em-voz-alta.png" alt="Menu do botão direito com Ler em voz alta" width="420"> | **Ler em voz alta**: selecione o texto e use o botão direito ou `Ctrl+Shift+U`. No Windows usa a voz do sistema; no Linux, a do sistema ou uma voz interna. Sem internet. |
| <img src="docs/manual/src/imagens/windows/impressao-previa.png" alt="Pré-visualização de impressão" width="420"> | **Imprimir** com pré-visualização nas cores originais, a até 300 dpi, por um segundo renderizador isolado. |
| <img src="docs/manual/src/imagens/windows/apresentacao.png" alt="Modo apresentação em tela cheia" width="420"> | **Modo apresentação** (`F5`): tela cheia, avanço manual ou automático de 1 s a 1 h por página. |
| <img src="docs/manual/src/imagens/windows/idioma-arabe.png" alt="Interface em árabe, da direita para a esquerda" width="420"> | **9 idiomas**: português do Brasil, inglês, espanhol, chinês simplificado, russo, coreano, japonês, árabe (da direita para a esquerda) e hindi. Segue o idioma do sistema; sem tradução, inglês. |
| <img src="docs/manual/src/imagens/windows/relatar-problema.png" alt="Diálogo Relatar problema" width="420"> | **Relatar problema**: monta um relato sem conteúdo, nome ou caminho do documento e mostra o texto antes. Nada é enviado sem você clicar. |

E também:

- Rolagem contínua, zoom de 25% a 800% renderizado em ladrilhos, painel de miniaturas.
- Seleção e cópia de texto higienizado; busca sem acentos, com destaque.
- Aviso de JavaScript, anexos e vídeo/áudio embutidos, que nunca são executados nem abertos.
- PDFs com senha: a senha é pedida num diálogo, nunca gravada, e apagada da memória depois do uso.
- Telemetria apenas local, sem conteúdo do documento, que pode ser desligada.

**Ainda não:** links e sumário. No Windows a janela ainda não é lida por
leitores de tela; o **Ler em voz alta** cobre o texto do documento.

## Instalar

| Sistema | Como |
|---|---|
| Windows 11, 64 bits (o Windows 10 1809+ é aceito, mas não é mais testado) | instalador `CountPDFSimple-<versão>-instalador-x64.exe` |
| Ubuntu 24.04+, Debian 13 | pacote `.deb` |
| Arch Linux | pacote `.pkg.tar.zst`, ou `PKGBUILD` em `empacotamento/arch` |
| Qualquer distribuição | Flatpak ou binário `.tar.gz` |

Os arquivos ficam na página **Releases**, sempre com o hash para conferir o download. O passo a
passo de cada sistema, incluindo como conferir o hash, está em
[Instalação](docs/manual/src/usuario/instalacao.md).

## Compilar

Rust 1.99 com GTK 4, libadwaita e poppler-glib. No Linux:

```bash
make check      # formatação, lint, testes e auditoria das dependências
make install    # instala para o seu usuário, sem root
```

No Windows a bancada usa MSYS2 UCRT64; veja
[Bancada no Windows](docs/manual/src/desenvolvimento/bancada-windows.md) e
[Compilar e testar](docs/manual/src/desenvolvimento/compilar-e-testar.md).

## Documentação

| Documento | Para quem |
|---|---|
| [Manual](docs/manual/src/SUMMARY.md) | uso, instalação, empacotamento, arquitetura e referência |
| [Segurança](docs/seguranca.md) | como o leitor protege você, o que foi testado e os limites conhecidos |
| [Guia de revisão](docs/revisao-por-ia.md) | para quem (pessoa ou IA) quer avaliar o projeto sem ler todo o código |

## Estado do projeto

Versão **0.1.1**. O instalador do Windows ainda não tem assinatura
digital de código, e as revisões de segurança feitas até aqui foram internas. Os riscos abertos
estão listados em [Segurança](docs/seguranca.md#4-limites-conhecidos).

## Contribuir

Leia o [guia de contribuição](CONTRIBUTING.md). Para falhas de segurança, siga a
[política de segurança](SECURITY.md) e não abra uma issue pública.

## Licença

[GPL-3.0-or-later](LICENSE). O poppler, usado pelo renderizador, é GPL-2.0-or-later.
