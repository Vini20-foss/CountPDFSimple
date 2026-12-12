<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/protocolo_lib__Cabecalho_de_bytes.md fixes: - deps: ../DOSSIER.md -->
## `Cabecalho::de_bytes` em crates/protocolo/src/lib.rs (L74-L88)

**Purpose:** transformar os 12 primeiros bytes de um quadro nos quatro campos do cabeçalho.
Sem isso nenhum dos dois lados consegue enquadrar mensagens; é o primeiro ponto em que bytes
não confiáveis são interpretados.

**Inputs & Assumptions:**
- `bytes` (`&[u8]`): quadro inteiro, não confiável. Pode ser curto, truncado ou arbitrário.
- Pré-condição: `bytes.len() >= CABECALHO_LEN`; verificada no próprio corpo
  (`crates/protocolo/src/lib.rs:L75-L77`), não pelo chamador.
- Implícita: ordem little-endian e campos sem padding; `CABECALHO_LEN == 12`
  (`crates/protocolo/src/lib.rs:L15`).
- Nenhuma dependência de estado, ambiente ou alinhamento.

**Outputs & Effects:**
- `Ok(Cabecalho { versao, tipo, id, tamanho })` com valores crus; **não** valida versão,
  tipo, tamanho nem relação com o restante do buffer (`crates/protocolo/src/lib.rs:L78-L87`).
- `Err(Curto)` para menos de 12 bytes (`L75-L77`).
- Não escreve estado, não faz I/O.

**Block-by-Block:**

```rust
// L75-L77
if bytes.len() < CABECALHO_LEN { return Err(ErroProtocolo::Curto); }
```
- **What:** rejeita Buffer curto antes de indexar.
- **Why here:** torna as indexações seguintes totais; sem isso `bytes[0]` entraria em pânico.
- **Assumes:** `CABECALHO_LEN` é o tamanho real do cabeçalho (contrato de `para_bytes`,
  `L65-L72`).
- **Establishes:** índice 0..11 seguro.
- **Depended on by:** `corpo` (`L237`) e todos os decodificadores.

```rust
// L78-L87
let versao = u16::from_le_bytes([bytes[0], bytes[1]]);
...
```
- **What:** lê quatro campos consecutivos em LE.
- **Why here:** é a única leitura do cabeçalho; manter o layout num lugar só evita divergência
  com `para_bytes` (`L67-L70`).
- **Assumes:** produtor e consumidor usam a mesma versão de layout; o teste de ida e volta
  (`L490-L499`) cobre apenas o mesmo processo/binário.
- **Establishes:** valores crus, sem semântica.
- **Depended on by:** `corpo`, que aplica versão/tipo/tamanho (`L236-L262`).

**Cross-Function Dependencies:**
- Callee: nenhuma.
- Callers: `corpo` (`crates/protocolo/src/lib.rs:L237`), via `decodificar_pedido` e
  `decodificar_resposta` (`L452-L457`, `L465-L470`).
- Shared state: nenhum.
- Invariant coupling: o comprimento mínimo aqui é a base de `bytes.len() - CABECALHO_LEN`
  em `corpo` (`L251`); se `CABECALHO_LEN` mudar, os dois mudam juntos.

**Open Questions:**
- Não há campo de flags nem de comprimento de cabeçalho variável; a versão do protocolo é
  carregada tanto no cabeçalho (`L58`) quanto na constante `VERSAO` (`L12`). Como um
  cabeçalho de versão futura com layout diferente seria distinguido antes de ler `tamanho`?
  Hoje qualquer versão diferente é rejeitada em `corpo` (`L238-L243`), mas o layout é lido
  antes da checagem.
