<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/gui_main__trocar.md fixes: - deps: ../DOSSIER.md -->
## `trocar` em crates/gui/src/main.rs (L383-L407)

**Purpose:** codificar um pedido, enviá-lo e esperar a resposta com o mesmo id. É o
request/response síncrono usado no handshake e pelo worker.

**Inputs & Assumptions:**
- `sock`: socket da GUI.
- `id` (`u32`): id do pedido; o chamador garante unicidade no fluxo.
- `pedido` (`&Pedido`): construção interna; validada por `codificar_pedido`.
- `anexo` (`Option<BorrowedFd>`): fd do PDF no handshake (`L538`); `None` no worker
  (`L479`).
- Pré-condição: o socket está em estado de resposta (um pedido pendente no máximo).
- Pré-condição: o timeout de leitura foi aplicado (`L513`).
- `nothing found` para: garantia de que o próximo quadro é a resposta **deste** pedido; a
  única checagem é o id.

**Outputs & Effects:**
- `Ok((Resposta, Option<OwnedFd>))` quando o id bate.
- `Err(String)` em codificação, envio, EOF, decodificação, id divergente ou timeout.
- Efeito: um quadro enviado; um quadro consumido. Em erro, o quadro consumido (se havia) é
  perdido e não há ressincronização.

**Block-by-Block:**

```rust
// L389-L391
let quadro = protocolo::codificar_pedido(id, pedido).map_err(|e| e.to_string())?;
transporte::enviar(sock, &quadro, anexo).map_err(|e| format!("enviar: {e}"))?;
```
- **What:** valida/serializa e envia.
- **Why here:** falha de codificação não deve chegar ao socket; o anexo é passado no mesmo
  `sendmsg`.
- **Assumes:** o pedido é codificável; o fd anexo é válido durante a chamada.
- **Establishes:** pedido no socket, com fd se houver.
- **Depended on by:** a espera.

```rust
// L393-L407
loop {
    match transporte::receber(sock, &mut buf) {
        Ok((0, _)) => return Err("o renderizador encerrou a conexão".into()),
        Ok((n, fd)) => {
            let (id_resposta, resposta) = protocolo::decodificar_resposta(&buf[..n])?;
            if id_resposta != id { return Err(format!("resposta com id ...")); }
            return Ok((resposta, fd));
        }
        Err(e) if e.kind() == Interrupted => continue,
        Err(e) => return Err(format!("receber: {e}")),
    }
}
```
- **What:** recebe um quadro, decodifica e exige o id esperado.
- **Why here:** o id é a única correlação disponível; EOF encerra.
- **Assumes:** o renderizador responde exatamente uma vez, na ordem, por pedido; não envia
  mensagens espontâneas; não responde a um id antigo.
- **Establishes:** a resposta devolvida é a do id (ou erro).
- **Depended on by:** `iniciar` e o worker; qualquer erro aqui vira `vivo=false` + kill no
  caminho da GUI (`L1148-L1161`).

**Cross-Function Dependencies:**
- Callees `protocolo::codificar_pedido`, `transporte::{enviar,receber}`,
  `protocolo::decodificar_resposta`.
- Callers: `iniciar` (handshake, `L538`) e `iniciar_worker` (`L479`).
- Shared state: socket; timeout.
- Invariant coupling: o buffer tem `12 + MAX_MENSAGEM` (`L392`); uma resposta maior é
  truncada e vira erro fatal de `receber`.

**Open Questions:**
- Se chegar uma resposta com id errado (duplicada, espontânea ou de um pedido anterior), ela
  é descartada e o pedido seguinte lê o próximo quadro — que pode ser a resposta correta
  anterior. O fluxo inteiro dessincroniza e morre no próximo `trocar`. Não há buffer de
  pendências nem ressincronização: `nothing found`.
- Não valida que a variante da resposta corresponde ao pedido; qualquer `Resposta` com o id
  certo é aceita.
- O timeout cobre cada `recv`; um `EINTR` reinicia a espera.
