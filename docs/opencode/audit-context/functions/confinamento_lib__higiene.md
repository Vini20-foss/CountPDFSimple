<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/confinamento_lib__higiene.md fixes: - deps: ../DOSSIER.md -->
## `higiene` em crates/confinamento/src/lib.rs (L296-L334)

**Purpose:** limpar o processo antes das camadas de segurança: fechar fds herdados, fixar o
cwd, zerar dumpability, garantir morte com o pai e apertar rlimits.

**Inputs & Assumptions:**
- Nenhum parâmetro; processo atual.
- Pré-condição implícita: socket do protocolo em fd 3; `close_range(4, MAX)` fecha todo o
  resto (`L299`). O fd 3 **não** é validado.
- Pré-condição implícita: `chdir("/")` é permitido (não há Landlock ainda).
- Assumida: `setenv`, `prctl` e `setrlimit` disponíveis e permitidos.
- Nada verifica se há fds 0/1/2 abertos ou se são apropriados; o `main` já os redireciona
  para `/dev/null` no spawn (`crates/gui/src/main.rs:L520-L522`).

**Outputs & Effects:**
- `Ok(())` se `close_range`, `chdir` e todos os `setrlimit` funcionarem.
- `Err` nesses casos; **não** verifica retorno de `setenv`, `PR_SET_DUMPABLE`,
  `PR_SET_PDEATHSIG` (`L309-L313`).
- Efeitos: fds ≥ 4 fechados; cwd e `PWD` = `/`; dumpable 0 (se funcionar); `SIGKILL` ao
  morrer o pai (se funcionar); `RLIMIT_AS` 2 GiB, `RLIMIT_CPU` 300 s, `RLIMIT_FSIZE` 512 MiB,
  `RLIMIT_NOFILE` 32, `RLIMIT_CORE` 0 (`L316-L322`).

**Block-by-Block:**

```rust
// L299-L302
let rc = unsafe { libc::syscall(libc::SYS_close_range, 4u32, u32::MAX, 0u32) };
if rc != 0 { return Err(...); }
```
- **What:** fecha todos os fds ≥ 4.
- **Why here:** antes de qualquer biblioteca abrir arquivos, para não herdar descritores do
  pai.
- **Assumes:** o socket está em 3; `close_range` existe (kernel ≥ 5.9).
- **Establishes:** universo de fds do renderizador restrito a 0..3.
- **Depended on by:** `landlock`/`seccomp`, que abrem fds temporários com números ≥ 4.

```rust
// L304-L313
chdir("/");
setenv("PWD", "/", 1);
prctl(PR_SET_DUMPABLE, 0, ...);
prctl(PR_SET_PDEATHSIG, SIGKILL, ...);
```
- **What:** fixa o diretório e aplica proteções de processo.
- **Why here:** `chdir`/`PWD` evitam que glib/fontconfig resolvam caminhos relativos ao
  diretório do usuário; dumpable e parent-death reduzem exposição e órfãos.
- **Assumes:** o retorno de `prctl` é confiável; **não é checado**. Em falha, o processo
  continua sem as proteções.
- **Establishes:** cwd `/`; intenção (não garantia) de dumpable 0 e morte com o pai.
- **Depended on by:** EP-CPS-04 (getcwd/PWD) e a política de órfãos.

```rust
// L316-L332
let limites = [(RLIMIT_AS, 2GiB), (RLIMIT_CPU, 300), (RLIMIT_FSIZE, 512MiB),
               (RLIMIT_NOFILE, 32), (RLIMIT_CORE, 0)];
for (recurso, valor) in limites { setrlimit(...)? }
```
- **What:** aplica limites de recurso.
- **Why here:** contém consumo de memória, CPU, disco (memfd) e fds antes do parse.
- **Assumes:** `RLIMIT_AS` 2 GiB é suficiente para o maior bitmap permitido (256 MiB) mais
  bibliotecas; `RLIMIT_FSIZE` 512 MiB cobre o memfd; `RLIMIT_NOFILE` 32 cobre socket + PDF +
  memfd + arquivos de fonte temporários.
- **Establishes:** tetos de recurso; o kernel os aplica a partir daqui.
- **Depended on by:** toda a operação de render; uma falha aqui é fatal.

**Cross-Function Dependencies:**
- Callees: `close_range`, `chdir`, `setenv`, `prctl`, `setrlimit` (syscalls).
- Callers: `aplicar` (`L467`).
- Shared state: fds, cwd, env, rlimits do processo.
- Invariant coupling: `Memfd::criar` depende de `RLIMIT_FSIZE` para conter o tamanho; a GUI
  não vê esses limites.

**Open Questions:**
- Os três retornos ignorados (`setenv`, `PR_SET_DUMPABLE`, `PR_SET_PDEATHSIG`) são a única
  parte explicitamente fail-open desta função. O que acontece se `PDEATHSIG` falhar por o
  pai já ter morrido? O filho segue vivo sem sinal.
- `RLIMIT_NOFILE = 32` é apertado; Landlock abre um diretório por regra e fecha em seguida
  (`L340-L359`), então o pico é pequeno. Mas o número não é derivado de nada; um novo
  arquivo aberto durante o parse pode falhar com `EMFILE` e virar erro de render.
- `close_range` não tem fallback para kernels antigos nem verificação de que o fd 3
  sobreviveu.
