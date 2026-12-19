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

Se a área não tiver texto (página escaneada ou só desenho), o rodapé diz **nenhum texto na área
selecionada**. O rodapé mostra só o começo da seleção, sem caracteres invisíveis.

## Ler em voz alta

Para quem tem baixa visão ou prefere ouvir: selecione o texto e use **botão direito → Ler em voz
alta** ou `Ctrl+Shift+U`. O texto é lido pela voz do próprio Windows (a mesma do Narrador), sem
internet e sem programa extra.

![Botão direito sobre a seleção: Copiar, Ler em voz alta, Limpar seleção](../imagens/windows/ler-em-voz-alta.png)

- `Ctrl+Shift+U` de novo ou `Esc` param a leitura; uma seleção nova também para.
- O rodapé mostra **lendo em voz alta**, depois **leitura concluída**.

  ![Rodapé durante a leitura em voz alta](../imagens/windows/lendo-em-voz-alta.png)

- O texto passa pela mesma higienização da cópia e vai à voz **sempre como texto puro**: marcações
  de fala (SSML), que poderiam mandar a voz tocar um arquivo ou endereço, nunca são interpretadas.
  Seleções muito longas são lidas até 20 000 caracteres.
- A voz, a velocidade e o volume são os escolhidos em **Configurações do Windows → Hora e idioma
  → Fala**. Se nenhuma voz estiver instalada, o rodapé diz **a voz do Windows não está
  disponível**.

A janela do leitor em si ainda não é lida pelo Narrador ou por outros leitores de tela: o GTK no
Windows não expõe a interface para eles (R-56).

## Mover a página com a seleção ativa

O botão esquerdo seleciona; para mover o documento:

- segure `Shift` e arraste; **ou**
- arraste com o botão do meio; **ou**
- ative o **modo mão** (ícone de mouse no topo). Desative para voltar a selecionar.

## Buscar

![Busca com páginas e ocorrências destacadas](../imagens/windows/busca.png)

1. Abra o painel lateral e o campo de busca com `Ctrl+F` (ou `Ctrl+B`/`F9` e clique no campo).
2. Digite o termo. A busca começa após uma pausa de 250 ms ou com `Enter`; o ✕ limpa.
3. As páginas com ocorrências ficam com **destaque âmbar** no painel, e o rótulo da miniatura
   mostra `pág. N • X achado(s)`.
4. Clique numa página destacada para ir até ela. As ocorrências aparecem com um retângulo âmbar
   sobre o texto.

A busca ignora acentos e diacríticos, vai uma página por pedido e é cancelada quando você digita
um termo novo. Termos acima de 256 bytes são recusados. O termo **nunca** é gravado em disco,
nem na telemetria.
