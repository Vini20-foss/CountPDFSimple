# Introdução

<p align="center"><img src="imagens/icone.svg" alt="Ícone do CountPDFSimple" width="96"></p>

O **CountPDFSimple** é um leitor de PDF confiável, com acesso mais democrático e interface
amigável, para **Linux e Windows**. É livre (GPL), gratuito e não usa a internet.

![O leitor no Windows com um documento aberto](imagens/windows/leitor.png)

## Como ele protege você

Leitores comuns carregam o interpretador de PDF no mesmo processo que desenha a janela, lê a
área de transferência e acessa seus arquivos. Uma falha no interpretador vira, ali, uma falha
com todos esses acessos. No CountPDFSimple são dois processos:

| Processo | Faz | Não pode |
|---|---|---|
| `cps` (interface) | abre o arquivo, mostra as páginas, confere tudo que recebe | — (nunca lê os bytes do PDF) |
| `cps-render` (renderizador) | interpreta o PDF com o poppler e desenha os pixels | ler seus arquivos, usar a rede, executar programas; no Windows, também ver a tela, o teclado e o registro |

O renderizador recebe **só o arquivo já aberto**, para leitura, nunca o caminho. No Linux ele se
tranca com **Landlock** e **seccomp**; no Windows nasce preso num **AppContainer menos
privilegiado (LPAC)**, com estação de janelas e desktop próprios e um *job object* que limita CPU
e memória. As páginas voltam numa memória **lacrada**, conferida antes de aparecer. Se o sistema
não oferecer essas barreiras, o renderizador se recusa a abrir o documento.

## O que já faz

- Rolagem contínua, zoom de 25% a 800% com renderização em ladrilhos e cache.
- Painel de miniaturas, salto por número de página.
- Seleção e cópia de texto, busca com destaque.
- **Ler em voz alta** o texto selecionado, com a voz do sistema (Windows: a do Narrador; Linux: o
  speech-dispatcher ou a voz interna).
- Temas (claro, escuro, leitura confortável, neon) e **ajuste de visão** para daltonismo, alto
  contraste e tons de cinza.
- **Imprimir** com pré-visualização e **modo apresentação** em tela cheia.
- Interface em **9 idiomas**, inclusive árabe da direita para a esquerda.
- Aviso de JavaScript, anexos e vídeo/áudio embutidos (nunca executados nem abertos).
- **Relatar problema**: issue do GitHub preenchida, sem nada do documento.
- Instalador do Windows e pacotes Linux (`.deb`, Arch, Flatpak, `.tar.gz`) conferíveis por hash.

## O que ainda não faz

Links, sumário (outline) e PDFs com senha. A janela ainda não é lida por leitores de tela, porque
o GTK no Windows não expõe a interface a eles. Decisões e próximos passos estão em
[Processo, decisões e problemas](apendices/processo.md).

## Como ler este manual

| Se você quer… | Vá para |
|---|---|
| instalar e usar | [Guia do usuário](usuario/instalacao.md) |
| empacotar para uma distribuição Linux | [Instalação no sistema](sistema/requisitos.md) |
| entender o que o isolamento garante | [Segurança](seguranca/modelo.md) |
| avaliar o projeto (pessoa ou IA) | [Documentos complementares](apendices/engenharia.md) |
| compilar no Windows | [Bancada no Windows](desenvolvimento/bancada-windows.md) |
| contribuir com código | [Desenvolvimento](desenvolvimento/arquitetura.md) e o `CONTRIBUTING.md` na raiz |
| consultar opções, arquivos e códigos | [Referência](referencia/linha-de-comando.md) |

> **Estado:** versão 0.1.0, ainda sem lançamento oficial. Não trate PDFs de origem desconhecida
> como rotina sem cautela: o isolamento limita o dano, mas a campanha contínua de fuzz com
> AddressSanitizer ainda não existe (veja [Modelo de segurança](seguranca/modelo.md#limites-conhecidos)).
