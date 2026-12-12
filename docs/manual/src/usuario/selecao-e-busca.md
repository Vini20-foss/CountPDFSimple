# Selecionar, copiar e buscar

## Selecionar texto

Com o **modo mão desligado** (o padrão), arraste com o botão esquerdo sobre o texto. Um retângulo
azul acompanha o gesto. Ao soltar, o renderizador extrai o texto da área, a interface o valida e o
rodapé mostra um resumo.

`Esc` ou um clique simples limpam a seleção.

## Copiar

Use `Ctrl+C`, o botão de copiar no topo ou **botão direito → Copiar**. Se você copiar antes de o
texto chegar, a cópia acontece assim que ele chegar.

Antes de ir para a área de transferência, o texto é **higienizado**: caracteres de controle e
marcas de direção bidirecional (usadas para disfarçar texto) são removidos.

## Mover a página com a seleção ativa

O botão esquerdo seleciona; para mover o documento:

- segure `Shift` e arraste; **ou**
- arraste com o botão do meio; **ou**
- ative o **modo mão** (ícone de mouse no topo). Desative para voltar a selecionar.

## Buscar

![Busca com páginas e ocorrências destacadas](../imagens/busca.png)

1. Abra o painel lateral e o campo de busca com `Ctrl+F` (ou `Ctrl+B`/`F9` e clique no campo).
2. Digite o termo. A busca começa após uma pausa de 250 ms ou com `Enter`; o ✕ limpa.
3. As páginas com ocorrências ficam com **destaque âmbar** no painel, e o rótulo da miniatura
   mostra `pág. N • X achado(s)`.
4. Clique numa página destacada para ir até ela. As ocorrências aparecem com um retângulo âmbar
   sobre o texto.

A busca ignora acentos e diacríticos, vai uma página por pedido e é cancelada quando você digita
um termo novo. Termos acima de 256 bytes são recusados. O termo **nunca** é gravado em disco,
nem na telemetria.
