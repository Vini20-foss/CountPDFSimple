<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/render_geometria__dimensoes.md fixes: - deps: ../DOSSIER.md -->
## `dimensoes` em crates/render/src/geometria.rs (L12-L36)

**Purpose:** converter tamanho de página em pontos para pixels na escala pedida, aplicando os
tetos de lado e de bytes antes de qualquer alocação. É a barreira aritmética do renderizador.

**Inputs & Assumptions:**
- `largura_pt`, `altura_pt` (`f64`): vêm de `poppler::Page::size()`, ou seja, do PDF — não
  confiáveis.
- `escala` (`f64`): vem do pedido, já validado pelo protocolo (`0 < e <= 64`) ou calculado
  para miniatura (`crates/render/src/servidor.rs:L223`).
- Pré-condições verificadas: todos finitos (`L17-L19`); largura/altura/escala > 0
  (`L20-L22`).
- Implícita: `ceil()` de um valor positivo finito é representável em `i64`; o teto de lado é
  aplicado antes do cast (`L23-L30`).

**Outputs & Effects:**
- `Ok((px, py))` em `i32`, ambos em 1..=`MAX_LADO_PX`, com `px*py*4 <= MAX_BITMAP_BYTES`.
- `Err(Invalida | LadoAcima | BytesAcima)`.
- Não aloca, não escreve estado.

**Block-by-Block:**

```rust
// L17-L22
if !(largura_pt.is_finite() && altura_pt.is_finite() && escala.is_finite()) { Invalida }
if largura_pt <= 0.0 || altura_pt <= 0.0 || escala <= 0.0 { Invalida }
```
- **What:** rejeita NaN/∞/zero/negativo.
- **Why here:** `ceil()` de NaN/∞ e `as i32` saturariam ou produziriam lixo; a checagem vem
  antes de qualquer aritmética.
- **Assumes:** `is_finite` cobre NaN e infinitos; `-0.0 <= 0.0` é verdadeiro e é rejeitado.
- **Establishes:** valores positivos finitos.
- **Depended on by:** o resto da função e os chamadores, que não repetem a checagem.

```rust
// L23-L30
let px = (largura_pt * escala).ceil();
let py = (altura_pt * escala).ceil();
if px > MAX_LADO_PX || py > MAX_LADO_PX { LadoAcima }
```
- **What:** escala e arredonda para cima, limitando cada lado.
- **Why here:** `ceil` garante que a página não seja cortada por arredondamento; o teto por
  lado é o primeiro filtro de tamanho.
- **Assumes:** `MAX_LADO_PX` é o teto que o protocolo aceita (`crates/protocolo/src/lib.rs:L30`).
- **Establishes:** `px`, `py` ≤ 16384 antes do cast para `i32`.
- **Depended on by:** criação do memfd e da superfície (`crates/render/src/servidor.rs:L76-L88`).

```rust
// L31-L35
let bytes = px as u64 * py as u64 * 4;
if bytes > MAX_BITMAP_BYTES { BytesAcima }
Ok((px as i32, py as i32))
```
- **What:** aplica o teto de área em bytes.
- **Why here:** o teto de lado sozinho permite 16384² = 1 GiB; o teto de bytes limita a
  256 MiB.
- **Assumes:** `px`/`py` já são ≤ 16384, então o produto em `u64` não estoura e o cast para
  `i32` é seguro.
- **Establishes:** bitmap alocável dentro do teto do protocolo.
- **Depended on by:** `bitmap`, `Tamanho`, `Tile`.

**Cross-Function Dependencies:**
- Callers: `Renderizar` (`crates/render/src/servidor.rs:L182-L193`), `Miniatura` (`L224-L230`),
  `Tamanho` (`L260-L266`), `Tile` (`L295-L302`); `render_png` (`crates/render/src/main.rs:L127-L141`).
- Callees: nenhuma.
- Shared state: nenhum.
- Invariant coupling: o consumidor recalcula `stride*altura` (`crates/protocolo/src/lib.rs:L390-L396`)
  e a GUI compara com o `fstat` (`crates/gui/src/validacao.rs:L68-L70`); os três precisam
  concordar que `stride == largura*4`.

**Open Questions:**
- `Tamanho` usa `dimensoes`, que exige `bytes <= 256 MiB`. Uma página enorme em escala
  pequena pode passar no lado e falhar em bytes, retornando `ERRO_GEOMETRIA` mesmo para um
  pedido só de tamanho (sem bitmap). É intencional?
- A conversão para `i32` depende do teto de lado; se o teto mudar para > `i32::MAX`, o cast
  satura silenciosamente.
- `Miniatura` calcula `escala = largura / largura_pt` (`crates/render/src/servidor.rs:L223`);
  se `largura_pt` for subnormal ou muito pequeno, a escala pode ser infinita; a checagem de
  `dimensoes` (`L17-L22`) rejeita, mas a divisão já ocorreu.
