<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/transporte_lib__receber.md fixes: - deps: ../DOSSIER.md -->
## `receber` em crates/transporte/src/lib.rs (L119-L160)

**Purpose:** receber uma mensagem inteira e, se houver, o descritor anexado. É o ponto em que
bytes e fds cruzam a fronteira para o processo que vai interpretá-los.

**Inputs & Assumptions:**
- `sock` (`&OwnedFd`): socket conectado.
- `buf` (`&mut [u8]`): buffer de recepção; chamadores usam `12 + MAX_MENSAGEM`
  (`crates/gui/src/main.rs:L392`, `crates/render/src/servidor.rs:L126`).
- Pré-condição verificada: a mensagem cabe no buffer; `MSG_TRUNC` vira
  `InvalidData` (`L137-L142`).
- Pré-condição **não** verificada: truncamento de controle (`MSG_CTRUNC`) — só `MSG_TRUNC`
  é testado.
- Implícita: o buffer de controle tem 64 bytes (`L124`), o que cabe um `cmsghdr` com até
  dois fds de 4 bytes (`CMSG_LEN(8) = 24`), dependendo do alinhamento.
- Implícita: `MSG_CMSG_CLOEXEC` garante `CLOEXEC` no fd recebido (`L118`, `L133`).

**Outputs & Effects:**
- `Ok((n, Option<OwnedFd>))`; `n == 0` é EOF e não erro (`L133-L136`, teste em `L449-L456`).
- `Err(InvalidData)` para truncamento de dados; `Err` de syscall/timeout.
- Efeito: instala no processo os fds do primeiro `SCM_RIGHTS` encontrado; fecha o anterior se
  houver mais de um `cmsg` (a atribuição a `Option` derruba o valor antigo).

**Block-by-Block:**

```rust
// L120-L133
let n = recvmsg(fd, &mut msg, MSG_CMSG_CLOEXEC);
if n < 0 { return Err(...); }
```
- **What:** recebe um datagrama com controle.
- **Why here:** uma chamada por mensagem; SEQPACKET não concatena.
- **Assumes:** o buffer de controle apontado é válido; `msg_controllen = 64` foi setado.
- **Establishes:** `n` bytes no buffer e flags em `msg.msg_flags`.
- **Depended on by:** a checagem de truncamento e o laço de cmsgs.

```rust
// L137-L142
if msg.msg_flags & libc::MSG_TRUNC != 0 { return Err(InvalidData); }
```
- **What:** rejeita mensagem maior que o buffer.
- **Why here:** impede que um quadro truncado seja decodificado como se fosse completo.
- **Assumes:** o kernel seta `MSG_TRUNC` em SEQPACKET quando o datagrama excede o buffer
  (teste `L371-L377`).
- **Establishes:** `n` é o tamanho real da mensagem.
- **Depended on by:** `corpo`, que compara o tamanho declarado com `n` (`crates/protocolo/src/lib.rs:L250-L257`).

```rust
// L146-L157
let mut cmsg = CMSG_FIRSTHDR(&msg);
while !cmsg.is_null() {
    if eh_scm_rights(level, type) {
        let total = (*cmsg).cmsg_len as usize;
        if cabe_um_fd(total) {
            let raw = read_unaligned(CMSG_DATA(cmsg).cast::<RawFd>());
            recebido = Some(OwnedFd::from_raw_fd(raw));
        }
    }
    cmsg = CMSG_NXTHDR(&msg, cmsg);
}
```
- **What:** percorre os cmsgs e adota o primeiro fd de cada `SCM_RIGHTS` que caiba.
- **Why here:** o protocolo usa no máximo um fd, mas a cadeia pode ter credenciais ou outros
  níveis; filtrar por `SOL_SOCKET/SCM_RIGHTS` evita adotar lixo (`L106-L108`, teste `L459-L463`).
- **Assumes:** `cabe_um_fd` basta para garantir que `CMSG_DATA` aponta para 4 bytes válidos;
  `cmsg_len` é confiável porque veio do kernel.
- **Establishes:** no máximo um `OwnedFd`; qualquer fd além do primeiro de um mesmo `cmsg`
  **não é lido nem fechado**.
- **Depended on by:** `servir` (fd do PDF, `crates/render/src/servidor.rs:L142-L149`) e a GUI
  (fd do bitmap/texto, `crates/gui/src/main.rs:L396-L402`).

**Cross-Function Dependencies:**
- Callees `eh_scm_rights` (`L106-L108`), `cabe_um_fd` (`L110-L114`).
- Callers: `trocar` (`crates/gui/src/main.rs:L394`) e o laço de `servir`
  (`crates/render/src/servidor.rs:L129`).
- Shared state: tabela de fds do processo (instala descritores).
- Invariant coupling: `enviar` anexa um fd só; o receptor não valida que a mensagem **deveria**
  ter fd (isso é decisão do chamador, p.ex. `Abrir` sem fd vira `ERRO_ABRIR`,
  `crates/render/src/servidor.rs:L142-L145`).

**Open Questions:**
- `MSG_CTRUNC` não é inspecionado. Se o controle não couber nos 64 bytes, o kernel trunca e
  fecha os fds que não couberam? Para `SCM_RIGHTS`, o kernel fecha os excedentes quando há
  truncamento, mas o código não distingue “veio truncado” de “não veio fd”. Precisa de teste
  com `sendmsg` de vários fds.
- Um `cmsg` com dois fds que caiba no buffer (por exemplo `CMSG_LEN(8) = 24`) tem o segundo fd
  instalado no processo e nunca é lido/fechado por este código. Nada aqui limita quantos fds
  o peer pode instalar por mensagem: `nothing found`.
- `n == 0` é tratado como EOF pelos dois chamadores (`trocar` em `crates/gui/src/main.rs:L395`,
  `servir` em `crates/render/src/servidor.rs:L134-L136`). Uma mensagem vazia legítima seria
  indistinguível de EOF; nenhum quadro válido tem 0 bytes (mínimo 12), então o caso não
  ocorre no protocolo.
