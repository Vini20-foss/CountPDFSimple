<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/transporte_lib__enviar.md fixes: - deps: ../DOSSIER.md -->
## `enviar` em crates/transporte/src/lib.rs (L63-L104)

**Purpose:** enviar um quadro inteiro, opcionalmente com um descritor anexado. É o único
caminho de saída dos dois lados; carrega tanto o PDF (GUI→renderizador) quanto o `memfd`
(renderizador→GUI).

**Inputs & Assumptions:**
- `sock` (`&OwnedFd`): socket conectado; tipo não verificado.
- `dados` (`&[u8]`): quadro já emoldurado; ≤ `12 + MAX_MENSAGEM` por contrato.
- `fd` (`Option<BorrowedFd>`): no máximo um; válido durante a chamada. A GUI passa o fd do
  PDF (`crates/gui/src/main.rs:L538`); o servidor passa o `memfd` (`crates/render/src/servidor.rs:L210`, `L247`, `L338`, `L403`).
- Pré-condição não verificada: `dados.len()` cabe no buffer do socket (SEQPACKET).
- Pré-condição não verificada: `sock` é um socket de datagrama; em outro fd a syscall falha.

**Outputs & Effects:**
- `Ok(())` só se `sendmsg` devolveu exatamente `dados.len()`.
- `Err` em syscall ou em envio parcial (`WriteZero`, `L97-L102`).
- Efeito: mensagem enfileirada; o fd, se houver, é duplicado pelo kernel para o receptor
  (o original continua do chamador).

**Block-by-Block:**

```rust
// L64-L72
let mut iov = libc::iovec { iov_base: dados.as_ptr().cast_mut().cast(),
                            iov_len: dados.len() };
let mut msg: libc::msghdr = unsafe { std::mem::zeroed() };
msg.msg_iov = &mut iov; msg.msg_iovlen = 1;
```
- **What:** prepara um iovec único.
- **Why here:** SEQPACKET envia a mensagem inteira num só `sendmsg`; não há fragmentação.
- **Assumes:** `dados` não é mutado durante a chamada (é `&[u8]`); o cast para `*mut` é só
  assinatura da libc.
- **Establishes:** descritor da mensagem.
- **Depended on by:** o resto da função.

```rust
// L74-L90
if let Some(fd) = fd {
    let espaco = espaco_de_um_fd();
    msg.msg_control = controle.as_mut_ptr().cast();
    msg.msg_controllen = espaco;
    let cmsg = CMSG_FIRSTHDR(&msg);
    (*cmsg).cmsg_level = SOL_SOCKET;
    (*cmsg).cmsg_type = SCM_RIGHTS;
    (*cmsg).cmsg_len = CMSG_LEN(size_of::<RawFd>());
    copy_nonoverlapping(&fd.as_raw_fd(), CMSG_DATA(cmsg).cast::<RawFd>(), 1);
}
```
- **What:** monta um `cmsghdr` `SCM_RIGHTS` com exatamente um fd.
- **Why here:** o buffer de controle tem 64 bytes (`L68`), suficiente para um fd
  (`CMSG_SPACE(4)`); sem `msg_control`, a mensagem iria sem descritor.
- **Assumes:** `CMSG_SPACE(CMSG_LEN(4)) <= 64`; `CMSG_FIRSTHDR` devolve ponteiro válido
  porque `msg_controllen` foi setado. A checagem de nulo não é feita, mas a aritmética
  garante o espaço.
- **Establishes:** exatamente um fd anexado por mensagem, quando `fd` é `Some`.
- **Depended on by:** `receber` no outro lado (`L146-L157`) e a validação de selos.

```rust
// L93-L102
let enviado = sendmsg(fd, &msg, MSG_NOSIGNAL);
if enviado < 0 { ... }
if enviado as usize != dados.len() { return Err(WriteZero); }
```
- **What:** envia e exige envio integral.
- **Why here:** `MSG_NOSIGNAL` evita `SIGPIPE` quando o peer morreu; a comparação detecta
  qualquer envio parcial (não esperado em SEQPACKET).
- **Assumes:** `sendmsg` atômico para a mensagem; em SEQPACKET é.
- **Establishes:** ou a mensagem inteira foi aceita, ou erro.
- **Depended on by:** `responder`/`trocar`, que tratam erro como fatal.

**Cross-Function Dependencies:**
- Callee `espaco_de_um_fd` (`L32-L35`).
- Callers: `trocar` (`crates/gui/src/main.rs:L390`) e `responder`
  (`crates/render/src/servidor.rs:L31`).
- Shared state: nenhum; o fd é duplicado pelo kernel.
- Invariant coupling: o receptor lê no máximo um fd do primeiro `cmsg`; se este lado
  anexasse mais de um, o excedente ficaria sem tratamento (ver `receber`).

**Open Questions:**
- Não há timeout de envio (`SO_SNDTIMEO`); com o peer vivo e buffer cheio, `sendmsg` pode
  bloquear. O volume é limitado pelo laço serial, mas um receptor lento não é tratado.
- O erro de envio parcial é classificado como `WriteZero`; em SEQPACKET isso não deveria
  ocorrer, então o caminho é defensivo.
