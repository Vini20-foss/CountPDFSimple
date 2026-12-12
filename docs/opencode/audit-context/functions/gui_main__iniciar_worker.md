<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/gui_main__iniciar_worker.md fixes: - deps: ../DOSSIER.md -->
## `iniciar_worker` em crates/gui/src/main.rs (L410-L492)

**Purpose:** criar a thread que serializa comandos da GUI em pedidos, os envia ao
renderizador e devolve resultados. É o único tradutor entre a UI e o socket depois do
handshake.

**Inputs & Assumptions:**
- `sock` (`OwnedFd`): ponta da GUI, já com timeout (`L513`). Passa a ser do worker.
- `comandos` (`Receiver<Comando>`): canal da GUI; sem limite de tamanho.
- `respostas` (`async_channel::Sender<Resultado>`): canal para a thread GTK.
- `ultima_busca` (`Arc<AtomicU32>`): geração de busca mais recente.
- Pré-condição implícita: um comando por vez e resposta antes do próximo (`trocar`, `L479`).
- Pré-condição implícita: o worker é o único leitor/escritor do socket.
- `nothing found` para: cancelamento de comando já enviado; não existe.

**Outputs & Effects:**
- Thread destacada; termina em `Encerrar` (`L477`), em erro de canal (`recv` Err,
  `L417`), ou quando `send_blocking` falha (`L480-L489`).
- Cada comando vira um `Resultado { id, geracao_busca, resposta }`.
- Efeitos: tráfego no socket; envio ao canal de respostas.

**Block-by-Block:**

```rust
// L416-L418
std::thread::spawn(move || {
    while let Ok(comando) = comandos.recv() {
        let (id, geracao_busca, pedido) = match comando { ... };
```
- **What:** laço serial sobre comandos.
- **Why here:** o protocolo não tem pipelining; a thread dá a ordem.
- **Assumes:** o canal preserva ordem FIFO (mpsc preserva).
- **Establishes:** no máximo um pedido em voo.
- **Depended on by:** `trocar`.

```rust
// L465-L476
Comando::BuscarPagina { geracao_busca, id, pagina, termo } => {
    if ultima_busca.load(Relaxed) != geracao_busca { continue; }
    (id, Some(geracao_busca), Pedido::Buscar { pagina, termo })
}
```
- **What:** descarta buscas de geração antiga antes de enviar.
- **Why here:** evita ocupar o renderizador com páginas de uma busca já substituída
  (radar R-21).
- **Assumes:** a GUI atualiza `ultima_busca` antes de enfileirar os comandos
  (`crates/gui/src/main.rs:L948-L959`); a ordem do canal torna a leitura consistente na
  prática.
- **Establishes:** só a geração corrente é enviada; as antigas não geram resposta.
- **Depended on by:** a contagem de páginas buscadas na GUI.

```rust
// L477-L489
Comando::Encerrar => break,
let resposta = trocar(&sock, id, &pedido, None);
if respostas.send_blocking(Resultado { id, geracao_busca, resposta }).is_err() { break; }
```
- **What:** executa a troca e publica o resultado.
- **Why here:** centraliza o tratamento de erro; o resultado carrega o id para a GUI
  correlacionar.
- **Assumes:** `trocar` sempre devolve (com timeout); o canal de respostas é unbounded, então
  `send_blocking` não bloqueia por capacidade.
- **Establishes:** um resultado por comando enviado (exceto buscas descartadas/Encerrar).
- **Depended on by:** `escutar`/`tratar`.

**Cross-Function Dependencies:**
- Callees: `trocar` (`L383-L407`), `mpsc::Receiver::recv`,
  `async_channel::Sender::send_blocking`.
- Callers: `iniciar` (`L565`).
- Shared state: socket, `ultima_busca`.
- Invariant coupling: a GUI remove ids de mapas em `tratar`; um comando descartado por
  geração nunca gera resultado, e a GUI não espera por ele (busca usa contador de páginas,
  não ids).

**Open Questions:**
- Não há cancelamento de um `trocar` em andamento: uma busca/tile antigo já enviado continua
  até a resposta ou timeout, e a resposta é descartada depois.
- `send_blocking` em canal unbounded não bloqueia por tamanho, mas pode bloquear se o
  runtime fechar? `send_blocking` retorna erro quando não há receptores; é o caminho de saída.
- O worker não é juntado; ver `Documento::drop`.
- A ordenação `Relaxed` não estabelece visibilidade formal entre a thread da GUI e o worker;
  o canal fornece a sincronização prática, mas a premissa não está documentada.
