<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/transporte_lib__Memfd_criar.md fixes: - deps: ../DOSSIER.md -->
## `Memfd::criar` em crates/transporte/src/lib.rs (L175-L197)

**Purpose:** criar o `memfd` que transporta pixels ou texto, já dimensionado. É o lado
produtor do canal de conteúdo; o socket nunca leva os bytes.

**Inputs & Assumptions:**
- `nome` (`&CStr`): rótulo visível em `/proc`; vem de literal (`c"tile"`, `c"pagina"`,
  `c"texto"` em `crates/render/src/servidor.rs:L52`, `L79`, `L104`).
- `len` (`usize`): tamanho exato; calculado por geometria (`stride*altura`) ou pelo texto
  (`crates/render/src/servidor.rs:L50-L52`, `L103-L104`).
- Pré-condições verificadas: `len != 0` (`L176-L178`).
- Implícitas: `len` cabe em `off_t`; `memfd_create` disponível (kernel ≥ 3.17); o processo
  pode criar memfd.
- Nada valida `len` contra `MAX_BITMAP_BYTES` aqui; o chamador já limitou por geometria.

**Outputs & Effects:**
- `Ok(Memfd { fd, len })` com fd `CLOEXEC` e selável.
- `Err(InvalidInput)` para zero; `Err` de syscall ou `ftruncate`.
- Efeito: objeto de memória anônimo com tamanho fixado, ainda **sem selos** e gravável.

**Block-by-Block:**

```rust
// L176-L189
if len == 0 { return Err(InvalidInput); }
let raw = unsafe { syscall(SYS_memfd_create, nome.as_ptr(),
                           MFD_CLOEXEC | MFD_ALLOW_SEALING) as RawFd };
if raw < 0 { return Err(...); }
```
- **What:** cria o fd anônimo com permissão de selagem e `CLOEXEC`.
- **Why here:** sem `MFD_ALLOW_SEALING` não haveria como selar depois; sem `CLOEXEC` o fd
  vazaria para `exec`.
- **Assumes:** o nome é uma C string válida; o kernel suporta `memfd_create`.
- **Establishes:** fd novo, exclusivo, selável.
- **Depended on by:** `mapear_para_escrita`, `selar` e o `SCM_RIGHTS` de resposta.

```rust
// L191-L196
let fd = unsafe { OwnedFd::from_raw_fd(raw) };
if unsafe { libc::ftruncate(fd.as_raw_fd(), len as libc::off_t) } != 0 {
    return Err(io::Error::last_os_error());
}
```
- **What:** fixa o tamanho.
- **Why here:** `mmap` e o `fstat` do consumidor precisam do tamanho desde já; o selo de
  crescimento depois impede alteração.
- **Assumes:** `len as off_t` não trunca; em Linux 64-bit, sim. Em 32-bit, `usize` de 32 bits
  e `off_t` de 64 bits, também cabe.
- **Establishes:** arquivo de exatamente `len` bytes, preenchido com zeros.
- **Depended on by:** `mapear_para_escrita` (que usa `self.len`), `selar` (que exige tamanho
  estável) e `validar_bitmap` no consumidor (que compara com `stride*altura`).

**Cross-Function Dependencies:**
- Callees: `memfd_create`, `ftruncate` (syscalls).
- Callers: `bitmap`/`bitmap_tile`/`memfd_texto` (`crates/render/src/servidor.rs:L52`, `L79`, `L104`).
- Shared state: nenhum.
- Invariant coupling: `len` é guardado em `Memfd.len` e usado por `mapear_para_*`; se o
  arquivo for truncado externamente antes do selo, o mapeamento pode falhar com `SIGBUS`.
  O selo `F_SEAL_SHRINK` (`L162`) só é aplicado em `selar`.

**Open Questions:**
- O `len` de texto é o tamanho UTF-8 após corte (`crates/render/src/servidor.rs:L379-L380`);
  de bitmap, `stride*altura`. Não há checagem de `len` máximo nesta função; um chamador novo
  que passasse um valor enorme criaria um memfd enorme (o rlimit `RLIMIT_FSIZE` do renderizador
  é 512 MiB, `crates/confinamento/src/lib.rs:L319`).
- O nome não é sanitizado; é literal, então não há conteúdo do PDF nele.
