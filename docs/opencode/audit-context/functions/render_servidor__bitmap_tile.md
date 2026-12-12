<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/render_servidor__bitmap_tile.md fixes: - deps: ../DOSSIER.md -->
## `bitmap_tile` em crates/render/src/servidor.rs (L42-L74)

**Purpose:** rasterizar um recorte da página num memfd do tamanho do tile. É o caminho de
`Tile` (rolagem/zoom por ladrilhos).

**Inputs & Assumptions:**
- `page`: página válida.
- `x`, `y` (`i32`): origem do recorte em pixels da página escalada; o chamador já fez
  `min(pagina_largura)` e converteu de `u32` (`L303-L305`), então 0 ≤ x ≤ página_largura.
- `largura`, `altura` (`i32`): 1..=1024 após o clamp de página (`L305-L310`); o pedido já
  veio ≤ 1024 (`crates/protocolo/src/lib.rs:L315-L319`).
- `escala` (`f64`): a mesma usada para calcular as dimensões da página.
- Implícita: o canvas do tile é a região `[x, x+largura) × [y, y+altura)` da página
  escalada.

**Outputs & Effects:**
- `Ok(Memfd)` selado de `largura*4*altura` bytes.
- `Err` de memfd/mapeamento/cairo/selo.
- Efeitos: memfd preenchido com branco e o recorte desenhado.

**Block-by-Block:**

```rust
// L50-L60
let stride = largura * 4;
let bytes = stride as usize * altura as usize;
let mem = Memfd::criar(c"tile", bytes)?;
let mapeamento = mem.mapear_para_escrita()?;
let superficie = ImageSurface::create_for_data(mapeamento, ARgb32, largura, altura, stride)?;
```
- **What:** buffer e superfície do tamanho do tile.
- **Why here:** o memfd carrega só o recorte, não a página.
- **Assumes:** `largura*altura*4` cabe em `usize`; com ≤1024, sim.
- **Establishes:** superfície local.
- **Depended on by:** o desenho.

```rust
// L62-L70
contexto.set_source_rgb(1,1,1); contexto.paint();
contexto.translate(-f64::from(x), -f64::from(y));
contexto.scale(escala, escala);
page.render(&contexto);
```
- **What:** desloca a origem da página para o canto do tile, escala e renderiza.
- **Why here:** permite usar a mesma `page.render` da página inteira, deixando o cairo
  recortar o que cai fora da superfície.
- **Assumes:** a ordem `translate` → `scale` resulta em `p_device = escala*p_página - (x,y)`;
  em cairo, `translate` altera o CTM do espaço do usuário e `scale` multiplica depois, então
  a composição é a esperada (`L67-L68`).
- **Establishes:** pixels do tile alinhados com a página inteira na mesma escala.
- **Depended on by:** a montagem no `GtkFixed` (`crates/gui/src/main.rs:L278-L292`).

```rust
// L71-L73
drop(superficie);
mem.selar()?;
```
- **What:** derruba a superfície e sela.
- **Why here:** `F_SEAL_WRITE` exige ausência de mapeamento gravável.
- **Assumes:** o contexto e a superfície não sobrevivem ao bloco (`L62-L70`).
- **Establishes:** tile imutável.
- **Depended on by:** a resposta e a validação do consumidor.

**Cross-Function Dependencies:**
- Callers: braço `Tile` (`L311-L324`).
- Callees: `Memfd::*`, `ImageSurface::create_for_data`, `Page::render`.
- Shared state: nenhum.
- Invariant coupling: o chamador declara `stride: largura*4` e `pagina_largura/altura` na
  resposta (`L328-L337`); o consumidor valida o bitmap mas ignora `pagina_*`.

**Open Questions:**
- O recorte usa a página inteira no contexto com clipping implícito da superfície. O custo
  de renderização pode ser proporcional ao conteúdo da página, não ao tile, dependendo do
  poppler. Não há medição aqui.
- `x`/`y` são `i32` após clamp; a conversão de `u32` é segura porque o clamp usa
  `pagina_largura ≤ 16384`. Fora do chamador, a pré-condição não é verificada.
- Não há garantia de que `largura`/`altura` do tile correspondam ao pedido original: o clamp
  pode reduzi-las na borda da página (`L305-L306`), e a GUI posiciona o tile em
  `(tx*TILE, ty*TILE)` com o tamanho real da textura (`crates/gui/src/main.rs:L287-L290`).
