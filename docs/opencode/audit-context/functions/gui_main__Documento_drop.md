<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/gui_main__Documento_drop.md fixes: - deps: ../DOSSIER.md -->
## `Documento::drop` em crates/gui/src/main.rs (L94-L100)

**Purpose:** encerrar o renderizador quando o documento é trocado ou a janela fecha. É o
único caminho de shutdown que tenta ser limpo antes do kill.

**Inputs & Assumptions:**
- `self`: `Documento` com `comandos: Sender<Comando>` e `filho: Child`
  (`crates/gui/src/main.rs:L82-L92`).
- Pré-condição implícita: o worker ainda pode estar lendo o canal ou bloqueado em `recv`
  (`L416-L417`).
- Pré-condição implícita: o filho é o processo spawnado por `iniciar`; não há `pidfd` nem
  confirmação de identidade.
- Nada garante que o filho já morreu nem que o `Encerrar` foi processado.

**Outputs & Effects:**
- Envia `Comando::Encerrar` (ignora erro se o canal já fechou).
- `kill()` e `wait()` no filho (ambos ignorados em erro).
- Efeito: o worker recebe `Encerrar` ou erro de canal e sai; o filho é morto à força e
  colhido.

**Block-by-Block:**

```rust
// L96-L98
let _ = self.comandos.send(Comando::Encerrar);
let _ = self.filho.kill();
let _ = self.filho.wait();
```
- **What:** pede encerramento, mata e espera.
- **Why here:** o `Encerrar` é best-effort; o `kill` garante que não sobre processo; o `wait`
  evita zumbi.
- **Assumes:** `Child::kill` envia `SIGKILL` (std) e `wait` retorna depois; o worker não
  precisa ser juntado.
- **Establishes:** processo filho morto e colhido; canal de comandos fechado quando o
  `Sender` cai no fim do `Drop`.
- **Depended on by:** `abrir` ao substituir `doc` (`L1476`) e o fim da aplicação.

**Cross-Function Dependencies:**
- Callees: `std::process::Child::{kill,wait}`, `mpsc::Sender::send`.
- Callers: `Drop` automático em `abrir` (`*self.doc.borrow_mut() = Some(doc)`, `L1476`) e no
  encerramento da `Tela`.
- Shared state: canal de comandos (fecha ao fim do drop), processo filho.
- Invariant coupling: o worker pode estar dentro de `trocar` bloqueado em `recv`; o `kill`
  faz o socket retornar EOF/erro e o worker tenta enviar o `Resultado` ao canal de respostas
  (`L480-L489`), cujo receptor pode já ter sido abandonado (`escutar`, `L648-L657`).

**Open Questions:**
- Não há espera por confirmação de que o renderizador processou `Encerrar`; o kill é
  imediato. Não há diferença entre shutdown limpo e forçado do ponto de vista do filho.
- O worker é uma thread destacada; não é juntada. Se ele estiver preso em uma syscall que não
  responde ao fechamento do socket, a thread sobrevive ao `Documento`. O caminho normal
  (recv) responde.
- Enviar `Encerrar` antes do kill pode ser inútil se o worker já morreu; o erro é ignorado.
