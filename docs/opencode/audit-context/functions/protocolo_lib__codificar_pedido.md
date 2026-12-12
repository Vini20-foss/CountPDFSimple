<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/protocolo_lib__codificar_pedido.md fixes: - deps: ../DOSSIER.md -->
## `codificar_pedido` em crates/protocolo/src/lib.rs (L446-L450)

**Purpose:** validar e serializar um `Pedido` num quadro com cabeçalho. É o portão do lado da
GUI: nada que não passe por aqui chega ao socket.

**Inputs & Assumptions:**
- `id` (`u32`): escolhido pela GUI (`crates/gui/src/main.rs:L675-L679`), confiável.
- `pedido` (`&Pedido`): construção interna da GUI; confiável por origem, mas validado de
  todo modo.
- Pré-condições: `validar_pedido` aceita (`L447`); `postcard::to_stdvec` funciona (`L448`);
  corpo ≤ `MAX_MENSAGEM` (`L220-L223`).
- Implícita: o id não precisa ser único globalmente, só dentro de um documento/worker;
  reinícios de janela começam em 1.

**Outputs & Effects:**
- `Ok(Vec<u8>)` com `12 + corpo` bytes, pronto para `enviar`.
- `Err(Codec | MensagemGrande | Limite(..))`.
- Não envia nem escreve estado.

**Block-by-Block:**

```rust
// L447-L449
validar_pedido(pedido)?;
let corpo = postcard::to_stdvec(pedido).map_err(|_| ErroProtocolo::Codec)?;
quadro(id, TIPO_PEDIDO, &corpo)
```
- **What:** valida, serializa e emoldura.
- **Why here:** a ordem garante que nenhum valor fora de limite seja serializado; `quadro`
  aplica o teto de tamanho.
- **Assumes:** o codec é determinístico o suficiente para o mesmo binário redecodificar;
  versão única (R1 no dossiê).
- **Establishes:** quadro com versão, tipo pedido, id e tamanho corretos.
- **Depended on by:** `trocar` na GUI (`crates/gui/src/main.rs:L389-L390`); a falha aqui vira
  `Err` no worker e, no caminho síncrono, erro fatal para o renderizador
  (`L1141-L1154`).

**Cross-Function Dependencies:**
- Callees `validar_pedido` (`L284-L350`), `postcard::to_stdvec` (externo, `postcard 1.x`),
  `quadro` (`L220-L234`).
- Callers: GUI em `trocar` (`crates/gui/src/main.rs:L389`) para handshake e worker
  (`L474` chama `trocar`).
- Shared state: nenhum.
- Invariant coupling: `MAX_TEXTO == MAX_MENSAGEM` (`L21`, `L18`) significa que uma senha
  exatamente no teto pode falhar no enquadramento por causa do overhead do codec (radar
  R-07). O erro seria `MensagemGrande`, não `Limite("senha")`.

**Open Questions:**
- O id do handshake é fixo em 1 (`crates/gui/src/main.rs:L538`) e o primeiro id do worker
  também pode ser 1 (`L675-L679` com `proximo_id` inicial 0, `L1922`). Como o handshake é
  concluído antes de o worker existir, não há colisão em voo; nada no código documenta essa
  dependência de ordem.
- `postcard::to_stdvec` pode falhar? Para estes tipos (sem mapa, sem `usize` problemático) a
  falha é improvável; o código a trata como `Codec`.
