<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/transporte_lib__definir_timeout_leitura.md fixes: - deps: ../DOSSIER.md -->
## `definir_timeout_leitura` em crates/transporte/src/lib.rs (L38-L57)

**Purpose:** limitar quanto tempo a GUI espera por uma resposta. Sem isso, um renderizador
travado congelaria a thread da interface indefinidamente.

**Inputs & Assumptions:**
- `sock` (`&OwnedFd`): socket do protocolo; a função não verifica o tipo.
- `tempo` (`Duration`): convertido para `timeval` com `as_secs`/`subsec_micros`
  (`L39-L42`). Chamada real: 10 s (`crates/gui/src/main.rs:L27`, `L513`).
- Pré-condição implícita: o fd é um socket e `SO_RCVTIMEO` é suportado (Linux).
- Assumida: timeout por chamada de `recvmsg`, não por mensagem completa; cada `recv`
  reinicia a contagem.

**Outputs & Effects:**
- `Ok(())` ou erro do `setsockopt`.
- Efeito: toda leitura futura naquele fd pode retornar `EAGAIN`/`EWOULDBLOCK` após o
  intervalo (`L44-L56`).

**Block-by-Block:**

```rust
// L39-L42
let tv = libc::timeval { tv_sec: tempo.as_secs() as libc::time_t,
                          tv_usec: tempo.subsec_micros() as libc::suseconds_t };
```
- **What:** converte `Duration` para `timeval`.
- **Why here:** é o formato exigido por `setsockopt`.
- **Assumes:** `as_secs` cabe em `time_t` e micros em `suseconds_t`; para 10 s, sim. Para
  `Duration` enorme, o cast trunca silenciosamente.
- **Establishes:** valor de timeout; não valida zero (timeout zero é válido e significa
  não bloquear).
- **Depended on by:** `trocar` (`crates/gui/src/main.rs:L393-L407`), que trata o erro como
  falha fatal.

```rust
// L44-L56
setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(timeval))
```
- **What:** aplica o timeout só de recepção.
- **Why here:** o envio de uma mensagem pequena não deve bloquear; a espera perigosa é a
  resposta.
- **Assumes:** o socket está conectado e o fd é válido durante a chamada.
- **Establishes:** limite de espera para `recvmsg`; `enviar` continua sem timeout.
- **Depended on by:** handshake e worker.

**Cross-Function Dependencies:**
- Callees: `libc::setsockopt`.
- Callers: `iniciar` (`crates/gui/src/main.rs:L513`), antes de `spawn`.
- Shared state: opção no socket; vale para todas as leituras futuras, inclusive as do worker
  (`crates/gui/src/main.rs:L565`).
- Invariant coupling: o renderizador **não** define timeout (`crates/render/src/servidor.rs:L129`);
  ele pode bloquear para sempre se a GUI ficar viva e silenciosa. `PDEATHSIG`
  (`crates/confinamento/src/lib.rs:L312`) cobre morte do pai, não silêncio.

**Open Questions:**
- O timeout é aplicado apenas na GUI. Quem encerra o renderizador quando a GUI para de
  enviar sem fechar o socket?
- Um `EINTR` reinicia a espera do zero (`trocar` faz `continue`, `crates/gui/src/main.rs:L404`).
  Um fluxo de sinais poderia estender a espera além de 10 s; nada limita o total por pedido.
