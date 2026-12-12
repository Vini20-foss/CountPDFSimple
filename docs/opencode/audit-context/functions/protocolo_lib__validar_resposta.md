<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/protocolo_lib__validar_resposta.md fixes: - deps: ../DOSSIER.md -->
## `validar_resposta` em crates/protocolo/src/lib.rs (L352-L444)

**Purpose:** aplicar os limites de campo a uma `Resposta`, no produtor (renderizador) e no
consumidor (GUI). É a primeira peneira do que o renderizador pode afirmar; a segunda é o
`fstat`+selos do memfd na GUI (`crates/gui/src/validacao.rs:L55-L76`).

**Inputs & Assumptions:**
- `r` (`&Resposta`): não confiável quando vem do socket (`L468`); confiável quando o próprio
  renderizador codifica (`L460`).
- Pré-condições verificadas:
  - `Aberto`: 1 ≤ páginas ≤ `MAX_PAGINAS`, anexos ≤ `MAX_ANEXOS` (`L356-L363`).
  - `Pagina`/`Miniatura`/`Tile`: página < `MAX_PAGINAS`; largura/altura em
    1..=`MAX_LADO_PX`; `stride % 4 == 0` e `stride == largura*4`; `stride*altura` em `u64`
    ≤ `MAX_BITMAP_BYTES` (`L365-L398`).
  - `Tamanho`: página válida, largura/altura em 1..=`MAX_LADO_PX` (`L399-L411`).
  - `TextoSelecionado`: página válida, tamanho ≤ `MAX_TEXTO_SELECIONADO_BYTES` (`L412-L420`).
  - `Achados`: página válida; `len(retangulos) <= MAX_ACHADOS_PAGINA`;
    `total >= len(retangulos)`; `total <= MAX_PAGINAS`; cada retângulo finito, não negativo,
    ≤ 16384 e ordenado (`L421-L441`).
  - `Erro`: qualquer `codigo` (`L442`).
- Implícita: o `stride` é o de ARGB32 (4 bytes/pixel) e a superfície é densa; o renderizador
  sempre cria assim (`crates/render/src/servidor.rs:L50-L60`).
- Implícita: `total` em `Achados` é a contagem de ocorrências, não o número de retângulos
  entregues (`L177`, `L429-L431`).
- `nothing found` para: vínculo entre a resposta e o pedido que a originou.

**Outputs & Effects:**
- `Ok(())` ou `Err(Limite(campo))`.
- Não normaliza; `Achados` não é truncado aqui, só rejeitado se exceder.
- Não escreve estado.

**Block-by-Block:**

```rust
// L365-L398
Resposta::Pagina { ... } | Resposta::Miniatura { ... } | Resposta::Tile { ... } => {
    if *largura == 0 || ... > MAX_LADO_PX { ... }
    if *stride % 4 != 0 || *stride != *largura * 4 { ... }
    let bytes = u64::from(*stride) * u64::from(*altura);
    if bytes > MAX_BITMAP_BYTES { ... }
}
```
- **What:** valida os três tipos que carregam bitmap com as mesmas regras.
- **Why here:** é a checagem que o consumidor faz antes de tocar em qualquer fd; a mesma
  serve ao produtor.
- **Assumes:** `largura * 4` não estoura `u32` porque `largura <= 16384`
  (`L387` antes da multiplicação); a ordem das checagens garante isso.
- **Establishes:** bitmap ≤ 256 MiB e stride denso; o `fstat` da GUI pode então comparar
  exatamente `stride*altura`.
- **Depended on by:** `ler_bitmap` (`crates/gui/src/main.rs:L604-L625`) e a criação de
  textura (`L583-L597`).

```rust
// L421-L441
if retangulos.len() > MAX_ACHADOS_PAGINA
    || (*total as usize) < retangulos.len()
    || *total > MAX_PAGINAS
...
for r in retangulos { if !retangulo_valido(...) { ... } }
```
- **What:** limita quantidade e geometria dos achados; exige `total` coerente com a lista.
- **Why here:** a GUI usa `retangulos` para desenhar e `total` para contadores
  (`crates/gui/src/main.rs:L1301-L1316`), então ambos precisam de teto.
- **Assumes:** retângulos de busca são pontos com origem no topo-esquerdo
  (`crates/protocolo/src/lib.rs:L125-L132`), convertidos pelo servidor
  (`crates/render/src/servidor.rs:L430-L436`).
- **Establishes:** no máximo 256 retângulos válidos por resposta; `total <= 100 000`.
- **Depended on by:** `tratar` (desenho e contagem) e `slot.achados_pt`
  (`crates/gui/src/main.rs:L1307-L1309`).

**Cross-Function Dependencies:**
- Callee `retangulo_valido` (`L275-L282` → `coordenada_valida`, `L271-L273`).
- Callers: `codificar_resposta` (`L460`) e `decodificar_resposta` (`L468`).
- Shared state: nenhum.
- Invariant coupling: o mesmo teto de coordenada é usado para pedido e resposta (ver
  `validar_pedido`). No servidor, retângulos de busca são recortados ao tamanho da página em
  pontos (`crates/render/src/servidor.rs:L432-L436`), que pode exceder 16384; isso torna a
  resposta não serializável (ver `responder`/`servir`).

**Open Questions:**
- `total` pode ser até 100 000 enquanto só 256 retângulos são entregues. A GUI soma `total`
  em `ocorrencias_totais` (`crates/gui/src/main.rs:L1304-L1305`). É intencional que a
  contagem declarada não seja limitada por `MAX_ACHADOS_PAGINA`?
- `Achados` não tem teto de `total` por página ligado ao que foi realmente encontrado; um
  produtor comprometido pode inflar contadores (não há consequência de memória, só de
  exibição/telemetria). Nada no protocolo exige que `total` seja o número de ocorrências
  reais: `nothing found`.
- O teto de coordenada é o mesmo para pontos e pixels; ver a questão correspondente em
  `validar_pedido`.
