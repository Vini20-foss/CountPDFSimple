# Linha de comando

## `cps`: a interface

```text
cps [ARQUIVO.pdf]
```

Abre o documento, se houver um. A aplicação é de instância única: com uma janela já aberta, a nova
chamada apenas a traz para a frente.

## `cps-render`: o renderizador

Não é feito para uso direto: a interface o inicia. Os modos existem para depuração e testes.

```text
cps-render --socket <fd>
cps-render --png <página> <arquivo.pdf> [--escala N] [--saida arquivo.png]
cps-render --sonda <caso>
```

| Modo | Uso | Confinado? |
|---|---|---|
| `--socket <fd>` | servir um documento pelo socket herdado no descritor `<fd>` (a interface usa o 3) | **sim**, antes de ler o documento |
| `--png <página> <arquivo>` | renderizar uma página (contada a partir de 0) num PNG | **não**: só para depuração e para o teste de comparação |
| `--sonda <caso>` | confinar-se e tentar uma ação proibida | sim |

Opções do modo `--png`:

| Opção | Padrão | Efeito |
|---|---|---|
| `--escala N` | `1.0` | fator de escala (1.0 = 1 px por ponto) |
| `--saida arquivo.png` | `pagina-<N>.png` | arquivo de saída |

Casos de `--sonda`: `passwd`, `home`, `tmp`, `higiene`, `fontes`, `mprotect`, `kill`, `exec`,
`memfd_exec`, `socket`, `chmod`. O significado de cada um está no
[Modelo de segurança](../seguranca/modelo.md).

Códigos de saída: `0` sucesso (ou sonda bloqueada); `1` erro de execução; `2` argumentos inválidos.
Nas sondas `exec`, `memfd_exec` e `socket` o resultado correto é o processo morrer por `SIGSYS`.

> Não use `--png` com PDFs de origem desconhecida: esse modo **não** aplica o confinamento.
