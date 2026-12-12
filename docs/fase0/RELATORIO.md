<!-- @v:0.2 @h:le01 @t:dominio @s:ativo @c:/tmp/opencode/fase0/RELATORIO-FASE0.md fixes: - deps: poppler-rs 0.26.0 (avaliado) -->
# Fase 0 — relatório (22/11/2026)

Protótipos descartáveis em `/tmp/opencode/fase0`: Rust puro, `rustc -O`, zero crates, nada instalado.
Nenhuma alteração fora de `/tmp/opencode/fase0`. Este relatório é o entregável da fase 0 do plano.

## Ambiente reconferido (bate com §2)

Kernel 7.2.15-hardened1-3-hardened · Landlock **ABI 10** (consulta em runtime) · userns=1 ·
ptrace_scope=2 · poppler/poppler-glib/poppler-data 26.11.0/26.11.0/0.4.12 · gtk4 4.24.1 ·
libadwaita 1.10.0 · cairo 1.18.6 · fontconfig 2.18.4 · libseccomp 2.6.0 · rustc 1.99.1 ·
`poppler_document_new_from_fd` presente (poppler-document.h:317) e exportado por `libpoppler-glib.so.8`.

## P1 — render a partir de fd: OK

`fd2png`: abre o PDF, passa só o fd ao poppler.
- Speex manual: 65 páginas; abertura 1,5–3,1 ms; página 0 (612×792 pt) em ~12–18 ms.
- **Controle negativo**: `FASE0_UNLINK=1` apaga o arquivo depois do `open` e antes do `new_from_fd`;
  ainda renderiza (ijs_spec, 12 páginas, página 3). O poppler leu o descritor, não o caminho.
- Controle do hash: páginas e documentos distintos dão hashes distintos.

## P2 — Landlock ABI 10: OK

Ruleset com `handled_access_fs = bits 0..=16` (EXECUTE..RESOLVE_UNIX), `net = BIND|CONNECT_TCP`,
`scoped = SIGNAL|ABSTRACT_UNIX`: aceito pelo kernel; `restrict_self` ok; `/etc/passwd` negado depois;
**fd aberto antes do confinamento continua legível** (o modelo do PDF por SCM_RIGHTS funciona).

## P3 — fontconfig + poppler sob Landlock somente-leitura: OK

6 regras READ_FILE|READ_DIR (`/usr/share/fonts`, `/etc/fonts`, `/usr/share/fontconfig`,
`/usr/share/poppler`, `~/.cache/fontconfig`, `~/.config/fontconfig`), **zero** regras de escrita.
- `FcInit()` chamado **depois** do `restrict_self`: ok (`fcinit=1`).
- Criação de arquivo em `/tmp` negada.
- Bitmap **idêntico** ao render sem confinamento: `64ca0cc12edf8084` (612×792, 1 938 816 bytes).
- Implicação para o plano: a pré-inicialização de fontes do §5.2 **não é necessária**; o §5.3 passa.

## P4 — namespace de rede/usuário: OK (camada opcional viável)

`unshare(CLONE_NEWUSER|CLONE_NEWNET|CLONE_NEWIPC)` sem privilégio: ok; só `lo`; `connect` para
127.0.0.1:1 e 1.1.1.1:80 → `ENETUNREACH`.

## P5 — seccomp sem root: OK, com duas correções de desenho

Método: filtro clássico (arch x86_64 + allowlist, default `SECCOMP_RET_TRAP`); handler de SIGSYS lê
`si_syscall`. Sem audit e sem strace (ambos bloqueados: log root-only, yama=2).

- Iteração 1 (29 syscalls da estimativa §5.4): 6 traps (`access`, `readlink`, `fstatfs`, `unlink`,
  `chmod`, `getppid`) e hash **diferente** do baseline (`38965b10…`) → a estimativa do plano é
  insuficiente.
- Iteração 2 (36 syscalls): **0 traps** e hash **igual** ao baseline (`64ca0cc12edf8084`) → allowlist
  suficiente para este documento. Controle: `sync` (fora da lista) continua sendo sinalizado.

Varredura por syscall (trap de uma por vez, resto liberado):

| Classe | Syscalls |
|---|---|
| Carga real (mudam o bitmap, travam ou derrubam) | `read`, `fstat`, `access`, `readlink`, `openat`, `newfstatat`, `mmap`, `pread64`, `getdents64`, `getrandom`, `write`, `exit_group` |
| Chamadas, mas o resultado falso não mudou este bitmap | `close`, `lseek`, `munmap`, `brk`, `rt_sigprocmask`, `fcntl`, `unlink`, `chmod`, `fstatfs`, `futex` |
| Não observadas neste render | `mprotect`, `rt_sigaction`, `rt_sigreturn`, `sched_yield`, `getpid`, `exit`, `ftruncate`, `getcwd`, `getppid`, `sched_getaffinity`, `clock_gettime`, `prlimit64`, `memfd_create`, `statx` |

Duas descobertas que mudam o §5.4:
1. **Sem `access`/`readlink` o fontconfig degrada em silêncio** (não acha `fonts.conf`, bitmap sai
   diferente). São syscalls de carga, não ruído de biblioteca.
2. `SECCOMP_RET_TRAP` neste kernel/glibc **não retorna `-ENOSYS`**: o registrador fica com o número da
   syscall (`getpid=39`), ou seja, falha vira "sucesso falso". Para a lista final, negar fs com
   `EPERM`/`EACCES` (como o Landlock faria), **nunca `ENOSYS`** — foi o mesmo tipo de armadilha do
   EP-095 (`getcwd`).
3. O filtro foi instalado só na thread principal (sem TSYNC). Parte dos "não observados" pode ser
   chamada em thread de biblioteca; no renderizador real o filtro entra antes de qualquer thread, com
   `SECCOMP_FILTER_FLAG_TSYNC`.

## Decisões da §13 (fase 0)

- **poppler-rs 0.26.0** cobre `Document::from_fd(fd, password)` (Linux, feature `v21_12`) e o resto da
  API necessária. Decisão: usar a crate, sem FFI própria.
- **seccompiler vs libseccomp**: recomendação `seccompiler` (puro Rust, filtros declarativos), com um
  spike curto na fase 1 para confirmar TSYNC e comparação de argumentos. `libseccomp` fica como plano B.
- Nome/binário, aparência, namespace e recentes continuam em aberto (não bloqueiam a fase 1).

## Veredito

`APROVADO` para a fase 0 (itens 1–5). Incertezas residuais: allowlist/minimalidade real depende de
corpus (fase 7) e de threads com TSYNC; comportamento com fontes embutidas hostis não foi exercitado.
Nada indica mudança de arquitetura; as mudanças são de detalhe (§5.2 simplificado, §5.4 corrigido).
