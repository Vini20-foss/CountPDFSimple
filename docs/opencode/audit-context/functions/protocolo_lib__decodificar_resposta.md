<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/protocolo_lib__decodificar_resposta.md fixes: - deps: ../DOSSIER.md -->
## `decodificar_resposta` em crates/protocolo/src/lib.rs (L465-L470)

**Purpose:** transformar um quadro recebido num `(id, Resposta)` validado. É o ponto exato em
que a GUI deixa de tratar bytes como opacos.

**Inputs & Assumptions:**
- `bytes` (`&[u8]`): um datagrama inteiro vindo de `receber`, não confiável
  (`crates/gui/src/main.rs:L394-L398`).
- Pré-condições: `corpo` valida envelope (`L466`); `postcard::from_bytes` decodifica
  (`L467`); `validar_resposta` aceita (`L468`).
- Implícita: o slice corresponde a **uma** mensagem; SEQPACKET preserva a fronteira.
- Implícita: o tipo esperado é sempre `TIPO_RESPOSTA`; a GUI nunca chama o decodificador de
  pedido.
- `nothing found` para: correlação com o pedido pendente — isso é feito depois, em `trocar`
  (`crates/gui/src/main.rs:L399-L401`).

**Outputs & Effects:**
- `Ok((id, Resposta))`; `Err(Curto|Versao|Tipo|TamanhoInvalido|MensagemGrande|Codec|Limite)`.
- Não altera estado, não envia nada.
- Um `Err` aqui é tratado pela GUI como morte do renderizador, não como resposta descartável
  (`crates/gui/src/main.rs:L1148-L1161`).

**Block-by-Block:**

```rust
// L466-L469
let (id, corpo) = corpo(bytes, TIPO_RESPOSTA)?;
let resposta: Resposta = postcard::from_bytes(corpo).map_err(|_| ErroProtocolo::Codec)?;
validar_resposta(&resposta)?;
Ok((id, resposta))
```
- **What:** envelope → codec → limites.
- **Why here:** validar depois do codec é inevitável (os campos só existem após decodificar);
  validar no produtor antes de codificar reduz o custo de mensagens inválidas.
- **Assumes:** o enum `Resposta` é o mesmo dos dois lados (mesma versão de crate/binário).
- **Establishes:** a GUI só vê variantes conhecidas com campos dentro dos tetos.
- **Depended on by:** `trocar` (handshake e worker) e, por ele, `tratar`.

**Cross-Function Dependencies:**
- Callees `corpo` (`L236-L262`), `postcard::from_bytes` (externo), `validar_resposta`
  (`L352-L444`).
- Callers: `trocar` (`crates/gui/src/main.rs:L397`), único ponto.
- Shared state: nenhum.
- Invariant coupling: os limites do consumidor são os mesmos do produtor, exceto que o
  consumidor não tem o teto de tipo do pedido (miniatura/tile) e adiciona `fstat`+selos fora
  deste crate.

**Open Questions:**
- `postcard::from_bytes` aceita sobra de bytes no corpo (não exige consumo total; ver
  `corpo`). Um quadro pode carregar uma resposta válida seguida de lixo e ainda decodificar.
  Nada exige codificação canônica: `nothing found`.
- O decodificador não sabe qual pedido gerou a resposta; a validação de tipo/página fica a
  cargo de `tratar`, que só compara `id` no nível do transporte.
