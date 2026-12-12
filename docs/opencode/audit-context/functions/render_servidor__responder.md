<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/render_servidor__responder.md fixes: - deps: ../DOSSIER.md -->
## `responder` em crates/render/src/servidor.rs (L23-L32)

**Purpose:** serializar e enviar uma `Resposta`, com ou sem fd anexado. É a única saída do
renderizador para o protocolo.

**Inputs & Assumptions:**
- `sock` (`&OwnedFd`): socket do protocolo.
- `id` (`u32`): id do pedido que está sendo respondido.
- `resposta` (`&Resposta`): construída localmente a partir do PDF; pode conter valores
  derivados do documento.
- `anexo` (`Option<BorrowedFd>`): `memfd` já selado, ou `None`.
- Pré-condições verificadas: `codificar_resposta` aceita os campos (`L29-L30`); `enviar`
  aceita o quadro (`L31`).
- Implícita: o `id` é o do pedido corrente; não há verificação de que a resposta corresponde
  à variante pedida.

**Outputs & Effects:**
- `Ok(())` se o quadro foi enviado inteiro.
- `Err(InvalidData)` se a validação de resposta falhar; `Err` de `enviar`.
- Efeito: mensagem no socket; fd duplicado pelo kernel.

**Block-by-Block:**

```rust
// L29-L31
let quadro = protocolo::codificar_resposta(id, resposta)
    .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
enviar(sock, &quadro, anexo)
```
- **What:** valida+serializa e envia.
- **Why here:** centraliza o tratamento de erro de protocolo como `InvalidData`; os braços de
  `servir` usam `?` e, portanto, abortam o laço em caso de falha.
- **Assumes:** a resposta é sempre serializável; ver a questão sobre `Achados` com
  coordenadas > 16384.
- **Establishes:** um quadro válido por chamada.
- **Depended on by:** todos os braços de `servir` (`L154-L163`, `L201-L211`, `L238-L248`,
  `L267-L276`, `L325-L339`, `L382-L405`, `L438-L447`).

**Cross-Function Dependencies:**
- Callees `protocolo::codificar_resposta` (`crates/protocolo/src/lib.rs:L459-L463`),
  `transporte::enviar` (`crates/transporte/src/lib.rs:L63-L104`).
- Callers: `erro` (`L34-L36`) e os braços de `servir`.
- Shared state: nenhum.
- Invariant coupling: os limites de `validar_resposta` são aplicados aqui; se um valor
  derivado do PDF estiver fora, a resposta não sai e o servidor morre — não há caminho de
  “responder com erro” a partir daqui.

**Open Questions:**
- Não há distinção entre falha de validação (bug/lixo do PDF) e falha de transporte; ambas
  encerram o servidor. Um único `Achados` não serializável derruba o documento inteiro.
- O `id` não é conferido contra o pedido; `responder` confia no chamador.
