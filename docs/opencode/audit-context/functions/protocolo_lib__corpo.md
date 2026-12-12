<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/protocolo_lib__corpo.md fixes: - deps: ../DOSSIER.md -->
## `corpo` em crates/protocolo/src/lib.rs (L236-L262)

**Purpose:** validar o envelope de um quadro recebido e devolver `(id, corpo)`. É a barreira
que separa bytes do socket de uma mensagem tipada; sem ela, `postcard::from_bytes` receberia
bytes sem versão/tipo/tamanho conferidos.

**Inputs & Assumptions:**
- `bytes` (`&[u8]`): quadro completo vindo de `receber`, não confiável
  (`crates/gui/src/main.rs:L394`, `crates/render/src/servidor.rs:L129-L137`).
- `tipo_esperado` (`u16`): escolhido pelo chamador (`TIPO_PEDIDO`/`TIPO_RESPOSTA`), confiável.
- Pré-condições verificadas: `len >= 12` (via `de_bytes`, `L237`); `versao == VERSAO`
  (`L238-L243`); `tipo == tipo_esperado` (`L244-L249`); `tamanho declarado == len - 12`
  (`L250-L257`); `declarado <= MAX_MENSAGEM` (`L258-L260`).
- Implícita: o buffer do receptor tem exatamente `12 + MAX_MENSAGEM` e o kernel já sinalizou
  truncamento antes (`crates/transporte/src/lib.rs:L137-L142`).

**Outputs & Effects:**
- `Ok((id, &bytes[12..]))`: id cru e corpo sem cópia (`L261`).
- `Err(Curto | Versao | Tipo | TamanhoInvalido | MensagemGrande)`.
- Não altera estado.

**Block-by-Block:**

```rust
// L237-L249
let cabecalho = Cabecalho::de_bytes(bytes)?;
if cabecalho.versao != VERSAO { ... }
if cabecalho.tipo != tipo_esperado { ... }
```
- **What:** rejeita versão e tipo antes de qualquer decodificação de corpo.
- **Why here:** impede que um `Pedido` seja interpretado como `Resposta` e vice-versa; os
  dois enums usam o mesmo codec e um byte de variante poderia decodificar no outro tipo.
- **Assumes:** a versão é global e única (`VERSAO = 1`, `L12`); não há negociação.
- **Establishes:** só corpos do tipo esperado chegam ao codec.
- **Depended on by:** `decodificar_pedido`/`decodificar_resposta` (`L453`, `L466`).

```rust
// L250-L260
let declarado = cabecalho.tamanho as usize;
let real = bytes.len() - CABECALHO_LEN;
if declarado != real { ... }
if declarado > MAX_MENSAGEM { ... }
```
- **What:** exige que o tamanho declarado descreva exatamente os bytes recebidos e respeite o
  teto.
- **Why here:** o comprimento do datagrama SEQPACKET já foi limitado pelo kernel; esta
  checagem impede que um quadro curto declare mais e que um quadro maior seja processado.
- **Assumes:** o receptor passou exatamente uma mensagem, não um fluxo concatenado
  (SEQPACKET preserva fronteira, `crates/transporte/src/lib.rs:L18-L23`).
- **Establishes:** `&bytes[12..]` tem exatamente `declarado` bytes e ≤ 64 KiB.
- **Depended on by:** `postcard::from_bytes` em `L454`/`L467` e os buffers dos dois lados.

**Cross-Function Dependencies:**
- Callee `Cabecalho::de_bytes` (`L237`): precisa garantir `len >= 12` antes da subtração.
- Callers `decodificar_pedido` (`L452-L457`) e `decodificar_resposta` (`L465-L470`): assumem
  que o slice devolvido é o corpo inteiro e que o id é o do pedido.
- Shared state: nenhum.
- Invariant coupling: `MAX_MENSAGEM` também é usado em `quadro` (`L221`) e nos buffers
  (`crates/gui/src/main.rs:L392`, `crates/render/src/servidor.rs:L126`). Se um lado aumentar o
  teto sem o outro, a mensagem é truncada e vira erro fatal.

**Open Questions:**
- `postcard::from_bytes` não exige consumir todo o slice (confirmado em
  `postcard-1.1.3/src/de/mod.rs:L12-L18`: não há `finalize`/checagem de sobra). Um corpo com
  bytes extras depois de uma mensagem válida decodifica com sucesso. O envelope garante
  tamanho, mas não codificação canônica. Nada no protocolo exige que a codificação seja
  canônica: `nothing found`.
- `tamanho` é `u32` e o corpo máximo é 64 KiB, então não há risco de wrap; a coerção
  `as usize` é segura em 32/64 bits. Não há checagem de `bytes.len()` acima do buffer porque
  o chamador entrega o slice já limitado.
