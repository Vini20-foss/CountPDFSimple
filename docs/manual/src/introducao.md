# Introdução

<p align="center"><img src="imagens/icone.svg" alt="Ícone do CountPDFSimple" width="96"></p>

O **CountPDFSimple** é um leitor de PDF para Linux, com interface GTK 4/libadwaita, feito sobre
uma ideia: **o código que interpreta o PDF nunca roda no processo da interface**.

![O leitor com um documento aberto](imagens/leitor.png)

Leitores comuns carregam o interpretador de PDF (poppler, PDFium, MuPDF) no mesmo processo que
desenha a janela, lê a área de transferência e acessa seus arquivos. Uma falha no interpretador
vira, ali, uma falha com todos esses acessos. No CountPDFSimple são dois processos:

| Processo | Faz | Não pode |
|---|---|---|
| `cps` (interface) | abre o arquivo, mostra as páginas, valida tudo que recebe | — (nunca lê os bytes do PDF) |
| `cps-render` (renderizador) | interpreta o PDF com poppler e desenha os pixels | ler seus arquivos, abrir rede, executar programas, escrever em disco, usar GPU |

O renderizador recebe **só o descritor** do arquivo, nunca o caminho, e devolve os pixels em
memória compartilhada **selada**, que ele não pode mais alterar depois de enviada. Antes de ler o
primeiro byte do documento, ele se tranca com **Landlock** (sistema de arquivos e rede) e
**seccomp** (chamadas de sistema). Se o kernel não oferecer essas proteções, ele se recusa a abrir
o documento.

## O que já faz

- Rolagem contínua, zoom de 25% a 800% com renderização em ladrilhos e cache.
- Painel de miniaturas, salto por número de página.
- Seleção e cópia de texto, busca com destaque.
- Aviso de JavaScript e anexos embutidos (nunca executados nem abertos).
- Instalação de usuário, sem root, com ícone e associação ao tipo PDF.

## O que ainda não faz

Links, sumário (outline), PDFs com senha e impressão. O roteiro está em
[Processo, decisões e problemas](apendices/processo.md), seção 8.

## Como ler este manual

| Se você quer… | Vá para |
|---|---|
| instalar e usar | [Guia do usuário](usuario/instalacao.md) |
| empacotar para uma distribuição | [Instalação no sistema](sistema/requisitos.md) |
| entender o que o isolamento garante | [Segurança](seguranca/modelo.md) |
| contribuir com código | [Desenvolvimento](desenvolvimento/arquitetura.md) e o `CONTRIBUTING.md` na raiz |
| consultar opções, arquivos e códigos | [Referência](referencia/linha-de-comando.md) |

> **Estado:** versão 0.1.0, ainda sem lançamento. Não trate PDFs de origem desconhecida como rotina
> sem cautela: o isolamento limita o dano, mas a campanha contínua de fuzz com AddressSanitizer
> ainda não existe (veja [Modelo de segurança](seguranca/modelo.md#limites-conhecidos)).
