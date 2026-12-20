# Códigos de erro

Quando o renderizador recusa um pedido, ele responde `Erro { codigo }`. O código é curto e estável
e **nunca** carrega texto do PDF.

| Código | Significado | Causa comum |
|---|---|---|
| 1 | falha ao abrir o documento | PDF corrompido |
| 2 | sem documento | pedido de página antes de `Abrir` |
| 3 | página inválida | número de página fora do intervalo |
| 4 | geometria | página com lado acima de 16 384 px na escala pedida |
| 5 | bitmap | falha ao criar ou selar o memfd do bitmap |
| 6 | resposta acima do teto | resposta maior que 64 KiB (por exemplo, busca numa página gigante) |
| 7 | senha necessária ou incorreta | PDF protegido por senha de usuário; a interface pede a senha em vez de mostrar o código |
| 8 | senha não suportada | a senha tem caracteres fora do alfabeto latino (acima de U+00FF) e o poppler é 26.05 ou mais novo; ela não chega a ser testada, e a interface pede de novo com outra mensagem |

Um erro não derruba o renderizador: o documento continua aberto para os próximos pedidos.

## Mensagens da interface

| Mensagem | Causa |
|---|---|
| "cps-render não encontrado (procurei em: …)" | renderizador ausente em todos os caminhos listados |
| "documento recusado (código N)" | o renderizador respondeu com o código N |
| "arquivo de N bytes excede o limite" | arquivo acima de 512 MiB; a interface recusa sem enviá-lo ao renderizador |
| "servidor: confinamento: …" (saída de erro do `cps-render`) | o kernel não ofereceu Landlock ABI ≥ 4 ou seccomp; o renderizador encerra sem abrir o documento |
