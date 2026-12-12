<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/confinamento_lib__seccomp.md fixes: - deps: ../DOSSIER.md -->
## `seccomp` em crates/confinamento/src/lib.rs (L443-L463)

**Purpose:** instalar o filtro BPF que limita as syscalls do renderizador. É a última camada
de confinamento e a que transforma escape em morte ou `EPERM`.

**Inputs & Assumptions:**
- Nenhum parâmetro; usa `programa()` (`L444`).
- Pré-condição verificada: instalação retorna 0 (`L459-L461`).
- Implícita: o programa é bem formado e cabe em `u16` (`L445-L448`); o vetor vive durante a
  chamada.
- Implícita: `TSYNC` é aceito; a intenção é aplicar a todas as threads (`L449-L458`).
- Implícita: não há thread que já tenha um filtro diferente; se houver, `TSYNC` devolve o
  tid e o código trata como erro.

**Outputs & Effects:**
- `Ok(instrucoes)` = número de instruções do programa.
- `Err` do `seccomp`.
- Efeito: toda syscall futura é classificada pelo filtro; a política não pode ser removida.

**Block-by-Block:**

```rust
// L444-L448
let prog = programa();
let fprog = SockFprog { len: prog.len() as u16, filter: prog.as_ptr() };
```
- **What:** prepara o programa e o ponteiro.
- **Why here:** o kernel lê o vetor durante a chamada.
- **Assumes:** `programa()` devolve um vetor estável e não vazio; `len` cabe em `u16`
  (~200 instruções).
- **Establishes:** descritor do filtro.
- **Depended on by:** a chamada abaixo.

```rust
// L451-L461
let rc = syscall(SYS_SECCOMP, SECCOMP_SET_MODE_FILTER, SECCOMP_FILTER_FLAG_TSYNC, &fprog);
if rc != 0 { return Err(...); }
Ok(prog.len())
```
- **What:** instala em todas as threads.
- **Why here:** garante que threads futuras (poppler/cairo) já nasçam filtradas.
- **Assumes:** retorno 0 significa sucesso; em `TSYNC`, um tid positivo indica thread não
  sincronizada e é corretamente tratado como erro.
- **Establishes:** filtro ativo e irrevogável.
- **Depended on by:** todas as operações de parse/render.

**Cross-Function Dependencies:**
- Callee `programa` (`L248-L294`).
- Callers: `aplicar` (`L469`).
- Shared state: política seccomp do processo/threads.
- Invariant coupling: `programa` depende de números de syscall x86_64 e de
  `AUDIT_ARCH_X86_64`; uma arch diferente faz o filtro matar o processo
  (`L250-L252`).

**Open Questions:**
- `TSYNC` com retorno positivo: a documentação do kernel devolve o tid da primeira thread
  que não sincronizou; o código trata como falha, o que é seguro, mas não distingue “filtro
  aplicado em algumas threads” de “não aplicado”. Como não há threads no momento, o caso é
  teórico.
- A instalação não é verificada por uma sonda (por exemplo, tentar `socket()` e esperar
  morte/`EPERM`). O sucesso é o retorno da syscall.
