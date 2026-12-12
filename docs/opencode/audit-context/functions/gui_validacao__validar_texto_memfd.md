<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/gui_validacao__validar_texto_memfd.md fixes: - deps: ../DOSSIER.md -->
## `validar_texto_memfd` em crates/gui/src/validacao.rs (L25-L36)

**Purpose:** conferir o memfd de texto contra o tamanho declarado e os selos antes de mapear.
É a barreira equivalente à de bitmap, para o canal de texto.

**Inputs & Assumptions:**
- `declarado` (`u32`): `tamanho` da `Resposta::TextoSelecionado`, não confiável; já limitado
  a 4 MiB pelo protocolo (`crates/protocolo/src/lib.rs:L416-L418`).
- `selos` (`i32`): de `F_GET_SEALS` (`crates/gui/src/main.rs:L636-L638`).
- `tamanho_real` (`u64`): `metadata().len()` (`crates/gui/src/main.rs:L629-L632`).
- Pré-condições verificadas: `declarado != 0`, ≤ `MAX_TEXTO_SELECIONADO_BYTES`, e
  `tamanho_real == declarado` (`L26-L31`); selos completos (`L32-L34`).
- Implícita: o chamador só chama quando `tamanho > 0` (`crates/gui/src/main.rs:L1256-L1264`).

**Outputs & Effects:**
- `Ok(())` ou `ErroTexto::Tamanho|Selos`.
- Não mapeia nem valida UTF-8; isso é feito depois (`higienizar_texto_copiado`).

**Block-by-Block:**

```rust
// L26-L34
if declarado == 0 || declarado > MAX_TEXTO_SELECIONADO_BYTES
    || tamanho_real != u64::from(declarado) { Tamanho }
if selos & SELOS_BITMAP != SELOS_BITMAP { Selos }
```
- **What:** exige tamanho declarado coerente com o real e selos completos.
- **Why here:** o tamanho é usado para mapear/ler; um valor divergente leria menos ou mais do
  que o conteúdo.
- **Assumes:** “selos de bitmap” são os mesmos exigidos para texto; não há política separada.
- **Establishes:** memfd de exatamente `declarado` bytes, imutável.
- **Depended on by:** `ler_texto_selado` (`crates/gui/src/main.rs:L639-L646`).

**Cross-Function Dependencies:**
- Callers: `ler_texto_selado` (`crates/gui/src/main.rs:L639`).
- Callees: nenhuma.
- Shared state: nenhum.
- Invariant coupling: `MAX_TEXTO_SELECIONADO_BYTES` é o mesmo do produtor
  (`crates/render/src/servidor.rs:L379`) e do protocolo.

**Open Questions:**
- `declarado == 0` é rejeitado aqui, mas o fluxo normal trata 0 antes, sem fd
  (`crates/gui/src/main.rs:L1256-L1260`). A checagem é defensiva para um chamador que passe
  fd com tamanho 0.
- Não há verificação de que o conteúdo é UTF-8 nem de que o texto corresponde à seleção;
  isso fica na higienização e na correlação por id.
