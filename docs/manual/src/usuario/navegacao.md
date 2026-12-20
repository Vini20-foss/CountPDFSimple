# Navegação, painel e zoom

## Rolagem contínua

As páginas ficam empilhadas na mesma rolagem. Role com a roda do mouse, com `↑`/`↓` ou arrastando;
`PgUp`/`PgDn` rolam uma tela. A página que ocupa o **centro** da janela é a "página atual",
mostrada no rodapé e destacada no painel.

## Saltar para uma página

- **Campo de página** no topo: clique, digite o número e tecle `Enter`. O número atual fica
  selecionado a cada clique, então basta digitar.
- `←` / `→`: página anterior / próxima.
- `Home` / `End`: primeira / última página.
- Botões de anterior / próxima no topo.

## Painel lateral

![Painel lateral com miniaturas e busca](../imagens/windows/busca.png)

- Abrir e fechar: ícone no canto superior esquerdo, `Ctrl+B` ou `F9`.
- Clique numa miniatura para rolar até a página.
- Cada miniatura só é pedida quando fica visível; o painel lista até 2 000 páginas.
- Dois destaques diferentes: a **borda azul** marca a miniatura selecionada e a **barra azul à
  esquerda** marca a página exibida. O destaque **âmbar** vem da busca
  (veja [Selecionar, copiar e buscar](selecao-e-busca.md)).

## Zoom

O zoom **renderiza de novo** na escala pedida: o texto continua nítido, não é uma imagem esticada.

| Ação | Como |
|---|---|
| aproximar / afastar | botões `−`/`+`, `Ctrl++`/`Ctrl+-`, `Ctrl` + roda do mouse ou pinça (touchpad no Wayland, tela de toque) |
| ajustar à largura da janela | botão de ajuste no topo |
| faixa | 25% a 800% |

Com a página maior que a janela, aparecem barras de rolagem. Para **mover** o documento ampliado:
segure `Shift` e arraste, use o botão do meio, ou ative o **modo mão** (ícone de mouse no topo).

## Aparência: temas e ajuste de visão

O botão **Aparência** (ícone de tela, no topo) mostra três listas: tema, ajuste de visão e
idioma. As mesmas opções estão no menu ☰. A escolha fica guardada para a próxima vez.

![Menu Aparência com tema, ajuste de visão e idioma](../imagens/windows/aparencia.png)

| Tema | Interface | Página |
|---|---|---|
| Automático | segue o claro/escuro do sistema | escurece quando o sistema está escuro |
| Claro | clara | como o PDF |
| Escuro | escura, textos claros | fundo escuro e texto claro; fotos mantêm o matiz |
| Leitura confortável | tom de papel | papel quente, tinta marrom, contraste moderado e menos azul |
| Neon | fundo escuro com cores vivas | como o PDF |

O **ajuste de visão** vale só para a página na tela e combina com qualquer tema:
protanopia e deuteranopia (vermelho/verde), tritanopia (azul/amarelo), alto contraste e tons
de cinza. Nos três primeiros, as cores que a pessoa confundiria são deslocadas para tons que ela
distingue; cinzas e texto preto não mudam.

| Escuro | Leitura confortável | Neon |
|---|---|---|
| ![Tema escuro](../imagens/windows/tema-escuro.png) | ![Tema leitura confortável](../imagens/windows/tema-leitura.png) | ![Tema neon](../imagens/windows/tema-neon.png) |

![Ajuste de visão para deuteranopia: vermelho e verde viram tons distinguíveis](../imagens/windows/visao-deuteranopia.png)

Nada disso altera o arquivo, e a impressão sai sempre com as cores originais.

No mesmo botão fica o **Idioma** da interface: 9 idiomas, cada um escrito nele mesmo, ou
**Automático** para seguir o Windows (veja [Instalação → Idioma](instalacao.md#idioma)).

## Imprimir

`Ctrl+P`, o botão de impressora no topo ou o menu ☰ → Imprimir. Primeiro aparece uma
**pré-visualização** com as cores originais; **Imprimir…** abre o diálogo de impressão do sistema,
onde se escolhem impressora, papel e orientação. Cada página é ajustada à área imprimível,
centralizada, a até 300 dpi. As páginas vêm de um segundo renderizador, tão isolado quanto o da
tela.

![Pré-visualização de impressão](../imagens/windows/impressao-previa.png)

- A prévia mostra as **primeiras 30 páginas**, que aparecem uma a uma; **todas** são impressas.
- A janela continua respondendo enquanto as páginas chegam. Uma página que o renderizador não
  consegue desenhar aparece como aviso, e as seguintes continuam.
- Fechar a prévia (Cancelar, ✕ ou `Esc`) encerra o renderizador dela e solta a memória.
- Uma impressão por vez: pedir outra com a prévia aberta mostra **A impressão anterior ainda está
  aberta**.

## Apresentar

`F5`, o botão de tela cheia no topo ou o menu ☰ → Apresentar em tela cheia. Antes de começar,
escolha se as páginas avançam sozinhas, quanto tempo cada uma fica na tela (de 1 segundo a 1 hora;
10 segundos por padrão) e se a apresentação recomeça ao chegar ao fim. Dá para começar do início ou
da página em que você está. As escolhas ficam guardadas para a próxima vez.

![Opções da apresentação](../imagens/windows/apresentacao-opcoes.png)

Na tela cheia, mexa o mouse para ver a barra com a página, o tempo restante e os botões; ela e o
cursor somem sozinhos depois de alguns segundos. A contagem só começa quando a página aparece,
então uma página pesada nunca é pulada. As páginas saem com as cores originais do documento, e a
tela não apaga nem o computador dorme enquanto a apresentação está aberta. Como na impressão, as
páginas vêm de um renderizador separado e isolado.

![Apresentação em tela cheia com a barra de controle](../imagens/windows/apresentacao.png)

## Desempenho

A página é desenhada em ladrilhos de 512 × 512 pixels. Só o que está visível, mais uma margem, é
renderizado, e os ladrilhos ficam num cache em memória de até 192 MiB. Um ladrilho em branco
durante um zoom é um ladrilho ainda a caminho.
