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

![Painel lateral com miniaturas e busca](../imagens/busca.png)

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

## Desempenho

A página é desenhada em ladrilhos de 512 × 512 pixels. Só o que está visível, mais uma margem, é
renderizado, e os ladrilhos ficam num cache em memória de até 192 MiB. Um ladrilho em branco
durante um zoom é um ladrilho ainda a caminho.
