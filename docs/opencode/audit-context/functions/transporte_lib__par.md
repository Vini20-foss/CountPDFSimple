<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/transporte_lib__par.md fixes: - deps: ../DOSSIER.md -->
## `par` em crates/transporte/src/lib.rs (L14-L30)

**Purpose:** criar o par de sockets que liga GUI e renderizador. É a base de todo o protocolo;
sem ele não há como entregar o PDF nem receber bitmaps.

**Inputs & Assumptions:**
- Nenhum parâmetro. Ambiente: kernel com `AF_UNIX`/`SOCK_SEQPACKET` (Linux).
- Pré-condição implícita: o processo pode criar sockets; depois do confinamento, o
  renderizador **não** pode (`socketpair` está na lista de morte,
  `crates/confinamento/src/lib.rs:L123`). O par é criado antes do `exec`, no lado da GUI
  (`crates/gui/src/main.rs:L512`).
- Assumida: a ordem do retorno é `(gui, render)`; o kernel não distingue as pontas
  (`L29`). Nada no tipo impede invertê-las.

**Outputs & Effects:**
- `Ok((OwnedFd, OwnedFd))` com `SOCK_CLOEXEC` nos dois (`L18-L23`).
- Em erro, `io::Error` do `socketpair`.
- Os fds são de propriedade exclusiva do chamador; fecham no `Drop`.

**Block-by-Block:**

```rust
// L17-L27
let rc = unsafe { libc::socketpair(AF_UNIX, SOCK_SEQPACKET | SOCK_CLOEXEC, 0, fds.as_mut_ptr()) };
if rc != 0 { return Err(io::Error::last_os_error()); }
```
- **What:** cria o par com fronteira de mensagem e `CLOEXEC`.
- **Why here:** SEQPACKET preserva a mensagem (necessário para `MSG_TRUNC` e para o
  enquadramento, `L60-L62`); `CLOEXEC` impede vazamento para exec.
- **Assumes:** o kernel suporta SEQPACKET em `AF_UNIX` (Linux); não há fallback para
  `SOCK_STREAM`.
- **Establishes:** dois fds conectados, com semântica de datagrama.
- **Depended on by:** `enviar`/`receber` e o handshake da GUI.

```rust
// L28-L29
Ok(unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) })
```
- **What:** adota os dois fds.
- **Why here:** só no sucesso; em erro os fds não são tocados (o kernel não os cria).
- **Assumes:** `rc == 0` garante ambos válidos.
- **Establishes:** posse exclusiva; `Drop` fecha.
- **Depended on by:** `pre_exec`/`dup2` (`crates/gui/src/main.rs:L525-L532`).

**Cross-Function Dependencies:**
- Callees: `libc::socketpair` (syscall).
- Callers: `iniciar` na GUI (`crates/gui/src/main.rs:L512`); testes de transporte e de
  protocolo (`crates/render/tests/protocolo.rs`).
- Shared state: nenhum.
- Invariant coupling: `definir_timeout_leitura` e `enviar`/`receber` assumem que o fd é
  socket; nada no tipo `OwnedFd` garante isso.

**Open Questions:**
- Não há verificação de que as duas pontas são distintas ou de que a ordem é a esperada; um
  uso trocado só falha no handshake (timeout).
- O tamanho máximo de datagrama SEQPACKET depende de `SO_SNDBUF`; `MAX_MENSAGEM` (64 KiB)
  cabe no padrão Linux, mas nada consulta o limite efetivo. Um buffer menor faria `sendmsg`
  falhar com `EMSGSIZE`; o código propaga o erro.
