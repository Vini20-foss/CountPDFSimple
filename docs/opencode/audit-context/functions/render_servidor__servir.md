<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/render_servidor__servir.md fixes: - deps: ../DOSSIER.md -->
## `servir` em crates/render/src/servidor.rs (L116-L452)

**Purpose:** é o renderizador inteiro em modo socket: confina o processo, adota o fd 3, recebe
pedidos um a um, opera o poppler e responde. Sem ele não há GUI funcional.

**Inputs & Assumptions:**
- `fd` (`i32`): número do socket, vindo de `--socket` (`crates/render/src/main.rs:L43-L52`).
  O contrato é 3 (`L3-L4`, `L122-L124`); **nada verifica** número, tipo ou que sobreviveu ao
  `close_range` (`crates/confinamento/src/lib.rs:L299`).
- Pré-condição: confinamento aplicável; em erro, `servir` retorna sem ler o PDF
  (`L117-L121`).
- Implícita: o documento chega por `SCM_RIGHTS` no pedido `Abrir` (`L141-L149`).
- Implícita: um pedido por vez, resposta antes do próximo `receber` (R1 do dossiê).
- Implícita: o socket tem tamanho de mensagem ≥ `12 + MAX_MENSAGEM` (`L126`).
- **Não há timeout de leitura**; o laço pode bloquear indefinidamente (`L129`).

**Outputs & Effects:**
- `Ok(())` em EOF (`n == 0`, `L134-L136`) ou `Pedido::Encerrar` (`L449`).
- `Err` em falha de recepção, decodificação (`L137-L138`), envio/serialização (`?` nos
  braços) — encerra o processo via `main` (`crates/render/src/main.rs:L193-L198`).
- Efeitos: mantém `Option<Documento>` (`L125`), aloca memfds por resposta, substitui o
  documento em `Abrir`.

**Block-by-Block:**

```rust
// L119-L126
confinamento::aplicar()?;            // na prática: if let Err(e) = ... { return Err(...) }
let sock = unsafe { OwnedFd::from_raw_fd(fd) };
let mut documento: Option<poppler::Document> = None;
let mut buf = vec![0u8; CABECALHO_LEN + MAX_MENSAGEM];
```
- **What:** confina, adota o socket, prepara estado e buffer.
- **Why here:** o confinamento precisa vir antes de qualquer interação com o PDF; o buffer é
  dimensionado pelo protocolo.
- **Assumes:** `fd` é um socket válido e exclusivo do processo; o pai não o usa mais.
- **Establishes:** processo confinado e socket adotado; `drop` fecha o fd.
- **Depended on by:** todo o laço.

```rust
// L128-L138
loop {
    let (n, anexo) = match receber(&sock, &mut buf) { ... };
    if n == 0 { return Ok(()); }
    let (id, pedido) = protocolo::decodificar_pedido(&buf[..n])
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
```
- **What:** recebe um quadro e o decodifica; erro é fatal.
- **Why here:** não há como ressincronizar um fluxo de datagramas; um quadro inválido não tem
  id confiável para responder.
- **Assumes:** `EINTR` é o único erro recuperável (`L131`).
- **Establishes:** `id`/`Pedido` validados para o braço seguinte.
- **Depended on by:** todos os braços.

```rust
// L141-L167 (Abrir)
let Some(anexo) = anexo else { erro(..., ERRO_ABRIR); continue; };
let raw = anexo.into_raw_fd();
match poppler::Document::from_fd(raw, senha.as_deref()) {
    Ok(d) => { let paginas = d.n_pages().max(1) as u32; ...
               documento = Some(d);
               responder(&sock, id, &Resposta::Aberto { paginas, javascript, anexos }, None)?; }
    Err(_) => erro(..., ERRO_ABRIR)?,
}
```
- **What:** abre o PDF pelo fd e responde com contagem de páginas, JS e anexos.
- **Why here:** só aqui o documento passa a existir; `Abrir` substitui um documento anterior,
  derrubando o antigo.
- **Assumes:** o poppler assume a posse do fd inclusive em erro (comentário `L146`); `n_pages()`
  pode ser ≤ 0 e é forçado a 1 (`L150`); `n_attachments()`/`has_javascript()` não custam
  parse adicional relevante.
- **Establishes:** `documento` definido; `Aberto` com `paginas >= 1`.
- **Depended on by:** todos os outros braços, que exigem `documento`.

```rust
// L168-L212 (Renderizar)
if pagina as i32 >= doc.n_pages() { erro(ERRO_PAGINA); continue; }
let page = doc.page(...) else { erro(ERRO_PAGINA); continue; };
let (largura_pt, altura_pt) = page.size();
let (largura, altura) = dimensoes(...) -> ERRO_GEOMETRIA;
let mem = bitmap(...) -> ERRO_BITMAP;
responder(Pagina { pagina, largura, altura, stride: largura*4 }, Some(mem.fd()))?;
```
- **What:** renderiza a página inteira e devolve o memfd.
- **Why here:** é o caminho de `Renderizar`; a checagem explícita de página vem antes de
  `doc.page`.
- **Assumes:** `pagina` < 100 000 (protocolo) torna o cast `as i32` seguro; `dimensoes` cobre
  lado/bytes.
- **Establishes:** bitmap do tamanho exato declarado.
- **Depended on by:** a GUI e a validação de memfd.

```rust
// L213-L249 (Miniatura)
let page = doc.page(pagina as i32) else { erro(ERRO_PAGINA); continue; };
let escala = f64::from(largura) / largura_pt;
let (px, py) = dimensoes(...) -> ERRO_GEOMETRIA;
let mem = bitmap(&page, px, py, escala) -> ERRO_BITMAP;
responder(Miniatura { pagina, largura: px, altura: py, stride: px*4 }, Some(mem.fd()))?;
```
- **What:** calcula a escala para a largura pedida e renderiza.
- **Why here:** miniaturas têm largura fixa de UI, não escala arbitrária.
- **Assumes:** `largura_pt > 0`; se não, a divisão produz ∞/NaN e `dimensoes` rejeita.
- **Establishes:** `px` pode diferir de `largura` por arredondamento (`ceil`), então a
  resposta não promete a largura exata pedida.
- **Depended on by:** o painel de miniaturas.

```rust
// L250-L277 (Tamanho)
let page = doc.page(...) else { erro(ERRO_PAGINA); continue; };
let (px, py) = dimensoes(...) -> ERRO_GEOMETRIA;
responder(Tamanho { pagina, largura: px, altura: py }, None)?;
```
- **What:** devolve dimensões sem bitmap.
- **Why here:** a GUI precisa do tamanho antes de pedir tiles.
- **Assumes:** o mesmo `dimensoes` usado no tile, para que as coordenadas coincidam.
- **Establishes:** `px/py` consistentes com a página escalada.
- **Depended on by:** `garantir_tamanho`/`pedir_tiles` na GUI.

```rust
// L278-L340 (Tile)
let (pagina_largura, pagina_altura) = dimensoes(...) -> ERRO_GEOMETRIA;
let x = x.min(pagina_largura as u32);
let y = y.min(pagina_altura as u32);
let largura = largura.min((pagina_largura as u32).saturating_sub(x));
let altura = altura.min((pagina_altura as u32).saturating_sub(y));
if largura == 0 || altura == 0 { erro(ERRO_GEOMETRIA); continue; }
let mem = bitmap_tile(&page, x as i32, y as i32, largura as i32, altura as i32, escala)?;
responder(Tile { ..., pagina_largura, pagina_altura }, Some(mem.fd()))?;
```
- **What:** recorta o tile aos limites da página e renderiza.
- **Why here:** o pedido pode vir com origem/dimensão além da página; o servidor é quem
  conhece o tamanho real.
- **Assumes:** `x`/`y` do pedido podem ser qualquer `u32` (não há teto no protocolo,
  `crates/protocolo/src/lib.rs:L305-L323`); o clamp é a única defesa.
- **Establishes:** tile não vazio e dentro da página; coordenadas e dimensões na resposta.
- **Depended on by:** a montagem no canvas e o cache.

```rust
// L341-L406 (SelecionarTexto)
if !largura_pt.is_finite() || ... <= 0.0 { erro(ERRO_GEOMETRIA); continue; }
let mut regiao = Rectangle::new();
let x1 = x1_pt.clamp(0.0, largura_pt); ...
let bruto = page.selected_text(Glyph, &mut regiao).map(|s| s.to_string()).unwrap_or_default();
let limite = bruto.floor_char_boundary(MAX_TEXTO_SELECIONADO_BYTES as usize);
let fatia = &bruto.as_bytes()[..limite];
if fatia.is_empty() { responder(TextoSelecionado { pagina, tamanho: 0 }, None)?; }
else { let mem = memfd_texto(fatia) -> ERRO_BITMAP; responder(..., tamanho: fatia.len())?; }
```
- **What:** extrai o texto da região e o entrega em memfd (ou tamanho 0).
- **Why here:** texto é o segundo canal de conteúdo; `Glyph` dá o texto por glifo.
- **Assumes:** a região pedida é finita e ordenada (protocolo garante), e o clamp cobre
  páginas menores que o pedido; `floor_char_boundary` mantém UTF-8 válido.
- **Establishes:** texto truncado em ≤ 4 MiB por fronteira de caractere; vazio vira resposta
  sem fd.
- **Depended on by:** a área de transferência da GUI.

```rust
// L407-L448 (Buscar)
if !largura_pt.is_finite() || ... <= 0.0 { erro(ERRO_GEOMETRIA); continue; }
let encontrados = page.find_text_with_options(&termo, FindFlags::IGNORE_DIACRITICS);
let total = (encontrados.len() as u32).min(MAX_PAGINAS);
let mut retangulos = Vec::with_capacity(encontrados.len().min(MAX_ACHADOS_PAGINA));
for r in encontrados.into_iter().take(MAX_ACHADOS_PAGINA) {
    let x1 = r.x1().clamp(0.0, largura_pt);
    let x2 = r.x2().clamp(x1, largura_pt);
    let y1 = (altura_pt - r.y2()).clamp(0.0, altura_pt);
    let y2 = (altura_pt - r.y1()).clamp(y1, altura_pt);
    retangulos.push(RetanguloPt { x1, y1, x2, y2 });
}
responder(Achados { pagina, total, retangulos }, None)?;
```
- **What:** busca o termo e devolve até 256 retângulos, com Y convertido para origem no topo.
- **Why here:** a GUI desenha os destaques sobre a página.
- **Assumes:** `find_text` devolve coordenadas finitas e consistentes; `total` é a contagem
  antes do truncamento; a conversão `altura - y` é a orientação do poppler.
- **Establishes:** lista truncada e `total` declarado; retângulos em pontos.
- **Depended on by:** `tratar` e o desenho de achados.

```rust
// L449
Pedido::Encerrar => return Ok(()),
```
- **What:** encerra o laço.
- **Why here:** shutdown limpo pedido pela GUI (`Documento::drop`).
- **Assumes:** não há resposta de confirmação; a GUI não espera por ela.
- **Establishes:** `main` retorna 0.
- **Depended on by:** o ciclo de vida do `Documento`.

**Cross-Function Dependencies:**
- Callees: `confinamento::aplicar`, `transporte::{receber,enviar,Memfd}`, `protocolo::{decodificar_pedido,codificar_resposta}`,
  `geometria::dimensoes`, `bitmap`, `bitmap_tile`, `memfd_texto`, `responder`, `erro`.
- Callers: `main` do renderizador (`crates/render/src/main.rs:L193-L198`).
- Shared state: `documento` (substituído em `Abrir`); fd do socket.
- Invariant coupling: o consumidor espera exatamente uma resposta por pedido, com o mesmo
  `id`; `servir` responde uma vez por braço, exceto quando `responder` falha e o processo
  morre.

**Open Questions:**
- `Aberto.paginas`/`anexos` não são limitados aqui; o teto é aplicado em
  `codificar_resposta` (`crates/protocolo/src/lib.rs:L356-L363`). Um PDF com > 100 000 páginas
  ou > 10 000 anexos faz `responder` falhar e o servidor inteiro encerrar, em vez de devolver
  um erro de aplicação.
- `Achados` com retângulos além de 16384 pt (página grande) não serializa pelo mesmo motivo;
  `servir` encerra. O consumidor nunca recebe um erro.
- `find_text` com coordenada NaN faria `clamp` entrar em pânico quando `x1` vira `NaN` e é
  usado como mínimo em `x2.clamp(x1, ...)` (`L432-L435`; `f64::clamp` entra em pânico com
  mínimo NaN). Nada valida finitude dos retângulos do poppler.
- `Miniatura`, `Tamanho`, `Tile`, `SelecionarTexto` e `Buscar` não repetem a checagem
  `pagina >= n_pages` que `Renderizar` faz (`L173`); dependem de `doc.page()` devolver `None`
  para página inválida. O comportamento é equivalente, mas a assimetria não é documentada.
- `from_fd` em erro: se o poppler não fechar o fd, ele vaza; `RLIMIT_NOFILE = 32` torna o
  vazamento observável após poucas tentativas. Comportamento do poppler: DESCONHECIDO.
- `SelecionarTexto` mapeia falha de `memfd_texto` para `ERRO_BITMAP` (`L392`), o mesmo código
  de bitmap; a GUI não distingue.
