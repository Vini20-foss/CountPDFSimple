<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/gui_main__iniciar.md fixes: - deps: ../DOSSIER.md -->
## `iniciar` em crates/gui/src/main.rs (L494-L581)

**Purpose:** abrir o PDF, lançar o renderizador, entregar o fd e fazer o handshake inicial.
É o nascimento do par GUI↔worker↔filho.

**Inputs & Assumptions:**
- `caminho` (`&Path`): escolhido pelo usuário; confiável como intenção, não como conteúdo.
- `escala` (`f64`): 1.0 no chamador (`L1469`).
- Pré-condições verificadas: arquivo abre (`L498-L499`); é regular (`L503-L505`);
  tamanho ≤ `MAX_PDF` 512 MiB (`L506-L508`); `socketpair` e timeout (`L512-L513`);
  binário encontrado (`L515`); `spawn` (`L533-L535`).
- Implícitas: o fd 3 do filho está livre e o `dup2` limpa `CLOEXEC`
  (`L525-L532`); o binário é o esperado (`caminho_renderizador` só testa `is_file`,
  `L361-L376`); o filho não fecha o socket antes do handshake.
- Nada garante: que o PDF não mude entre `metadata` e o parse do poppler; que o renderizador
  aplique o confinamento (ele aplica, mas a GUI não vê).

**Outputs & Effects:**
- `Ok((Documento, Receiver<Resultado>))` após `Resposta::Aberto`.
- `Err(String)` em qualquer falha; o filho é morto com `encerrar` nos caminhos após o spawn
  (`L548-L559`).
- Efeitos: abre o fd do PDF, cria o socket, spawna o filho, envia `Abrir` com o fd, inicia o
  worker e devolve o `Documento`.

**Block-by-Block:**

```rust
// L498-L511
let arquivo = File::open(caminho)?;
let meta = arquivo.metadata()?;
if !meta.is_file() { ... }
if meta.len() > MAX_PDF { ... }
let pdf = unsafe { OwnedFd::from_raw_fd(arquivo.into_raw_fd()) };
```
- **What:** abre e valida o arquivo, depois transfere a posse do fd.
- **Why here:** a GUI nunca passa o caminho ao filho; o fd é o único canal do conteúdo
  (`L3-L4`, `L2304-L2305`).
- **Assumes:** `is_file` segue symlinks e o arquivo é o que o usuário escolheu; `meta.len()` é
  o tamanho no momento da abertura.
- **Establishes:** fd de arquivo regular ≤ 512 MiB, de posse da GUI.
- **Depended on by:** o `Abrir` com `Some(pdf.as_fd())` (`L538`).

```rust
// L512-L535
let (sock, render) = transporte::par()?;
definir_timeout_leitura(&sock, TIMEOUT)?;
let bin = caminho_renderizador()?;
let mut comando = Command::new(&bin);
comando.arg("--socket").arg("3").stdin(null).stdout(null).stderr(null);
unsafe { comando.pre_exec(move || {
    if libc::dup2(render.as_raw_fd(), 3) < 0 { return Err(last_os_error()); }
    Ok(())
}); }
let mut filho = comando.spawn()?;
drop(comando);
```
- **What:** cria o socket, configura o filho e o lança com a ponta em fd 3.
- **Why here:** o contrato do modo `--socket 3` é posicional; `pre_exec` é o único ponto
  async-signal-safe para `dup2`.
- **Assumes:** fd 3 está livre no filho e `dup2` não é no-op com `CLOEXEC` (se `render` já
  fosse 3, o fd continuaria `CLOEXEC` e fecharia no `exec`); stdio nulo evita herdar a GUI.
- **Establishes:** filho com socket em 3 e sem stdio; pai com `sock`, e o fd `render` é
  fechado no `drop(comando)` (`L536`), deixando a outra ponta só no filho.
- **Depended on by:** o handshake e o worker.

```rust
// L538-L560
let aberto = trocar(&sock, 1, &Pedido::Abrir { senha: None }, Some(pdf.as_fd()));
match aberto {
    Ok((Resposta::Aberto { paginas, javascript, anexos }, _)) => (...),
    Ok((Resposta::Erro { codigo }, _)) => { encerrar(&mut filho); return Err(...); }
    Ok(_) => { encerrar(...); return Err("resposta inesperada ao abrir"); }
    Err(e) => { encerrar(...); return Err(e); }
}
```
- **What:** entrega o PDF e espera o `Aberto` de forma síncrona.
- **Why here:** sem saber o número de páginas a GUI não pode montar slots/painel.
- **Assumes:** o renderizador responde ao id 1 com `Aberto` ou `Erro`; nenhum outro fd vem
  na resposta (é descartado pelo `_`).
- **Establishes:** `paginas/javascript/anexos` válidos (protocolo já validou) e documento
  aberto no filho.
- **Depended on by:** `criar_slots`, `preparar_painel` e `abrir`.

```rust
// L562-L580
let (tx_comandos, rx_comandos) = mpsc::channel();
let (tx_respostas, rx_respostas) = async_channel::unbounded();
let ultima_busca = Arc::new(AtomicU32::new(0));
iniciar_worker(sock, rx_comandos, tx_respostas, ultima_busca.clone());
Ok((Documento { ... }, rx_respostas))
```
- **What:** cria os canais, inicia o worker e devolve o documento.
- **Why here:** o socket passa a ser do worker; a GUI fala por canal.
- **Assumes:** o worker é o único leitor do socket; nenhuma leitura concorrente.
- **Establishes:** pipeline assíncrono; `proximo_id` da GUI pode começar em 1 sem colidir
  porque o handshake já terminou.
- **Depended on by:** todo o resto da GUI.

**Cross-Function Dependencies:**
- Callees `transporte::par`, `definir_timeout_leitura`, `trocar`, `iniciar_worker`,
  `encerrar`.
- Callers: `abrir` (`L1469`).
- Shared state: `render` (ponta do pai) permanece aberta até o fim da função; o filho tem a
  outra.
- Invariant coupling: a cópia de `render` no pai impede que a morte do filho seja vista como
  EOF durante o handshake; a detecção depende do timeout de 10 s
  (`L393-L407`).

**Open Questions:**
- Um filho que sobrevive ao `exec` mas trava no `Abrir` bloqueia a GUI por até 10 s na
  thread principal (radar R-09); a morte do filho, por outro lado, é EOF imediato porque o
  pai fecha a cópia de `render` em `L536`.
- `meta.len()` é checado antes do parse; nada impede que o arquivo cresça/mude depois. O fd
  é o mesmo, então o conteúdo lido pode diferir do tamanho checado.
- `caminho_renderizador` não verifica hash/assinatura; qualquer `cps-render` em um dos três
  caminhos é executado (`L347-L376`; radar R-10).
- Se `render` já estiver no fd 3, `dup2(3,3)` é no-op e o `CLOEXEC` original fecha o socket
  no `exec`. Com a ordem atual (PDF aberto antes do `socketpair`), isso só ocorre se stdio
  estiver parcialmente fechado a ponto de o socketpair devolver 3 para a ponta do
  renderizador; nada garante que stdio esteja aberto.
