<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/confinamento_lib__programa.md fixes: - deps: ../DOSSIER.md -->
## `programa` em crates/confinamento/src/lib.rs (L248-L294)

**Purpose:** construir o programa BPF que define a allowlist, a lista de morte e os filtros
de argumento (`mmap`, `mprotect`, `clone`). É a política seccomp em forma de dados.

**Inputs & Assumptions:**
- Nenhum parâmetro; listas constantes (`PERMITIDAS`, `L55-L114`; `PROIBIDAS_KILL`,
  `L117-L157`).
- Implícita: `seccomp_data` tem `nr` em 0, `arch` em 4, `args[0]` em 16, `args[2]` em 32
  (offsets usados em `L251`, `L253`, `L266`, `L274`, `L282`).
- Implícita: arch x86_64 e números de syscall x86_64 (`L14-L22`, `L48`).
- Implícita: as listas não se sobrepõem (teste `L545-L553`).
- Assumida: o kernel avalia `jeq` com saltos relativos `jt/jf` corretamente; cada bloco
  conta os saltos à mão.

**Outputs & Effects:**
- `Vec<SockFilter>` terminando em `RET_ERRNO|EPERM` (`L292`).
- Não instala nada; só monta.
- Ordem: arch → nr → morte → clone3 → mmap → mprotect → clone → allowlist → default.

**Block-by-Block:**

```rust
// L250-L253
p.push(ld(4)); p.push(jeq(AUDIT_ARCH_X86_64, 1, 0)); p.push(ret(RET_KILL_PROCESS));
p.push(ld(0));
```
- **What:** mata qualquer arch diferente de x86_64 e carrega o número da syscall.
- **Why here:** impede que números de outra ABI (ou x32 com bit alto) sejam interpretados
  com os mesmos índices.
- **Assumes:** `AUDIT_ARCH_X86_64 = 0xc000003e` (`L48`); a checagem de arch é a primeira
  coisa que o filtro vê.
- **Establishes:** todo o resto roda em x86_64 (ou o processo morre).
- **Depended on by:** todos os offsets subsequentes.

```rust
// L255-L262
for nr in PROIBIDAS_KILL { p.push(jeq(*nr, 0, 1)); p.push(ret(RET_KILL_PROCESS)); }
p.push(jeq(SYS_CLONE3, 0, 1)); p.push(ret(RET_ERRNO | ENOSYS));
```
- **What:** mata syscalls de escape e faz `clone3` responder `ENOSYS`.
- **Why here:** a lista de morte é defesa em profundidade; `clone3` não expõe flags sem ler
  memória, então forçar o fallback para `clone` permite filtrar `CLONE_THREAD`.
- **Assumes:** a libc/poppler cai para `clone` quando `clone3` devolve `ENOSYS`.
- **Establishes:** `socket/connect/execve/ptrace/mount/...` matam; `clone3` nunca é
  executado de fato.
- **Depended on by:** a política de rede/exec e o filtro de `clone`.

```rust
// L264-L286
jeq(SYS_MMAP, 0, 5); ld(32); and(PROT_EXEC); jeq(0, 0, 1); ret(ALLOW); ret(EPERM)
jeq(SYS_MPROTECT, 0, 5); ... idem
jeq(SYS_CLONE, 0, 5); ld(16); and(CLONE_THREAD); jeq(CLONE_THREAD, 0, 1); ret(ALLOW); ret(EPERM)
```
- **What:** permite `mmap`/`mprotect` só sem `PROT_EXEC` e `clone` só com `CLONE_THREAD`.
- **Why here:** impede W^X e criação de processos; threads continuam possíveis.
- **Assumes:** `args[2]` de `mmap`/`mprotect` é a máscara de proteção e `args[0]` de `clone`
  são as flags (`L264-L265`, `L272-L273`, `L280-L281`). O salto `jf=5` pula exatamente as
  cinco instruções do bloco; mudar o bloco exige mudar o salto.
- **Establishes:** nenhuma memória executável nova e nenhum processo novo via `clone`.
- **Depended on by:** a impossibilidade de carregar shellcode/executar binário, mesmo com
  memória corrompida.

```rust
// L288-L292
for nr in PERMITIDAS { p.push(jeq(*nr, 0, 1)); p.push(ret(RET_ALLOW)); }
p.push(ret(RET_ERRNO | EPERM));
```
- **What:** permite a allowlist e nega o resto com `EPERM`.
- **Why here:** allowlist é o padrão seguro; a lista foi medida na fase 0.
- **Assumes:** a lista cobre o necessário; syscall não listada não é fatal para o processo,
  só falha para a biblioteca.
- **Establishes:** `EPERM` como padrão.
- **Depended on by:** todo o parse/render; ver `aplicar`/`servidor`.

**Cross-Function Dependencies:**
- Callees: constantes BPF (`L41-L52`).
- Callers: `seccomp` (`L444`).
- Shared state: nenhum (função pura).
- Invariant coupling: `PERMITIDAS` e `PROIBIDAS_KILL` precisam continuar disjuntas; o teste
  `L545-L553` cobre. `SYS_MMAP`, `SYS_MPROTECT`, `SYS_CLONE`, `SYS_CLONE3` são tratados
  fora da allowlist e não podem entrar nela.

**Open Questions:**
- A allowlist não filtra argumentos de `openat`, `write`, `sendmsg`, `unlink`, `chmod`
  (`L55-L114`). A intenção de restringir `write`/`sendmsg` ao fd 3 está registrada no radar
  (R-11) e não está implementada.
- `mmap` só verifica `PROT_EXEC`; flags como `MAP_FIXED` não são filtradas. `mprotect` só
  verifica `PROT_EXEC`; `mremap` está na allowlist sem filtro (`L69`).
- O bloco de `mmap`/`mprotect` usa `ld(32)` fixo. Se `seccomp_data` mudar de layout (não
  muda em x86_64), os offsets ficam errados em silêncio.
- `RET_ERRNO|ENOSYS` para `clone3` assume fallback da libc; uma biblioteca que trate
  `ENOSYS` como erro definitivo não cria threads.
