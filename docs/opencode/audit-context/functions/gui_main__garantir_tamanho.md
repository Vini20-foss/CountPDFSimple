<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/gui_main__garantir_tamanho.md fixes: - deps: ../DOSSIER.md -->
## `garantir_tamanho` em crates/gui/src/main.rs (L1035-L1064)

**Purpose:** pedir ao renderizador o tamanho de uma página que ainda não o tem, uma vez por
página. É o pré-requisito de `pedir_tiles`.

**Inputs & Assumptions:**
- `indice`: índice do slot.
- Pré-condições verificadas: `vivo` (`L1036-L1038`); slot existe e `tamanho.0 == 0`
  (`L1039-L1047`); nenhum pedido em voo para o mesmo índice (`L1048-L1050`).
- Implícita: `doc` existe quando `vivo` é true; o `guard` é pego depois de criar id/mapa
  (`L1054-L1057`).
- Implícita: o id é único e será devolvido em `Resposta::Tamanho` com a mesma `pagina`.

**Outputs & Effects:**
- Envia `Comando::Tamanho { id, pagina: indice, escala: doc.escala }`.
- Registra `tempos[id]` e `ids_tamanho[id] = indice`.
- Não envia se já há tamanho ou pedido pendente.
- Erro de envio é ignorado (`let _ =`).

**Block-by-Block:**

```rust
// L1039-L1050
let ja_tem = slot.map(|s| s.tamanho.get().0 > 0).unwrap_or(false);
if ja_tem { return; }
if self.ids_tamanho.borrow().values().any(|v| *v == indice) { return; }
```
- **What:** evita pedido duplicado.
- **Why here:** `atualizar_visivel` pode chamar várias vezes no mesmo quadro.
- **Assumes:** `tamanho.0 > 0` significa “já recebido”; `ids_tamanho` contém todos os
  pendentes.
- **Establishes:** no máximo um pedido por página.
- **Depended on by:** a próxima chamada e `tratar`.

```rust
// L1051-L1062
let id = self.novo_id();
self.tempos.borrow_mut().insert(id, Instant::now());
self.ids_tamanho.borrow_mut().insert(id, indice);
let Some(doc) = ... else { return; };
doc.comandos.send(Comando::Tamanho { id, pagina: indice as u32, escala: doc.escala });
```
- **What:** registra e envia.
- **Why here:** o id liga a resposta ao índice; a escala do documento é a mesma usada no
  render.
- **Assumes:** `doc` existe; se não, o id fica órfão nos mapas.
- **Establishes:** pedido pendente rastreável.
- **Depended on by:** `tratar` (remove e aplica).

**Cross-Function Dependencies:**
- Callees `novo_id`, `mpsc::Sender::send`.
- Callers: `atualizar_visivel` (`L1001`).
- Shared state: `ids_tamanho`, `tempos`.
- Invariant coupling: `tratar` só remove o id ao receber `Tamanho`; um `Erro` deixa o id no
  mapa e bloqueia novos pedidos para sempre (`L1048-L1050`).

**Open Questions:**
- Se o renderizador responder `Resposta::Erro` (página inválida, geometria), o id permanece
  em `ids_tamanho`; a página nunca recebe tamanho, o spinner pode ficar preso
  (`L1606-L1609`) e nenhuma nova tentativa é feita. É uma escolha de “não insistir” ou um
  vazamento de estado?
- Se `doc` for `None` mas `vivo` true (transição), o id fica órfão; a combinação não deveria
  ocorrer, mas nada impede.
