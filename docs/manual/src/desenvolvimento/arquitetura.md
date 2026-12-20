<!-- @v:1.0 @h:cps1 @t:dominio @s:ativo @c:docs/manual/src/desenvolvimento/arquitetura.md fixes: - deps: docs/manual/src/seguranca/vetores.md -->
# Arquitetura

## 1. Princípio

O código que **interpreta o PDF** (poppler/cairo/FreeType) nunca roda no processo da interface.
A GUI só vê bitmaps validados e dados do documento; o renderizador só vê um descritor de arquivo,
nunca um caminho, e não tem rede, `exec`, escrita em disco nem acesso a GPU.

```text
             ┌────────────────────────────┐   socketpair SEQPACKET    ┌──────────────────────────┐
 usuário ──▶ │ GUI `cps` (GTK4/libadwaita)│ ── pedidos/respostas ───▶ │ `cps-render` (poppler)   │
             │ abre o arquivo (fd)        │ ◀── fd do PDF (SCM_RIGHTS)│ recebe só o fd           │
             │ nunca lê bytes do PDF      │ ◀── memfd selado ──────── │ Landlock + seccomp       │
             │ valida tudo que recebe     │     (pixels por ladrilho) │ sem rede/exec/fs         │
             └────────────────────────────┘                           └──────────────────────────┘
```

## 2. Processos

- **`cps`** (`crates/gui`): GTK4 + libadwaita. Não depende de poppler (portão `make no-poppler`).
  Abre o PDF, lança o renderizador, envia o descritor, recebe memfd e monta a tela.
- **`cps-render`** (`crates/render`): poppler-glib + cairo. Um processo por documento. Aplica
  higiene + Landlock + seccomp **antes** de receber/interpretar o PDF (Linux). Modo `--png` existe
  para depuração; modo `--socket <fd>` (Linux) e `--stdio` (Windows) são os usados pela GUI.
- **`cps-voz`** (`crates/voz`, só Linux): eSpeak NG estático num processo confinado, usado quando
  não há speech-dispatcher ou quando "usar sempre a voz interna" está ligado; devolve PCM em memfd
  selado (C-12 no `contracts.md`).

O binário do renderizador é lançado com `pre_exec`/`dup2` na posição 3 (Linux); no Windows nasce
em AppContainer LPAC com pipes no stdio e handle do PDF duplicado pela GUI. Nenhum outro descritor
é herdado.

## 3. Protocolo

`Cargo` crates: `protocolo` (puro, `forbid(unsafe_code)`), `transporte` (FFI de socket/memfd),
`confinamento` (Landlock/seccomp), `render`, `gui`.

Quadro fixo de 12 bytes (`versão u16`, `tipo u16`, `id u32`, `tamanho u32`) + corpo `postcard`.
Mensagem máxima de 64 KiB; pixels e texto nunca vão no socket.

### Pedidos (GUI → renderizador)

| Mensagem | Uso |
|---|---|
| `Abrir { senha? }` | primeiro pedido; o fd do PDF acompanha por `SCM_RIGHTS` |
| `Tamanho { pagina, escala }` | dimensões da página em pixels na escala atual |
| `Tile { pagina, escala, x, y, largura, altura }` | ladrilho recortado; o servidor limita à página |
| `Miniatura { pagina, largura }` | miniatura para o painel |
| `Renderizar { pagina, escala }` | página inteira (depuração; a GUI usa tiles) |
| `SelecionarTexto { pagina, retângulo }` | texto da área, devolvido em memfd selado (≤ 4 MiB) |
| `Buscar { pagina, termo }` | achados da página (≤ 256 retângulos) |
| `Encerrar` | saída limpa |

### Respostas (renderizador → GUI)

`Aberto { paginas, javascript, anexos, midia }`, `Tamanho`, `Tile`, `Miniatura`, `TextoSelecionado`, `Achados` (com `pagina_largura`/
`pagina_altura` no tile), `Pagina` (inteira) e `Erro { codigo }` (1 abrir, 2 sem documento,
3 página, 4 geometria, 5 bitmap, 6 resposta acima do teto).

### Validação na GUI (fronteira de confiança)

Selos são lidos **antes** do tamanho do memfd. Todo bitmap passa por: dimensões > 0 e ≤ 16 384, `stride == largura*4`, bytes ≤ 256 MiB, tamanho real
do memfd igual a `stride*altura`, e selos `F_SEAL_SHRINK|GROW|WRITE|SEAL` presentes. Só então é
mapeado `PROT_READ` e vira `GdkMemoryTexture`. Resposta com `id` inesperado é descartada; erro de
protocolo encerra a exibição e vira mensagem.

## 4. Pixels: memfd selado

O renderizador cria `memfd_create`, escreve via cairo no mapeamento, **desmapeia** e só então aplica
os quatro selos (uma escrita viva faria `F_SEAL_WRITE` falhar). O fd segue no `SCM_RIGHTS`; a GUI
confere `fstat` e `F_GET_SEALS` **antes** de mapear. O renderizador não pode mais alterar os bytes.

## 5. Desenho: ladrilhos, cache e assincronismo

- Rolagem contínua: uma “slot” por página (até 2 000) num `GtkBox` vertical; páginas ainda não
  medidas usam 612×792 pt como estimativa e são corrigidas quando `Tamanho` chega. Só as slots que
  cruzam a viewport pedem `Tamanho`/`Tile`; a página atual é a que cobre o centro da viewport.
- A página é dividida em tiles de 512×512 px na escala atual.
- A GUI pede só o visível + 256 px de margem, com até 32 pedidos pendentes.
- Cache LRU na GUI por `(página, escala em milésimos, tx, ty)`; teto de 192 MiB.
- Pedidos rodam numa thread que possui o socket; respostas voltam por canal e são aplicadas no
  `MainContext` do GTK. A interface nunca bloqueia esperando render.
- Trocar página/zoom invalida respostas antigas por `id`; tiles obsoletos são descartados (o worker
  ainda os processa; melhoria em R-21).

## 6. Confinamento do renderizador

Ordem: **higiene → Landlock → seccomp**, antes do primeiro byte do PDF. Qualquer falha encerra o
processo (fail closed).

- Higiene: `close_range(4+)`, `chdir("/")` + `PWD=/`, `PR_SET_NO_NEW_PRIVS`, `DUMPABLE=0`,
  `PDEATHSIG=SIGKILL`, rlimits (AS 2 GiB, CPU 300 s, FSIZE 512 MiB, NOFILE 32, CORE 0).
- Landlock (ABI ≥ 4): trata **todos** os direitos de fs que a ABI do kernel conhece (`direitos_fs`:
  REFER ≥ 2, TRUNCATE ≥ 3, IOCTL_DEV ≥ 5, RESOLVE_UNIX ≥ 9 — pedir bit desconhecido dá `EINVAL`);
  leitura só de `/usr/share/fonts`, `/etc/fonts`, `/usr/share/fontconfig`, `/usr/share/poppler` e
  cache/config de fontes do usuário. Sem regra de escrita. `BIND_TCP|CONNECT_TCP` sem regras →
  nenhuma conexão. `scoped = SIGNAL|ABSTRACT_UNIX` → não sinaliza fora nem usa socket abstrato.
- seccomp (x86_64 e aarch64; números da `libc` da arquitetura, outra arquitetura não compila): allowlist medida na fase 0 + socket/pthreads; lista de morte (socket, connect, exec,
  ptrace, mount, bpf, io_uring, pidfd_getfd…); `clone3 → ENOSYS` (fallback para `clone`), `clone` só
  com `CLONE_THREAD`; `mmap`/`mprotect` só sem `PROT_EXEC`; default `EPERM`; instalado com `TSYNC`.
- FSIZE **não é 0**: o memfd do bitmap é arquivo regular em tmpfs e `ftruncate` obedece ao limite.
  512 MiB impede gravar arquivo grande sem quebrar a renderização.

- Ambiente: o renderizador nasce com `env_clear` + allowlist (`HOME`, locale, `XDG_*_HOME`,
  `FONTCONFIG_*`), `PWD=/` e cwd `/`.
- Metadados (`chmod`/`chown`/`utime`/`xattr`) não são cobertos pelo Landlock; o seccomp os nega.

Sondas de fuga (processo próprio por caso): `passwd`, `home`, `tmp`, `fontes`, `higiene` e `chmod` negados;
`mprotect(PROT_EXEC)` e `kill` negados; `exec`, `socket` e `execveat` em memfd mortos por SIGSYS.

## 7. Conteúdo ativo

O pipeline não tem motor JavaScript. `has_javascript()` e `n_attachments()` são reportados e a GUI
mostra banner; nada é executado ou aberto. `Launch`, `GoToR`, `SubmitForm`, RichMedia/Flash, 3D e
mídia não têm caminho de execução. Mapa completo em [Vetores de ataque em PDF](../seguranca/vetores.md).

**Não reescrevemos o PDF**: sanitizar bytes não é fronteira de segurança e um reescritor novo seria
mais superfície. A fronteira é semântica neutralizada + parser isolado + dados validados + limites.

## 8. Por que não GPU

Medições (release): texto 43–57 ms a 100%, 153 ms a 300%; documento de 477 páginas abre no mesmo
custo por página. O gargalo era re-render sem cache, não CPU. Rasterizar em GPU exigiria outro motor
(Skia/PDFium) ou shaders e daria ao processo do PDF acesso a `/dev/dri` e ao driver. A GUI já compõe
as texturas na GPU pelo GTK. Reavaliar só se tiles+cache não bastarem.

## 9. Estrutura

```text
crates/protocolo      mensagens, tetos, (de)serialização — sem GUI nem poppler
crates/transporte     socketpair, SCM_RIGHTS, memfd selado, mapeamento
crates/confinamento   Landlock, seccomp, higiene, rlimits (Linux); AppContainer/job (Windows)
crates/render         cps-render: poppler + cairo + servidor + detector de conteúdo ativo
crates/telemetria     eventos e latências locais (nunca conteúdo)
crates/voz            cps-voz: voz interna Linux confinada + pacotes .cpsvoz
crates/gui            cps: GTK4/libadwaita, canvas de tiles, temas/visão, impressão, voz, i18n
docs/manual           manual mdBook (este manual)
docs/opencode         notas de engenharia: radar, padrões de erro, relatório do CI
docs/fase0            verificação experimental e protótipos
scripts/              CI, capturas de tela, executor de testes pesados
Makefile              fmt, clippy -D warnings, test, audit, deny, no-poppler, mutants
```
