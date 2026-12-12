<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/render_servidor__bitmap.md fixes: - deps: ../DOSSIER.md -->
## `bitmap` em crates/render/src/servidor.rs (L76-L101)

**Purpose:** rasterizar uma página inteira num `memfd` selado. É o caminho de `Renderizar` e
`Miniatura`.

**Inputs & Assumptions:**
- `page` (`&poppler::Page`): página válida do documento aberto.
- `largura`, `altura` (`i32`): já passaram por `dimensoes` (`L182-L193`, `L224-L230`), então
  estão em 1..=16384 e o produto *4 ≤ 256 MiB.
- `escala` (`f64`): > 0 e finita, já validada.
- Implícita: `stride = largura*4` cabe em `i32` (≤ 65536) e `bytes` em `usize`.
- Implícita: cairo `ARgb32` em little-endian corresponde a B8g8r8a8 pré-multiplicado, que é o
  formato que a GUI usa (`crates/gui/src/main.rs:L595-L601`).

**Outputs & Effects:**
- `Ok(Memfd)` selado, de exatamente `stride*altura` bytes.
- `Err` de memfd, mapeamento, cairo ou selagem.
- Efeitos: aloca o memfd, pinta fundo branco, renderiza a página e sela.

**Block-by-Block:**

```rust
// L77-L88
let stride = largura * 4;
let bytes = stride as usize * altura as usize;
let mem = Memfd::criar(c"pagina", bytes)?;
let mapeamento = mem.mapear_para_escrita()?;
let superficie = ImageSurface::create_for_data(mapeamento, ARgb32, largura, altura, stride)?;
```
- **What:** cria o buffer e a superfície cairo sobre ele.
- **Why here:** evita uma cópia extra; cairo escreve direto no memfd.
- **Assumes:** `create_for_data` aceita o mapeamento mutável e mantém a vida dele; o
  `Mapeamento` é movido para a superfície (`L54-L60` no tile, idem aqui) e devolvido no drop.
- **Establishes:** superfície de tamanho exato, ainda gravável.
- **Depended on by:** o desenho e o selo.

```rust
// L89-L99
contexto.set_source_rgb(1,1,1); contexto.paint();
contexto.scale(escala, escala);
page.render(&contexto);
drop(superficie);
mem.selar()?;
```
- **What:** pinta fundo, aplica escala e renderiza; derruba a superfície antes de selar.
- **Why here:** fundo branco evita transparência inesperada; `drop` antes do selo é
  obrigatório porque `F_SEAL_WRITE` falha com mapeamento gravável vivo (`L90`).
- **Assumes:** `page.render` não mantém referência à superfície após retornar; cairo
  pré-multiplica o que foi desenhado.
- **Establishes:** bitmap completo e imutável.
- **Depended on by:** `Resposta::Pagina`/`Miniatura` e a validação do consumidor.

**Cross-Function Dependencies:**
- Callees `Memfd::criar`/`mapear_para_escrita`/`selar`
  (`crates/transporte/src/lib.rs:L175-L197`, `L208-L228`, `L254-L261`),
  `cairo::ImageSurface::create_for_data`, `Page::render`.
- Callers: braço `Renderizar` (`L194-L200`), braço `Miniatura` (`L231-L237`).
- Shared state: nenhum.
- Invariant coupling: `stride` e dimensões declaradas na resposta precisam bater com o
  tamanho real do memfd; a GUI verifica (`crates/gui/src/validacao.rs:L65-L70`).

**Open Questions:**
- `largura * 4` é `i32`; com o teto de 16384 não há overflow, mas a pré-condição não é
  local. Um chamador novo com valor maior estouraria antes de `dimensoes`.
- O fundo é branco fixo; PDFs com página escura ou transparência são normalizados. É uma
  decisão de produto, não uma premissa documentada.
- `page.render` retorna `()`; erros internos do poppler não são observáveis aqui.
