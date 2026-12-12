<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/gui_main__escutar.md fixes: - deps: ../DOSSIER.md -->
## `escutar` em crates/gui/src/main.rs (L648-L658)

**Purpose:** consumir resultados do worker na thread GTK e entregá-los a `tratar`, desde que
o documento ainda seja o mesmo. É o elo entre o pipeline assíncrono e a UI.

**Inputs & Assumptions:**
- `tela` (`&Rc<Tela>`): janela viva.
- `geracao` (`u64`): geração do documento no momento da abertura (`L1475`).
- `respostas` (`Receiver<Resultado>`): canal do worker daquele documento.
- Pré-condição implícita: chamado uma vez por documento bem-sucedido (`L1495`).
- Pré-condição implícita: a geração só muda em `abrir` (`L1474`), na thread GTK.
- `nothing found` para: sinal explícito de fim; o laço termina por erro do canal ou por
  geração diferente.

**Outputs & Effects:**
- `spawn_future_local` de um laço que chama `t.tratar(resultado)` enquanto a geração bater.
- Ao detectar geração diferente, faz `break` **antes** de tratar o resultado recebido
  (`L651-L655`), descartando-o.
- Não fecha o canal; ele fecha quando o worker/sender cai.

**Block-by-Block:**

```rust
// L650-L657
gtk::glib::spawn_future_local(async move {
    while let Ok(resultado) = respostas.recv().await {
        if t.geracao.get() != geracao { break; }
        t.tratar(resultado);
    }
});
```
- **What:** bombeia resultados para a UI, com guarda de geração.
- **Why here:** substituir o documento não deve aplicar respostas antigas em slots novos.
- **Assumes:** a geração é comparável e não volta (só incrementa); `tratar` não muda a
  geração.
- **Establishes:** respostas de documentos antigos não são aplicadas.
- **Depended on by:** todos os handlers de resposta.

**Cross-Function Dependencies:**
- Callee `Tela::tratar` (`L1147-L1381`).
- Callers: `abrir` (`L1495`).
- Shared state: `Tela::geracao`, canal de respostas.
- Invariant coupling: `tratar` pode matar o filho e marcar `vivo=false` (`L1153-L1160`), mas
  o laço continua até o canal fechar; `escutar` não verifica `vivo`.

**Open Questions:**
- O `break` descarta o resultado que acabou de chegar e encerra o laço; os resultados
  restantes no canal são descartados quando o receptor cai. O worker pode continuar tentando
  enviar; `send_blocking` falha e ele sai (`L480-L489`).
- Se a geração não mudar (mesmo documento) mas o canal fechar por morte do worker, o laço
  termina silenciosamente; a UI não é notificada de que não haverá mais respostas.
- `spawn_future_local` exige thread GTK; nada verifica em runtime, mas todos os chamadores
  estão nela.
