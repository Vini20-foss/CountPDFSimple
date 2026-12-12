<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/transporte_lib__Memfd_mapear_para_leitura.md fixes: - deps: ../DOSSIER.md -->
## `Memfd::mapear_para_leitura` em crates/transporte/src/lib.rs (L231-L251)

**Purpose:** mapear o memfd em modo somente leitura para a GUI copiar os bytes. É o passo
seguinte à checagem de selos; sem ele não há bitmap nem texto.

**Inputs & Assumptions:**
- `self` (`&Memfd`): fd recebido e já validado pelo chamador; `len` foi reconstruído do
  `fstat` (`crates/gui/src/main.rs:L611-L617`, `L629-L635`).
- Pré-condição implícita: `len > 0`; `mmap` com `len == 0` falha com `EINVAL`.
- Pré-condição implícita: o fd é mapeável (memfd/shmem), não um socket ou diretório.
- Assumida: `PROT_READ`/`MAP_SHARED` é suficiente e não permite escrita.
- Nada aqui verifica selos; a ordem (validar → mapear) é responsabilidade do chamador
  (`crates/gui/src/main.rs:L618-L624`, `L636-L643`).

**Outputs & Effects:**
- `Ok(Mapeamento)` com ponteiro e `len`, marcado `somente_leitura: true`.
- `Err` do `mmap`.
- Efeito: mapeamento vivo até o `Drop`, que chama `munmap` (`L296-L303`).

**Block-by-Block:**

```rust
// L233-L250
let ptr = mmap(null_mut(), self.len, PROT_READ, MAP_SHARED, fd, 0);
if ptr == MAP_FAILED { return Err(...); }
Ok(Mapeamento { ptr, len, somente_leitura: true })
```
- **What:** mapeia todo o arquivo em leitura.
- **Why here:** depois dos selos, o conteúdo não muda; `MAP_SHARED` reflete o inode selado.
- **Assumes:** `self.len` é o tamanho real do fd; se for menor, o restante do arquivo não é
  mapeado (o chamador valida `tamanho_real` antes).
- **Establishes:** slice de leitura de `len` bytes; escrita bloqueada por `PROT_READ` e por
  `as_mut_slice` devolver `None` (`L287-L293`).
- **Depended on by:** `ler_bitmap` e `ler_texto_selado` (`crates/gui/src/main.rs:L621-L624`,
  `L636-L641`).

**Cross-Function Dependencies:**
- Callees: `libc::mmap`.
- Callers: `ler_bitmap`, `ler_texto_selado`; teste `L491-L505`.
- Shared state: mapeamento no processo; `Drop` desfaz.
- Invariant coupling: `Mapeamento::as_slice` usa `from_raw_parts` com `ptr/len` do mmap
  (`L281-L285`); `AsMut` entra em pânico em mapeamento de leitura (`L310-L313`).

**Open Questions:**
- Um mapeamento `MAP_SHARED` de um memfd selado com `F_SEAL_WRITE` é somente leitura na
  prática; nada impede um chamador de tentar `mprotect(PROT_WRITE)` por fora. A GUI não
  expõe o fd depois de `File::from(fd)` → `Memfd`, mas o fd subjacente continua acessível
  dentro do `Memfd`.
- Se o fd recebido for um arquivo comum (não memfd), `selos()` falha antes (`L613`) e o
  mapeamento nem é tentado; a ordem é o que sustenta a premissa.
