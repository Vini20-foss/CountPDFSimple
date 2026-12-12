<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/gui_main__pedir_tiles.md fixes: - deps: ../DOSSIER.md -->
## `pedir_tiles` em crates/gui/src/main.rs (L1066-L1137)

**Purpose:** decidir quais ladrilhos da página visível faltam e pedi-los ao worker. É o
planejador de renderização incremental.

**Inputs & Assumptions:**
- `indice`: índice do slot (página).
- `topo`, `base`: faixa vertical visível na rolagem; `h0`, `largura_vp`: posição/largura
  horizontal visível.
- Pré-condições verificadas: `vivo` (`L1067-L1069`); `pw/ph` do slot > 0
  (`L1071-L1079`); limite global de pendentes (`L1109-L1111`); tile ausente no slot e no
  cache (`L1102-L1108`); pedido não duplicado no slot (`L1112-L1114`).
- Implícitas: `slot.tamanho` veio de `Tamanho` e corresponde à escala atual; `offset_pagina`
  reflete as alturas dos slots.
- Implícita: `TILE`/`TILE_MARGEM` (512/256) são menores que uma página típica.

**Outputs & Effects:**
- Envia até `MAX_TILES_PENDENTES` comandos `Tile`; registra id→(índice,tx,ty) e tempo;
  incrementa pendências; marca `(tx,ty)` em `slot.pedidos`.
- Não envia se não houver tile faltando.
- Efeitos: tráfego no worker; estado de pendências.

**Block-by-Block:**

```rust
// L1080-L1092
let inicio = self.offset_pagina(indice);
let ly0 = (topo - inicio).max(0.0) as u32;
let ly1 = ((base - inicio).max(0.0) as u32).saturating_add(TILE_MARGEM).min(ph);
let lx0 = h0.max(0.0) as u32;
let lx1 = ((h0 + largura_vp).max(0.0) as u32).saturating_add(TILE_MARGEM).min(pw);
let tx0 = lx0 / TILE; ...
```
- **What:** converte a janela visível em faixa de tiles, com margem.
- **Why here:** pedir só o visível mais uma borda evita renderizar a página inteira.
- **Assumes:** `topo/base` e `h0/largura_vp` estão em coordenadas de conteúdo; `pw/ph` são o
  tamanho do slot na escala atual.
- **Establishes:** faixas `tx0..=tx1`, `ty0..=ty1` dentro da página.
- **Depended on by:** o laço de pedidos.

```rust
// L1095-L1108
for ty in ty0..=ty1 { for tx in tx0..=tx1 {
    let chave = (indice as u32, escala_m, tx, ty);
    if slot.tiles.contains_key(&(tx, ty)) { continue; }
    if let Some(textura) = self.cache.obter(chave) { slot.mostrar(tx, ty, &textura); continue; }
```
- **What:** pula o que já está na tela ou no cache.
- **Why here:** evita tráfego e trabalho de render.
- **Assumes:** a chave com escala em milésimos distingue zoom; `slot.tiles` reflete o que
  está montado.
- **Establishes:** só tiles ausentes seguem para pedido.
- **Depended on by:** a inserção no cache e o pedido.

```rust
// L1109-L1133
if self.tiles_pendentes.get() >= MAX_TILES_PENDENTES { return; }
if !slot.pedidos.borrow_mut().insert((tx, ty)) { continue; }
let id = self.novo_id(); ...
let x = tx * TILE; let y = ty * TILE;
doc.comandos.send(Comando::Tile { id, pagina: indice as u32, escala: doc.escala,
    x, y, largura: TILE.min(pw - x), altura: TILE.min(ph - y) });
```
- **What:** registra o pedido e envia.
- **Why here:** o limite global protege o renderizador e a fila; `pedidos` evita duplicata
  enquanto a resposta não chega.
- **Assumes:** `x < pw` e `y < ph` para que `pw - x`/`ph - y` não estourem; decorre de
  `tx1 = (lx1-1)/TILE` com `lx1 <= pw`.
- **Establishes:** no máximo 32 tiles em voo; marco por tile.
- **Depended on by:** `tratar` (remove marco no sucesso) e `atualizar_visivel`.

**Cross-Function Dependencies:**
- Callees: `offset_pagina` (`L689-L697`), `milesimos` (`L378-L380`), `Cache::obter`
  (`L117-L123`), `Slot::mostrar` (`L278-L292`), `novo_id`.
- Callers: `atualizar_visivel` (`L1000-L1003`).
- Shared state: `tiles_pendentes`, `tile_ids`, `tempos`, `slot.pedidos`, cache.
- Invariant coupling: todo id inserido em `tile_ids` deve ser removido em `tratar`; todo
  `(tx,ty)` inserido em `pedidos` deve ser removido no sucesso. `Erro`/falha de bitmap
  quebram a segunda parte.

**Open Questions:**
- Se `h0` for maior que `pw` (rolagem horizontal além do conteúdo), `tx0 > tx1` e o laço não
  roda; não há reset de `pedidos` antigos.
- O limite de 32 é global, não por página; uma página com muitos tiles pode monopolizar a
  fila enquanto outra espera.
- `lote` de pedidos é serial no worker; tiles de páginas distantes ainda são renderizados se
  já enfileirados (radar R-21).
- `pw - x` depende de `tx1` calculado com `saturating_sub(1)`; se `lx1 == 0`, `tx1` fica 0 e
  `tx0..=0` pode pedir um tile com `largura = 0`? `lx1 = 0` só se `pw == 0`, mas o guard
  `pw == 0` já retornou (`L1077-L1079`).
