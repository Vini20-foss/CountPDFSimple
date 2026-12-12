<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/gui_main__pedir_selecao_texto.md fixes: - deps: ../DOSSIER.md -->
## `pedir_selecao_texto` em crates/gui/src/main.rs (L833-L855)

**Purpose:** pedir ao renderizador o texto de um retângulo selecionado. É o início do fluxo
de cópia de texto.

**Inputs & Assumptions:**
- `pagina` (`u32`): índice da página do slot arrastado.
- `r` (`RetanguloPt`): retângulo em pontos, calculado no gesto como `pixel / escala`
  (`L765-L800`).
- Pré-condições verificadas: `vivo` (`L834-L836`); `doc` existe (`L843-L846`).
- Implícita: `r` é finito, não negativo e ordenado; o gesto garante `min/max` e `max(0.0)`
  (`L789-L800`), mas **não** limita a 16384 pt.
- Implícita: a escala usada no cálculo é a atual (`L794`); se o zoom mudar no meio, o
  retângulo é interpretado na escala nova.

**Outputs & Effects:**
- Novo id, `id_selecao = id`, `tempos[id] = agora`, telemetria, `copiar_ao_chegar = false`.
- Envia `Comando::SelecionarTexto`.
- Erro de envio e ausência de `doc` após o registro deixam estado parcial.

**Block-by-Block:**

```rust
// L834-L842
if !self.vivo.get() { return; }
let id = self.novo_id();
self.id_selecao.set(id);
self.tempos.borrow_mut().insert(id, Instant::now());
self.sombra.registrar(SelecaoIniciada { pagina });
self.copiar_ao_chegar.set(false);
```
- **What:** registra a nova seleção e invalida a anterior.
- **Why here:** o id é o token que `tratar` usa para descartar respostas de seleções
  antigas.
- **Assumes:** não há outra seleção em voo que precise ser cancelada; a antiga será
  descartada por id.
- **Establishes:** `id_selecao` corrente.
- **Depended on by:** o handler de `TextoSelecionado` e o atalho Ctrl+C.

```rust
// L843-L854
let mut guarda = self.doc.borrow_mut();
let Some(doc) = guarda.as_mut() else { return; };
let _ = doc.comandos.send(Comando::SelecionarTexto { id, pagina, x1_pt: r.x1, ... });
```
- **What:** envia o retângulo em pontos.
- **Why here:** o renderizador trabalha em pontos do PDF, não em pixels de tela.
- **Assumes:** o retângulo passa em `validar_pedido` (`r <= 16384`); se não, o worker falha
  na codificação e a GUI mata o renderizador (`L389-L390`, `L1148-L1161`).
- **Establishes:** pedido de texto pendente.
- **Depended on by:** a resposta e a cópia.

**Cross-Function Dependencies:**
- Callees: `novo_id`, `mpsc::Sender::send`.
- Callers: `connect_drag_end` (`L824-L826`).
- Shared state: `id_selecao`, `tempos`, `copiar_ao_chegar`.
- Invariant coupling: `tratar` exige `resultado.id == id_selecao` (`L1246`); uma nova
  seleção substitui o id e a antiga é descartada.

**Open Questions:**
- Para páginas maiores que 16384 pt, arrastar na região além do teto gera um retângulo que
  `codificar_pedido` rejeita (`crates/protocolo/src/lib.rs:L334-L335`). O worker devolve
  `Err`, `tratar` mata o renderizador. Não há clamp na GUI.
- Se `doc` for `None` depois de `id_selecao` ser setado, Ctrl+C acha que há seleção pendente
  (`L860-L862`) e nunca recebe resposta.
- Não há cancelamento explícito da seleção anterior; a resposta antiga é descartada, mas o
  renderizador ainda a processa.
