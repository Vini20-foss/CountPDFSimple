# Primeiros passos

## Abrir um documento

Há três formas:

1. pela linha de comando: `cps documento.pdf`;
2. pelo botão **Abrir** no topo da janela;
3. com `Ctrl+O`.

Se o CountPDFSimple for o leitor padrão, abrir um PDF pelo gerenciador de arquivos ou com
`xdg-open documento.pdf` também funciona.

A aplicação é de **instância única**: abrir de novo apenas traz a janela existente para a frente.
Arrastar e soltar arquivos ainda não é suportado.

## A janela

![Janela do leitor com a página aberta](../imagens/leitor.png)

| Área | Conteúdo |
|---|---|
| barra superior, esquerda | painel lateral, **Abrir**, copiar, modo mão |
| barra superior, centro | nome do arquivo |
| barra superior, direita | campo de página, menu de opções (Atalhos), ajuste à largura, zoom, página anterior/próxima |
| centro | as páginas, empilhadas numa única rolagem |
| rodapé | página atual / total e mensagens curtas |

## O que acontece ao abrir

1. A interface abre o arquivo e obtém um **descritor**.
2. Ela inicia um renderizador novo, que se confina **antes** de receber o documento.
3. O descritor é enviado ao renderizador, que responde com o número de páginas e com o que achou de
   conteúdo ativo (JavaScript, anexos).
4. As páginas chegam em ladrilhos, conforme aparecem na tela.

Fechar a janela encerra o renderizador. Se ele morrer no meio do uso, a interface avisa e a próxima
ação abre um renderizador novo.

> PDFs protegidos por senha ainda não são suportados: o documento é recusado e a interface mostra
> o código do erro (veja [Códigos de erro](../referencia/codigos-de-erro.md)).
