<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/protocolo_lib__validar_pedido.md fixes: - deps: ../DOSSIER.md -->
## `validar_pedido` em crates/protocolo/src/lib.rs (L284-L350)

**Purpose:** aplicar os limites de campo a um `Pedido`, do lado que codifica (GUI) e do lado
que decodifica (renderizador). É a única barreira semântica antes de o renderizador usar
números vindos do socket.

**Inputs & Assumptions:**
- `p` (`&Pedido`): já desserializado, não confiável quando vem do socket; confiável quando
  vem da GUI. A mesma função serve aos dois papéis (`L447`, `L455`).
- Pré-condições por variante, todas verificadas:
  - `senha` ≤ `MAX_TEXTO` bytes (`L286`, `L264-L269`); `None` passa.
  - `pagina < MAX_PAGINAS` em todas as variantes que a têm (`L288-L289`, `L297-L298`,
    `L306-L307`, `L331-L332`, `L340-L341`).
  - `escala` finita, > 0 e ≤ `MAX_ESCALA` (`L291-L293`, `L309-L311`).
  - `largura` de miniatura em 1..=`MAX_MINIATURA_PX` (`L300-L302`).
  - `Tile` com `largura`/`altura` em 1..=`MAX_TILE_PX` (`L312-L321`).
  - `SelecionarTexto` com quatro coordenadas finitas em 0..=`MAX_LADO_PX` e
    `x1<=x2`, `y1<=y2` (`L334-L335`, `L271-L282`).
  - `Buscar` com termo não vazio após `trim` e ≤ `MAX_TERMO_BUSCA` bytes (`L343-L345`).
- Implícita: strings são UTF-8 válido (garantido pelo tipo `String`); `.len()` é bytes, não
  caracteres.
- Implícita: limites de página são absolutos, não dependentes de documento.
- `nothing found` para: consistência entre `x/y` e a página real; o renderizador recorta
  depois (`crates/render/src/servidor.rs:L303-L310`).

**Outputs & Effects:**
- `Ok(())` ou `Err(Limite(campo))` com nome estável do campo.
- Não normaliza nem corrige valores; apenas aceita ou rejeita.
- Não escreve estado.

**Block-by-Block:**

```rust
// L286-L304
Pedido::Abrir { senha } => validar_texto(...),
Pedido::Renderizar { pagina, escala } => ...
Pedido::Miniatura { pagina, largura } => ...
```
- **What:** valida campos escalares e texto.
- **Why here:** cada variante tem seu conjunto mínimo; manter no mesmo `match` evita variante
  nova sem validação? Não há `_` e o `match` é exaustivo, então o compilador força um braço
  novo.
- **Assumes:** `MAX_PAGINAS`, `MAX_ESCALA` e `MAX_MINIATURA_PX` são os tetos reais do
  renderizador; `geometria` também aplica teto de lado/bytes (`crates/render/src/geometria.rs:L25-L34`).
- **Establishes:** nenhum valor acima do teto chega ao poppler por esta via.
- **Depended on by:** `codificar_pedido` e `decodificar_pedido` (`L447`, `L455`).

```rust
// L305-L323
Pedido::Tamanho { pagina, escala } | Pedido::Tile { pagina, escala, .. } => {
    ...
    if let Pedido::Tile { largura, altura, .. } = p && (...) { ... }
}
```
- **What:** compartilha a checagem de página/escala e adiciona a de dimensões de tile.
- **Why here:** evita duplicar página/escala; o `if let` restringe o teste de dimensão a
  `Tile`.
- **Assumes:** `x` e `y` do tile não precisam de teto aqui; o renderizador faz
  `min(pagina_largura)` antes de converter para `i32` (`crates/render/src/servidor.rs:L303-L305`).
- **Establishes:** tile pedido tem dimensões positivas e ≤ 1024, mas origem pode ser qualquer
  `u32` (`L103-L110`).
- **Depended on by:** o clamp do servidor e a alocação do memfd (`crates/render/src/servidor.rs:L311-L324`).

```rust
// L324-L347
Pedido::SelecionarTexto { ... } => { ... retangulo_valido ... }
Pedido::Buscar { pagina, termo } => { ... termo.trim().is_empty() ... }
```
- **What:** limita seleção a um retângulo ordenado no primeiro quadrante e busca a termo não
  vazio.
- **Why here:** são os dois pedidos que carregam geometria/texto livre; ambos alimentam
  poppler diretamente.
- **Assumes:** pontos de PDF cabem em 16384; uma página maior não pode ser selecionada além
  desse teto pela GUI.
- **Establishes:** retângulo finito/ordenado; termo ≤ 256 bytes.
- **Depended on by:** `poppler::Page::selected_text` e `find_text_with_options`
  (`crates/render/src/servidor.rs:L375-L378`, `L425-L426`).

**Cross-Function Dependencies:**
- Callee `validar_texto` (`L264-L269`), `retangulo_valido` (`L275-L282`),
  `coordenada_valida` (`L271-L273`).
- Callers: `codificar_pedido` (`L447`) e `decodificar_pedido` (`L455`). A GUI depende de
  `codificar_pedido` falhar para não enviar pedido inválido; o renderizador depende de
  `decodificar_pedido` para não receber.
- Shared state: nenhum.
- Invariant coupling: `MAX_LADO_PX` é reutilizado como teto de coordenada em **pontos**
  (`L272`), o mesmo valor usado como teto de pixel (`L30`). Não há constante separada para
  pontos.

**Open Questions:**
- O teto de coordenada em pontos reutiliza `MAX_LADO_PX`. Para páginas com MediaBox maior que
  16384 pt, a GUI não consegue pedir seleção na parte além do teto: o pedido não codifica
  (`L334-L335`) e o worker transforma a falha em erro fatal
  (`crates/gui/src/main.rs:L389-L390`, `L479`, `L1148-L1161`). Qual é o comportamento
  pretendido?
- `Tile.x/y` não têm teto no protocolo. O servidor depende de `min` antes do cast
  (`crates/render/src/servidor.rs:L303-L305`); qualquer outro consumidor desses campos
  precisaria repetir o clamp.
- O termo de busca é limitado em bytes UTF-8, não em caracteres. Um termo de 256 bytes pode
  ter menos de 256 caracteres; não há requisito de normalização (o servidor usa
  `IGNORE_DIACRITICS`, `crates/render/src/servidor.rs:L426`).
