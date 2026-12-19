# Introdução

<p align="center"><img src="imagens/icone.svg" alt="Ícone do CountPDFSimple" width="96"></p>

O **CountPDFSimple** é um leitor de PDF com interface GTK 4/libadwaita, feito sobre uma ideia:
**o código que interpreta o PDF nunca roda no processo da interface**. Este é o **fork para
Windows**: instalador próprio, aparência do Windows 11 e isolamento com AppContainer. O código para
Linux continua no repositório e compilando, e as partes do manual sobre Linux seguem valendo para
ele.

![O leitor no Windows com um documento aberto](imagens/windows/leitor.png)

Leitores comuns carregam o interpretador de PDF (poppler, PDFium, MuPDF) no mesmo processo que
desenha a janela, lê a área de transferência e acessa seus arquivos. Uma falha no interpretador
vira, ali, uma falha com todos esses acessos. No CountPDFSimple são dois processos:

| Processo | Faz | Não pode |
|---|---|---|
| `cps.exe` (interface) | abre o arquivo, mostra as páginas, valida tudo que recebe | — (nunca lê os bytes do PDF) |
| `cps-render.exe` (renderizador) | interpreta o PDF com poppler e desenha os pixels | ler seus arquivos, abrir rede, ler o registro, ver a tela ou o teclado, executar programas |

No Windows o renderizador recebe **só um handle** do arquivo, aberto para leitura, nunca o caminho.
Ele roda num **AppContainer menos privilegiado (LPAC)**, numa estação de janelas e num desktop só
dele, dentro de um *job object* que proíbe processos filhos e limita CPU e memória. Os pixels voltam
numa seção de memória que a interface copia antes de validar. Se o Windows não oferecer essas
barreiras, o renderizador se recusa a abrir o documento.

No Linux o desenho é o mesmo, com **Landlock** e **seccomp** no lugar do AppContainer e memória
**selada** (memfd) para os pixels.

## O que já faz

- Rolagem contínua, zoom de 25% a 800% com renderização em ladrilhos e cache.
- Painel de miniaturas, salto por número de página.
- Seleção e cópia de texto, busca com destaque.
- **Ler em voz alta** o texto selecionado, com a voz do sistema (Windows: a do Narrador; Linux: o
  speech-dispatcher).
- Temas (claro, escuro, leitura confortável, neon) e **ajuste de visão** para daltonismo, alto
  contraste e tons de cinza.
- **Imprimir** com pré-visualização e **modo apresentação** em tela cheia.
- Interface em **9 idiomas**, inclusive árabe da direita para a esquerda.
- Aviso de JavaScript, anexos e vídeo/áudio embutidos (nunca executados nem abertos).
- **Relatar problema**: issue do GitHub preenchida, sem nada do documento.
- Instalador do Windows conferível por SHA-384 e SHA3-512.

## O que ainda não faz

Links, sumário (outline) e PDFs com senha. A janela ainda não é lida por leitores de tela, porque
o GTK no Windows não expõe a interface a eles. O roteiro está em
[Processo, decisões e problemas](apendices/processo.md), seção 8, e os riscos abertos no radar
(`docs/opencode/radar.md`).

## Como ler este manual

| Se você quer… | Vá para |
|---|---|
| instalar e usar | [Guia do usuário](usuario/instalacao.md) |
| empacotar para uma distribuição Linux | [Instalação no sistema](sistema/requisitos.md) |
| entender o que o isolamento garante | [Segurança](seguranca/modelo.md) |
| compilar no Windows | [Bancada no Windows](desenvolvimento/bancada-windows.md) |
| contribuir com código | [Desenvolvimento](desenvolvimento/arquitetura.md) e o `CONTRIBUTING.md` na raiz |
| consultar opções, arquivos e códigos | [Referência](referencia/linha-de-comando.md) |

> **Estado:** versão 0.1.0, ainda sem lançamento oficial. Não trate PDFs de origem desconhecida
> como rotina sem cautela: o isolamento limita o dano, mas a campanha contínua de fuzz com
> AddressSanitizer ainda não existe (veja [Modelo de segurança](seguranca/modelo.md#limites-conhecidos)).
