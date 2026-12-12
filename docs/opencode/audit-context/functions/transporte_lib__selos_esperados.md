<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/transporte_lib__selos_esperados.md fixes: - deps: ../DOSSIER.md -->
## `selos_esperados` em crates/transporte/src/lib.rs (L317-L324)

**Purpose:** conferir, no lado que recebe, se um fd tem pelo menos os selos exigidos. É um
helper de política de selos; no código de produção a GUI usa `Memfd::selos` + `validar_*`.

**Inputs & Assumptions:**
- `fd` (`RawFd`): fd cru do chamador; não é adotado (continua pertencendo ao chamador).
- `exigidos` (`i32`): máscara; em produção seria `SELOS_BITMAP` (`L327`).
- Pré-condição implícita: o fd é um memfd selável; `F_GET_SEALS` em outro tipo falha com
  `EINVAL`.
- Assumida: “tem os selos” significa superset; selos extras são aceitos (`L323`).

**Outputs & Effects:**
- `Ok(true/false)` ou erro do `fcntl`.
- Não altera estado, não fecha o fd.
- Uso em produção: **nenhum**. Só testes e `crates/render/tests/protocolo.rs:L105` etc.
  A GUI faz a checagem diretamente em `crates/gui/src/validacao.rs:L32`, `L72`.

**Block-by-Block:**

```rust
// L318-L323
let r = unsafe { libc::fcntl(fd, libc::F_GET_SEALS) };
if r < 0 { return Err(...); }
Ok(r & exigidos == exigidos)
```
- **What:** lê a máscara atual e compara por inclusão.
- **Why here:** `F_GET_SEALS` é a única forma de saber o que foi selado; a máscara exata
  seria frágil a selos adicionais.
- **Assumes:** `F_GET_SEALS` não usa o terceiro argumento e não muda o fd.
- **Establishes:** booleano de política, não de conteúdo.
- **Depended on by:** testes; a produção duplica a lógica em `validar_bitmap`/`validar_texto_memfd`.

**Cross-Function Dependencies:**
- Callees: `fcntl(F_GET_SEALS)`.
- Callers: testes de transporte (`L352`, `L417`) e de protocolo
  (`crates/render/tests/protocolo.rs:L105`, `L136`, `L192`, `L480`).
- Shared state: nenhum.
- Invariant coupling: `SELOS_BITMAP` (`L327`) é o mesmo conjunto de `Memfd::selar` (`L162`);
  se um mudar sem o outro, a checagem fica inconsistente.

**Open Questions:**
- Ser um helper não usado em produção significa que a política de selos tem duas
  implementações (aqui e em `validacao.rs`). Elas concordam hoje; nada força concordância.
- Não há checagem de `F_SEAL_FUTURE_WRITE` nem de que o fd é memfd; `F_GET_SEALS` já
  restringe o tipo na prática.
