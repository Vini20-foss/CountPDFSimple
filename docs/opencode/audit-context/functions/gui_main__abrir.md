<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/gui_main__abrir.md fixes: - deps: ../DOSSIER.md -->
## `abrir` em crates/gui/src/main.rs (L1463-L1521)

**Purpose:** orquestrar a abertura de um documento: iniciar o renderizador, trocar o estado
da tela, preparar painel/slots e começar a escutar respostas.

**Inputs & Assumptions:**
- `caminho` (`PathBuf`): escolhido pelo usuário.
- Pré-condições verificadas: `iniciar` retorna `Ok` (`L1469`); o resto é consequência.
- Implícita: `iniciar` já validou o PDF, o filho e o `Aberto`; `paginas` é o número
  anunciado.
- Implícita: a abertura ocorre na thread GTK; `escutar` usa `spawn_future_local`.
- Nada garante que o documento antigo deve ser descartado em caso de falha; o código
  descarta.

**Outputs & Effects:**
- Sucesso: `vivo=true`; `geracao` incrementada; `doc` substituído (o antigo cai no `Drop`);
  cache, seleção, busca e entrada limpos; painel e slots recriados; `escutar` iniciado;
  rolagem no topo; telemetria; `atualizar_visivel`.
- Falha: `doc=None` (o antigo também é descartado), `vivo=false`, aviso oculto, painel/slots
  limpos, pilha de volta ao estado vazio, título redefinido, rótulo de página vazio, status
  de erro, controles atualizados.

**Block-by-Block:**

```rust
// L1469-L1477
match iniciar(&caminho, 1.0) {
    Ok((doc, respostas)) => {
        let (javascript, anexos, paginas, bytes) = (...);
        self.vivo.set(true);
        self.geracao.set(self.geracao.get().wrapping_add(1));
        let geracao = self.geracao.get();
        *self.doc.borrow_mut() = Some(doc);
        self.cache.borrow_mut().limpar();
```
- **What:** adota o novo documento e invalida caches/geração.
- **Why here:** a geração precisa ser lida depois do incremento e antes de `escutar`; o cache
  não pode misturar bitmaps de documentos diferentes.
- **Assumes:** `iniciar` não retorna um `Documento` com worker já escutando (a thread só
  começa depois); `doc` antigo pode ser dropado dentro do `borrow_mut`.
- **Establishes:** estado consistente para o novo documento.
- **Depended on by:** todos os handlers.

```rust
// L1478-L1495
self.texto_selecionado.borrow_mut().clear();
self.termo_busca_ativo.borrow_mut().clear();
self.id_selecao.set(0);
self.busca_entrada.set_text("");
self.busca_resumo.set_text("Digite e pressione Enter");
self.atualizar_aviso(javascript, anexos);
self.preparar_painel(paginas);
self.criar_slots(paginas);
self.status.set_text("");
escutar(self, geracao, respostas);
```
- **What:** limpa estado de seleção/busca, monta UI e começa a escutar.
- **Why here:** `criar_slots` precisa de `paginas`; `escutar` precisa da geração final.
- **Assumes:** `paginas` pode ser > 2 000; `criar_slots`/`preparar_painel` truncam
  (`L706`, `L1395`).
- **Establishes:** slots/painel limitados e pipeline ativo.
- **Depended on by:** `atualizar_visivel` e a interação.

```rust
// L1507-L1519
Err(e) => {
    *self.doc.borrow_mut() = None;
    self.vivo.set(false);
    ...
    self.limpar_painel(); self.limpar_slots();
    ... status "Não foi possível abrir: {e}"
}
```
- **What:** limpa tudo em falha.
- **Why here:** não deixar UI mostrando um documento que não existe.
- **Assumes:** descartar o documento anterior é aceitável; não há restauração.
- **Establishes:** estado vazio e `vivo=false`.
- **Depended on by:** o usuário, que precisa reabrir.

**Cross-Function Dependencies:**
- Callees: `iniciar` (`L494-L581`), `limpar_painel` (`L1383-L1391`), `preparar_painel`
  (`L1393-L1425`), `criar_slots` (`L704-L722`), `escutar` (`L648-L658`),
  `atualizar_visivel` (`L973-L1033`).
- Callers: `escolher_arquivo` (`L2245`) e `connect_open` (`L2297`).
- Shared state: praticamente todo o estado da `Tela`.
- Invariant coupling: a geração só muda no sucesso; uma falha não incrementa, mas o antigo
  `Documento` é dropado e o worker antigo sai.

**Open Questions:**
- Uma tentativa de abrir um PDF inválido enquanto outro está aberto descarta o documento
  atual (`L1508`), sem confirmação nem restauração. É o comportamento pretendido?
- `iniciar` bloqueia a thread GTK durante o handshake (até 10 s, `L27`, `L393-L407`), então
  “abrir” pode congelar a UI; a documentação registra o risco (radar R-09).
- `criar_slots` e `preparar_painel` truncam em 2 000; para documentos maiores, a navegação
  por número funciona, mas as páginas além do limite não têm slot/painel.
- Se `escutar` falhar em agendar (improvável), o worker enche o canal unbounded e nenhum
  resultado é aplicado; nada detecta.
