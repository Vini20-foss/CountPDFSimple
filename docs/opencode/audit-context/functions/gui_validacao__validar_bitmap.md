<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/gui_validacao__validar_bitmap.md fixes: - deps: ../DOSSIER.md -->
## `validar_bitmap` em crates/gui/src/validacao.rs (L55-L76)

**Purpose:** conferir a mensagem de bitmap contra o descritor real antes de mapear. É a
segunda barreira (a primeira é `decodificar_resposta`), e a única que compara com o `fstat`.

**Inputs & Assumptions:**
- `largura`, `altura`, `stride` (`u32`): da `Resposta`, não confiáveis; já passaram por
  `validar_resposta` (`crates/protocolo/src/lib.rs:L365-L398`).
- `selos` (`i32`): de `F_GET_SEALS` no fd (`crates/gui/src/main.rs:L618`).
- `tamanho` (`u64`): `metadata().len()` do fd (`crates/gui/src/main.rs:L611-L614`), confiável
  como observação do kernel.
- Pré-condições verificadas: dimensões em 1..=`MAX_LADO_PX` (`L62-L64`);
  `stride == largura*4` (`L65-L67`); `tamanho == stride*altura` e ≤ `MAX_BITMAP_BYTES`
  (`L68-L71`); selos contêm `SELOS_BITMAP` (`L72-L74`).
- Implícita: o formato é ARGB32 denso, 4 bytes/pixel; não há padding.
- Implícita: um memfd selado não muda de tamanho nem conteúdo depois do `fstat`.

**Outputs & Effects:**
- `Ok(())` ou `ErroPagina::Dimensao|Stride|Tamanho|Selos` (primeiro que falhar, nesta ordem).
- Não mapeia, não lê conteúdo, não fecha o fd.

**Block-by-Block:**

```rust
// L62-L67
if largura == 0 || altura == 0 || largura > MAX_LADO_PX || altura > MAX_LADO_PX { Dimensao }
if stride != largura * 4 { Stride }
```
- **What:** valida dimensões e densidade do stride.
- **Why here:** antes da multiplicação, para que `largura*4` não estoure; e antes de comparar
  tamanho, para que a conta esperada faça sentido.
- **Assumes:** `MAX_LADO_PX` é o mesmo teto do protocolo (`crates/protocolo/src/lib.rs:L30`).
- **Establishes:** `stride*altura` é calculável sem overflow em `u64`.
- **Depended on by:** a checagem de tamanho.

```rust
// L68-L74
let esperado = u64::from(stride) * u64::from(altura);
if tamanho != esperado || tamanho > MAX_BITMAP_BYTES { Tamanho }
if selos & SELOS_BITMAP != SELOS_BITMAP { Selos }
```
- **What:** exige tamanho real exatamente igual ao declarado e limites, depois exige selos.
- **Why here:** o tamanho é o que impede mapear menos/mmais do que a GUI vai ler; os selos
  garantem que o conteúdo não muda depois.
- **Assumes:** `metadata().len()` é o tamanho do objeto mapeável; selos são superset.
- **Establishes:** mapeamento de exatamente `stride*altura` bytes, imutável.
- **Depended on by:** `ler_bitmap` (`crates/gui/src/main.rs:L619-L624`) e
  `textura_memoria` (`L588-L602`).

**Cross-Function Dependencies:**
- Callers: `ler_bitmap` (`crates/gui/src/main.rs:L619`).
- Callees: nenhuma.
- Shared state: nenhum.
- Invariant coupling: `validar_resposta` já garantiu `stride == largura*4` e
  `stride*altura <= MAX_BITMAP_BYTES`; esta função repete e adiciona o tamanho real. As duas
  precisam concordar.

**Open Questions:**
- Não verifica que o fd é `memfd` — apenas que tem os selos. `F_GET_SEALS` já falha em tipos
  que não suportam selo, então a premissa é razoável, mas indireta.
- Não verifica a origem do fd (só o socketpair é peer) nem que ele corresponde ao pedido.
- `stride` pode ser 0 se `largura` for 0? A checagem de dimensão vem antes, então não.
- A ordem das checagens faz `Dimensao` prevalecer sobre `Stride`/`Tamanho`; um fd enorme com
  largura 0 nunca chega ao `fstat` como erro de tamanho.
