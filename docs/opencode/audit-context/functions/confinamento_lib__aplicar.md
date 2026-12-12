<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/confinamento_lib__aplicar.md fixes: - deps: ../DOSSIER.md -->
## `aplicar` em crates/confinamento/src/lib.rs (L466-L475)

**Purpose:** instalar toda a política de confinamento do renderizador numa ordem única. É o
único ponto chamado por `servir` antes de qualquer byte de PDF.

**Inputs & Assumptions:**
- Nenhum parâmetro; opera no processo atual. Ambiente: kernel com Landlock ABI ≥ 4, seccomp,
  `close_range`, `setrlimit`.
- Pré-condição: chamado **antes** de receber/abrir o documento (`crates/render/src/servidor.rs:L116-L124`).
- Pré-condição implícita: o socket do protocolo está em fd < 4 (higiene fecha ≥ 4,
  `L299`). Nada verifica.
- Pré-condição implícita: não há threads ainda (comentário em `L449-L450`).
- Assumida: a ordem higiene → Landlock → seccomp é suficiente; nenhum passo desfaz o anterior.

**Outputs & Effects:**
- `Ok(Relatorio { landlock_abi, regras_leitura, instrucoes })`.
- `Err(ErroConfinamento)` em qualquer passo; o chamador trata como fatal.
- Efeitos irreversíveis no processo: fds ≥ 4 fechados, cwd `/`, `PWD=/`, dumpable 0,
  parent-death `SIGKILL`, rlimits, regras Landlock, `NO_NEW_PRIVS`, filtro seccomp.
- O `Relatorio` é descartado por `servir` (`crates/render/src/servidor.rs:L119-L121`).

**Block-by-Block:**

```rust
// L467-L469
higiene()?;
let (abi, regras) = landlock()?;
let insns = seccomp()?;
```
- **What:** executa os três passos em sequência, propagando qualquer erro.
- **Why here:** fechar fds antes de Landlock evita herdar descritores; Landlock antes de
  seccomp garante que a restrição de caminho valha quando o filtro começar a negar syscalls;
  `NO_NEW_PRIVS` é pré-requisito do `restrict_self`.
- **Assumes:** cada passo é idempotente o suficiente para não haver chamada dupla; não há
  chamada dupla no código.
- **Establishes:** política completa ou processo inutilizável (fail-closed).
- **Depended on by:** `servir` e, por ele, todo o modo socket.

**Cross-Function Dependencies:**
- Callees `higiene` (`L296-L334`), `landlock` (`L366-L441`), `seccomp` (`L443-L463`).
- Callers: `servir` (`crates/render/src/servidor.rs:L119`).
- Shared state: processo inteiro (fds, cwd, env, rlimits, credenciais de segurança).
- Invariant coupling: se `higiene` fechar o socket (fd ≥ 4), `landlock`/`seccomp` ainda
  funcionam, mas o protocolo morre; o `Relatorio` não detecta isso.

**Open Questions:**
- O `Relatorio` não é usado para decidir nada em produção. Não há como saber se
  `regras_leitura` foi 0 ou se o ABI é o esperado, a não ser por instrumentação externa.
- `aplicar` não tem caminho de “modo degradado”; qualquer falha encerra o renderizador. É
  fail-closed, mas também significa que um kernel sem Landlock ABI 4 não roda o produto.
