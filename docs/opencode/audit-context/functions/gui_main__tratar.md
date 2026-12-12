<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/gui_main__tratar.md fixes: - deps: ../DOSSIER.md -->
## `tratar` em crates/gui/src/main.rs (L1147-L1381)

**Purpose:** aplicar uma resposta do renderizador ao estado da UI. É o ponto mais complexo da
fronteira: distribui bitmaps, texto, achados e erros, mantendo (ou não) a contabilidade de
ids/pendências.

**Inputs & Assumptions:**
- `resultado` (`Resultado`): `{ id, geracao_busca, resposta: Result<...> }`
  (`crates/gui/src/main.rs:L76-L80`), vindo do worker via `escutar`.
- Pré-condição: a resposta já foi validada por `decodificar_resposta` e o fd, se houver, é
  do renderizador.
- Implícita: `resultado.id` é o id de um pedido registrado em `tempos` e em um dos mapas
  (`ids_tamanho`, `tile_ids`, `miniatura_ids`) ou é `id_selecao`.
- Implícita: a escala atual é a mesma do pedido, para a chave de cache do tile (`L1226`).
- Implícita: `pagina` é índice de documento (0-based) e `slots` pode ter menos que
  `paginas` (limite de 2 000, `L706`); os acessos usam `get`, então índice fora é `None`.

**Outputs & Effects:**
- Em `Err`: `vivo=false`, `kill`+`wait` no filho, status de erro; **não** limpa mapas nem
  zera `doc` (`L1148-L1161`).
- Em `Tamanho`: grava `slot.tamanho`, redimensiona, chama `atualizar_visivel`.
- Em `Tile`: valida fd, copia bitmap, insere no cache, mostra; decrementa pendências.
- Em `TextoSelecionado`: valida id, lê/sanitiza texto, opcionalmente copia.
- Em `Achados`: atualiza destaques/contadores, respeitando geração de busca.
- Em `Miniatura`: copia bitmap e atualiza a imagem.
- Em `Erro`: só telemetria e status; não mexe em pendências.
- Em `Pagina`/`Aberto`: ignora (`L1347`, `L1379`).

**Block-by-Block:**

```rust
// L1148-L1162
let (resposta, fd) = match resultado.resposta {
    Ok(v) => v,
    Err(e) => { self.vivo.set(false); ... kill/wait ... status; return; }
};
```
- **What:** qualquer falha do worker mata o renderizador para a GUI.
- **Why here:** sem ressincronização, uma falha de transporte/protocolo torna o canal
  inutilizável.
- **Assumes:** a única causa de `Err` é morte/timeout/protocolo; não há erro de aplicação
  nesse caminho.
- **Establishes:** `vivo=false` e filho morto; mapas ficam como estão.
- **Depended on by:** guardas de `vivo` nos pedidos.

```rust
// L1164-L1195 (Tamanho)
let indice = self.ids_tamanho.borrow_mut().remove(&resultado.id);
let Some(indice) = indice else { ... "tamanho" ... return; };
if indice as u32 != pagina { ... "pagina" ... return; }
slot.tamanho.set((largura, altura));
slot.dimensionar(largura as i32, altura as i32, escala);
```
- **What:** aplica dimensões ao slot correto.
- **Why here:** o mapa id→índice é a correlação; a checagem de página detecta inconsistência.
- **Assumes:** `largura`/`altura` > 0 e ≤ 16384 (protocolo); `slots` ainda tem o índice.
- **Establishes:** slot com tamanho real; `ids_tamanho` sem o id.
- **Depended on by:** `pedir_tiles` e `atualizar_visivel`.

```rust
// L1196-L1238 (Tile)
let info = self.tile_ids.borrow_mut().remove(&resultado.id);
self.tiles_pendentes.set(...saturating_sub(1));
let Some((indice, tx, ty)) = info else { ... "tile" ... return; };
let Some(fd) = fd else { return; };
if let Ok((bytes, _)) = ler_bitmap(fd, largura, altura, stride) {
    ... cache.inserir((pagina, milesimos(escala_atual), tx, ty), ...);
    slot.pedidos.remove(&(tx, ty)); slot.mostrar(tx, ty, &textura);
}
self.atualizar_visivel();
```
- **What:** transforma o fd em textura, guarda no cache e mostra no slot.
- **Why here:** o cache evita re-render; `pedidos` evita duplicata.
- **Assumes:** `tile_ids` tem o id; `fd` presente; bitmap válido; a página/escala atuais são
  as do pedido.
- **Establishes:** tile exibido; pendência decrementada; `pedidos` limpo **só no sucesso**.
- **Depended on by:** `atualizar_visivel`/`pedir_tiles`.

```rust
// L1239-L1286 (TextoSelecionado)
if resultado.id != self.id_selecao.get() { ... "selecao" ... return; }
if tamanho == 0 { clear; status; return; }
let Some(fd) = fd else { status "texto chegou sem descritor"; return; };
match ler_texto_selado(fd, tamanho) { Ok(limpo) => { ...; if copiar_ao_chegar.take() { copiar_selecao } ... } Err(e) => status }
```
- **What:** aplica o texto ao estado e, se pedido, copia.
- **Why here:** a seleção é interativa; o id garante que só a última vale.
- **Assumes:** `tamanho` é o declarado e o fd corresponde; `ler_texto_selado` valida.
- **Establishes:** `texto_selecionado` atualizado ou mensagem de erro.
- **Depended on by:** `copiar_selecao` e o atalho Ctrl+C.

```rust
// L1287-L1346 (Achados)
if resultado.geracao_busca != Some(self.geracao_busca_ui.get()) { ... "busca" ... return; }
let buscadas = self.paginas_buscadas.get().saturating_add(1); ...
if total > 0 { paginas_com_achados += 1; ocorrencias_totais += total;
    if let Some(slot) = slots.get(pagina as usize) { *slot.achados_pt.borrow_mut() = retangulos; draw; }
    ... css/label ...
}
if buscadas >= total_doc { telemetria BuscaConcluida } ...
```
- **What:** contabiliza e desenha achados.
- **Why here:** a busca é por página; cada resposta soma uma página buscada.
- **Assumes:** uma resposta `Achados` por página por geração; `total` é a contagem real;
  `pagina` é índice válido.
- **Establishes:** destaques e resumo; conclusão quando todas as páginas responderam.
- **Depended on by:** a UI de busca.

```rust
// L1348-L1372 (Miniatura)
let indice = self.miniatura_ids.borrow_mut().remove(&resultado.id);
let (Some(indice), Some(fd)) = (indice, fd) else { return; };
if let Ok((bytes, _)) = ler_bitmap(...) { ... set_paintable ... }
```
- **What:** aplica a miniatura.
- **Why here:** o painel carrega sob demanda; o mapa id→índice correlaciona.
- **Assumes:** bitmap válido; `miniaturas` tem o índice.
- **Establishes:** imagem atualizada; id removido.
- **Depended on by:** o painel.

```rust
// L1373-L1378 (Erro)
Resposta::Erro { codigo } => {
    ... RenderErro { codigo } ...
    self.status.set_text(&format!("renderizador recusou (código {codigo})"));
}
```
- **What:** mostra o código e não faz mais nada.
- **Why here:** não há informação de qual pedido falhou.
- **Assumes:** o erro é informativo; a GUI pode continuar.
- **Establishes:** status; **não** remove ids nem decrementa pendências.
- **Depended on by:** nenhum, o que é o problema (ver questões).

**Cross-Function Dependencies:**
- Callees: `ler_bitmap` (`L604-L625`), `ler_texto_selado` (`L627-L646`), `textura_memoria`
  (`L588-L602`), `copiar_selecao` (`L857-L878`), `atualizar_visivel` (`L973-L1033`).
- Callers: `escutar` (`L655`).
- Shared state: `tempos`, `ids_tamanho`, `tile_ids`, `miniatura_ids`, `tiles_pendentes`,
  `slots`, `cache`, `texto_selecionado`, `id_selecao`.
- Invariant coupling: cada id deve ser removido do mapa correspondente exatamente uma vez;
  `Erro` quebra isso para o pedido que falhou.

**Open Questions:**
- `Resposta::Erro` não limpa `slot.pedidos`, `tiles_pendentes`, `ids_tamanho` nem
  `miniaturas_pedidas`. O pedido não é refeito; após 32 erros de tile, `MAX_TILES_PENDENTES`
  bloqueia novos tiles (`L1109-L1111`); o spinner pode ficar preso (`L1606-L1609`).
- Falha em `ler_bitmap` em `Tile` também não remove `slot.pedidos` (só o sucesso remove,
  `L1231`), então o tile não é re-solicitado.
- Falta de `fd` em `Tile` retorna sem limpar `pedidos` (`L1217-L1219`).
- `Achados` confia em `total` para os contadores; um `total` inflado é aceito até 100 000
  (`crates/protocolo/src/lib.rs:L429-L431`) e somado em `ocorrencias_totais`.
- O cache do tile usa `milesimos(self.escala_atual())` no momento da chegada, não a escala
  do pedido (`L1226`); hoje `definir_escala` limpa `tile_ids` (`L1572-L1574`), então a
  resposta antiga é descartada, mas a chave depende dessa limpeza.
- `Resposta::Pagina` é ignorada; se o renderizador responder `Pagina` a um `Renderizar`, a
  GUI não usa nem libera nada explicitamente (o fd cai no `Drop`).
