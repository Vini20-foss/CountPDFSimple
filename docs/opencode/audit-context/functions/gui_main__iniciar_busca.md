<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/gui_main__iniciar_busca.md fixes: - deps: ../DOSSIER.md -->
## `iniciar_busca` em crates/gui/src/main.rs (L890-L960)

**Purpose:** iniciar uma busca textual em todas as páginas, invalidando a anterior e
enfileirando um pedido por página. É o planejador da busca.

**Inputs & Assumptions:**
- `termo_bruto` (`&str`): da entrada; `trim()` aplicado (`L891`).
- Pré-condições verificadas: termo diferente do ativo (`L892-L894`); comprimento ≤
  `MAX_TERMO_BUSCA` (`L929-L932`); documento aberto e `vivo` (`L934-L938`).
- Implícitas: `paginas()` reflete o documento; há `paginas` slots ou pelo menos índices
  válidos; o worker descarta gerações antigas (`L472-L474`).
- Implícita: o canal de comandos é unbounded; até 100 000 comandos podem ser enfileirados.

**Outputs & Effects:**
- Nova geração de busca (`geracao_busca_ui` incrementada), contadores zerados, destaques
  limpos, rótulos resetados.
- Para termo vazio/longo/sem documento: só atualiza o resumo e retorna.
- Para busca válida: `ultima_busca.store(nova_geracao)`, telemetria, `busca_inicio`, e um
  `BuscarPagina` por página com id novo.
- Não há cancelamento dos pedidos já enfileirados; o worker os descarta se a geração mudou.

**Block-by-Block:**

```rust
// L891-L923
let termo = termo_bruto.trim().to_string();
if *self.termo_busca_ativo.borrow() == termo { return; }
... nova_geracao ... contadores = 0 ...
for slot in slots { achados.clear(); queue_draw; }
... reset de css/rótulos ...
```
- **What:** reinicia o estado visual e contábil da busca.
- **Why here:** uma nova busca não deve herdar destaques nem contagens da anterior.
- **Assumes:** `rotulos_painel` e `lista` estão alinhados por índice; o laço percorre ambos.
- **Establishes:** estado limpo e geração nova.
- **Depended on by:** o processamento de `Achados`.

```rust
// L925-L938
if termo.is_empty() { resumo "Digite..."; return; }
if termo.len() > MAX_TERMO_BUSCA { resumo "Termo muito longo"; return; }
let paginas = self.paginas();
if paginas == 0 || !self.vivo.get() { resumo "Nenhum documento..."; return; }
```
- **What:** valida o termo e o documento antes de enfileirar.
- **Why here:** evita gastar 100 000 comandos com termo inválido.
- **Assumes:** `paginas()` é o total real e ≥ 1 quando há documento.
- **Establishes:** busca só com termo válido e documento vivo.
- **Depended on by:** o laço de envio.

```rust
// L944-L959
let Some(doc) = guarda.as_mut() else { return; };
doc.ultima_busca.store(nova_geracao, Relaxed);
...
for pagina in 0..paginas {
    let id = self.novo_id();
    doc.comandos.send(Comando::BuscarPagina { geracao_busca: nova_geracao, id, pagina, termo: termo.clone() });
}
```
- **What:** publica a geração e enfileira um pedido por página.
- **Why here:** a geração é o que permite ao worker pular buscas obsoletas; um id por página
  permite descartar respostas.
- **Assumes:** `doc` existe; o worker verá `ultima_busca` atualizado antes de processar os
  comandos (ordem do canal + store antes do send).
- **Establishes:** uma busca corrente com N pedidos.
- **Depended on by:** `tratar` (`Achados`) e o resumo.

**Cross-Function Dependencies:**
- Callees `novo_id`, `paginas`, `mpsc::Sender::send`, `AtomicU32::store`.
- Callers: entrada de busca (Enter/debounce; não detalhado aqui).
- Shared state: `geracao_busca_ui`, `ultima_busca`, contadores, `busca_inicio`,
  `termo_busca_ativo`, `achados_pt`.
- Invariant coupling: `tratar` só aceita `Achados` com `geracao_busca == geracao_busca_ui`
  (`L1292`); a conclusão depende de `paginas_buscadas >= paginas`.

**Open Questions:**
- Um `Resposta::Erro` para uma página não incrementa `paginas_buscadas` (`tratar`,
  `L1373-L1378`), então a busca pode nunca atingir `buscadas >= total_doc` e o resumo fica
  “Buscando…” indefinidamente.
- O termo é comparado após `trim`; uma busca com espaços diferentes que resulta no mesmo
  termo é ignorada. É intencional?
- Enfileirar até 100 000 comandos de uma vez consome memória e mantém o worker ocupado por
  muito tempo; não há pausa/cancelamento além do descarte por geração.
- A ordenação `Relaxed` é suficiente na prática pela ordem do canal, mas não estabelece
  formalmente a visibilidade entre threads.
