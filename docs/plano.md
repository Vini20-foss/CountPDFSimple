<!-- @v 1.0 · 2026-11-22 -->
<!-- @C 1.0 2026-11-22: criação; plano em aberto (opção C da discussão do zathura, radar R-76) -->

# Plano — leitor de PDF próprio com renderizador isolado (Rust + GTK4 + poppler)

Estado: **EM EXECUÇÃO** (iniciado em 22/11/2026). Este é o plano original, mantido como registro histórico;
o estado atual está em `docs/opencode/session_state.md` e as mudanças de desenho em `docs/manual/src/apendices/processo.md` §4.
Desvios principais: seccomp com BPF próprio (não `seccompiler`), FSIZE 512 MiB (não 0), Landlock com
direitos por ABI (mínimo 4), alvos x86_64 e aarch64, nome CountPDFSimple (`cps`/`cps-render`).
Contexto: Okular e toda a pilha VLC/Phonon removidos (EP-094); hoje o leitor é o `zathura-sandbox` (EP-095).
Este projeto substitui o zathura quando estiver pronto, com interface comum e isolamento mais forte.

---

## 1. Objetivo e princípio

Um leitor de PDF com aparência de leitor comum (barra de ferramentas, miniaturas, sumário, busca,
zoom, modo escuro), em que **o código que interpreta o PDF nunca roda no mesmo processo da interface**.

Princípio (igual ao leitor de PDF do Chromium):

```
            ┌──────────────────────────────┐   socketpair SEQPACKET    ┌─────────────────────────────┐
 usuário ─▶ │ GUI (GTK4)                   │ ◀──── mensagens ────────▶ │ renderizador (poppler)       │
            │ - abre o arquivo (fd)        │ ── fd do PDF (SCM_RIGHTS)▶│ - recebe SÓ o fd             │
            │ - nunca lê bytes do PDF      │ ◀── memfd selado ───────  │ - sem sistema de arquivos    │
            │ - valida tudo que recebe     │     (pixels da página)    │ - sem rede, sem exec         │
            └──────────────────────────────┘                           │ - Landlock + seccomp + rlimit│
                                                                       └─────────────────────────────┘
```

Um bug de memória no poppler (a classe de falha mais comum em leitores de PDF) compromete no máximo o
renderizador. De lá ele não lê arquivos, não abre conexões, não executa programas, não envia sinais
para fora e não fala com a GUI a não ser pelo protocolo, que a GUI trata como **entrada não confiável**.

Fora de escopo, de propósito: JavaScript em PDF (o poppler não executa e nós não vamos adicionar),
edição e gravação de PDF, formulários preenchíveis na v1, assinatura digital na v1.

---

## 2. Fatos do ambiente (levantados em 22/11/2026 — reconferir na fase 0)

| Item | Valor | Por que importa |
|---|---|---|
| Kernel | 7.2.x hardened, **Landlock ABI 10** | fs completo, rede TCP (ABI 4), escopo de sinais/abstratos (ABI 6), RESOLVE_UNIX (ABI 9), logs no audit (ABI 7) |
| userns sem privilégio | `kernel.unprivileged_userns_clone=1`, max 126311 | permite namespace de rede/PID vazio para o renderizador (camada extra opcional) |
| `kernel.yama.ptrace_scope` | 2 | processos do usuário não fazem ptrace entre si (bom para os dois lados) |
| gtk4 / libadwaita | 4.24.1 / 1.10.0 | interface |
| poppler / poppler-glib / poppler-data | 26.11.0 / 26.11.0 / 0.4.12 | motor; **`poppler_document_new_from_fd` existe** → o renderizador não precisa de caminho de arquivo |
| poppler-glib também tem | `poppler_page_render`, `get_text_layout`, `find_text`, `get_link_mapping`, `get_selected_text` | tudo o que a interface precisa sai do renderizador como dado |
| cairo / fontconfig | 1.18.6 / 2.18.4 | rasterização e fontes (o ponto mais chato do sandbox, ver 5.3) |
| libseccomp | 2.6.0 | se usarmos a crate `libseccomp`; alternativa pura Rust: `seccompiler` |
| Rust | rustup (rustc 1.99), `cargo-audit` instalado | |
| Portal | xdg-desktop-portal 1.22 + portal KDE 6.8 | seletor de arquivos fora da GUI (FileChooser) e abrir links (OpenURI) |
| Tema GTK no KDE | `breeze-gtk` **não instalado** | decidir aparência (ver 9) |

Lições já aprendidas neste sistema que entram no desenho:
- EP-093: Landlock nega REFER por padrão; tratar todos os direitos explicitamente e testar o que a biblioteca faz.
- EP-095: GLib chama `getcwd` quando `PWD` diverge do diretório atual → um filtro seccomp sem isso **mata o
  processo**. Regra do projeto: renderizador sempre com `chdir("/")` + `PWD=/`, e filtro começa em modo LOG.
- Deny do AppArmor não é registrado no audit; Landlock e seccomp sim (tipos 1423/1424 e SECCOMP).
- O audit 4.2.1 não decodifica os tipos do Landlock: usar `--raw` (ver `claude_execs/brave-confinado/consultar-eventos.py`).

---

## 3. Arquitetura

### 3.1 Processos

1. **`leitor` (GUI)** — GTK4. Janela, eventos, cache de texturas, diálogos. Não linka com o poppler
   (garantido no `Cargo.toml` do crate da GUI e conferido com `ldd`/`readelf -d` em teste automatizado).
2. **`leitor-render` (renderizador)** — binário separado, linkado com poppler-glib + cairo. Um processo
   **por documento aberto** (um PDF malicioso não enxerga outro). Lançado pela GUI com `posix_spawn`/
   `Command` com ambiente mínimo e fds fechados; aplica o próprio confinamento **antes de tocar no PDF**.
3. (Opcional, fase 5) **lançador confinado da GUI**, no modelo do `brave-confinado`, para a GUI também ter
   Landlock/sem rede. A GUI é menos exposta (não interpreta PDF), mas recebe dados do renderizador.

### 3.2 Por que binário separado e não só `fork()`

- O renderizador nasce com memória limpa (sem a heap da GUI, sem tokens, sem conexões D-Bus/Wayland).
- `execve` de um caminho fixo (`/usr/local/libexec/leitor/leitor-render`, root:root 0755) impede que um
  processo do usuário troque o binário; a GUI confere o hash esperado opcionalmente (como o ghostd faz).
- Permite compilar o renderizador com flags diferentes (ASan nos testes, `-C relocation-model=pie` etc.).

### 3.3 Fluxo de abertura

1. Usuário escolhe o arquivo (portal FileChooser ou argumento do `.desktop`).
2. GUI abre `O_RDONLY | O_CLOEXEC` (com `O_NOFOLLOW` só no último componente se vier de argumento),
   `fstat`: tem de ser arquivo regular; tamanho ≤ limite configurável (padrão 512 MiB).
3. GUI cria `socketpair(AF_UNIX, SOCK_SEQPACKET | SOCK_CLOEXEC)`, lança o renderizador passando só a ponta
   dele (fd 3) e envia o fd do PDF por `SCM_RIGHTS` na primeira mensagem.
4. Renderizador: `poppler_document_new_from_fd(fd, senha)` → responde `Aberto{páginas, tamanhos, metadados
   saneados}` ou `PrecisaSenha` ou `Erro{código}`.
5. Senha: GUI pergunta (campo de senha GTK, sem histórico) e reenvia; nunca registra em log.

---

## 4. Protocolo GUI ⇄ renderizador

### 4.1 Transporte

- `SOCK_SEQPACKET`: fronteira de mensagem garantida pelo kernel; sem parser de stream.
- Mensagem = cabeçalho fixo `{versão: u16, tipo: u16, id: u32, tamanho: u32}` + corpo `postcard`/`bincode`
  (serde, formato sem campos dinâmicos de tipo). Tamanho máximo por mensagem: 64 KiB; pixels nunca vão no
  socket, vão em **memfd**.
- Pixels: renderizador cria `memfd_create("pagina", MFD_CLOEXEC | MFD_ALLOW_SEALING)`, escreve o bitmap
  (ARGB32 premultiplicado, formato do cairo), aplica `F_SEAL_SHRINK | F_SEAL_GROW | F_SEAL_WRITE | F_SEAL_SEAL`
  e envia o fd. GUI confere os selos com `F_GET_SEALS` **antes** de mapear (senão o renderizador poderia
  mudar os bytes depois da validação), confere `fstat.size == stride*altura`, e mapeia `PROT_READ` → `GdkMemoryTexture`.

### 4.2 Mensagens (v1)

GUI → renderizador:
`Abrir{senha?}`, `Renderizar{id, página, escala, rotação, recorte(x,y,w,h)}`, `Miniatura{página, largura}`,
`Texto{página}` (layout para seleção), `Buscar{texto, página_inicial, maiúsculas?}`, `Links{página}`,
`Sumario`, `Anexos`, `ExtrairAnexo{índice}` (fase 6), `Cancelar{id}`, `Encerrar`.

Renderizador → GUI:
`Aberto{…}`, `PrecisaSenha`, `Pagina{id, largura, altura, stride, memfd}`, `Texto{retângulos, string}`,
`Achados{página, retângulos}`, `Links{lista}`, `Sumario{árvore}`, `Erro{id, código}`.

### 4.3 Validação na GUI (o renderizador pode estar comprometido)

- Toda dimensão com teto: largura/altura ≤ 16384 px, bytes por bitmap ≤ 256 MiB, páginas ≤ 100 000,
  links por página ≤ 10 000, profundidade do sumário ≤ 64, nós ≤ 50 000, string ≤ 64 KiB, UTF-8 válido.
- Coordenadas: finitas, dentro da página (com folga), sem NaN/inf.
- Resposta só é aceita se casar com um `id` pedido e ainda pendente; resposta não pedida = encerra o
  renderizador e mostra "documento travou/foi bloqueado".
- Destinos de link: tipos permitidos = página interna, URI `http(s)`/`mailto`. **Nada de `file:`, `launch`,
  JavaScript, comandos.** URI externa → diálogo mostrando o endereço completo → abrir pelo portal OpenURI
  (o navegador confinado, não a GUI).
- Metadados (título, autor) saneados: sem caracteres de controle, tamanho limitado; nunca interpretados como markup.
- Qualquer violação = matar o renderizador (SIGKILL pelo pidfd), registrar evento, oferecer reabrir.

### 4.4 Testes do protocolo

- `proptest`: ida e volta (serializar → desserializar) para toda mensagem; mensagens aleatórias e truncadas
  nunca causam pânico na GUI (o decodificador retorna erro).
- `cargo-fuzz` no decodificador da GUI (alvo principal: é a fronteira de confiança).

---

## 5. Confinamento do renderizador (o coração do projeto)

Ordem de aplicação no `main` do renderizador, **antes de ler o PDF**:

### 5.1 Higiene do processo
- `close_range(3+1, ~0)` (fica só stdin/out/err → `/dev/null` e o socket fd 3); `chdir("/")`; ambiente
  reduzido a `PWD=/`, `LANG`, `FONTCONFIG_*` se preciso (lição EP-095).
- `prctl(PR_SET_NO_NEW_PRIVS)`, `prctl(PR_SET_DUMPABLE, 0)` (sem core com conteúdo do PDF; impede leitura
  de `/proc/<pid>/mem` mesmo pelo mesmo uid), `PR_SET_PDEATHSIG(SIGKILL)` (morre se a GUI morrer).
- rlimits: `RLIMIT_AS` 2 GiB (configurável), `RLIMIT_CPU` alto mas finito, `RLIMIT_FSIZE` 0 (não grava
  arquivo nem que consiga abrir), `RLIMIT_NOFILE` 32, `RLIMIT_NPROC` = só threads necessárias, `RLIMIT_CORE` 0.
- Opcional (camada 2): `unshare(CLONE_NEWUSER | CLONE_NEWNET | CLONE_NEWIPC)` — rede vazia, IPC SysV isolado.
  Disponível aqui (userns habilitado), mas **não depender disso**: se falhar, seguir com Landlock+seccomp e
  registrar no log.

### 5.2 Pré-inicialização (o que precisa acontecer antes de fechar o sistema de arquivos)
- `FcInit()` e `FcConfigBuildFonts` (fontconfig lê `/etc/fonts`, `/usr/share/fonts`, cache) — ou deixar
  leitura das pastas de fonte permitida (5.3) e inicializar sob Landlock.
- Carregar todos os plugins/módulos dinâmicos que o poppler/cairo/glib possam pedir depois (`gconv`,
  `GIO modules` desligados com `GIO_USE_VFS=local`, `GIO_MODULE_DIR=/nonexistent`).
- Abrir `poppler-data` (CMaps) se for usado só sob demanda → liberar leitura de `/usr/share/poppler`.

### 5.3 Landlock (ABI 10, tudo tratado)
- `handled_access_fs` = **todos** os direitos (inclusive REFER, IOCTL_DEV, TRUNCATE, RESOLVE_UNIX).
- Regras: **somente leitura** (`READ_FILE | READ_DIR`) em: `/usr/share/fonts`, `/etc/fonts`,
  `~/.cache/fontconfig` (só leitura: o cache desatualizado só deixa mais lento), `/usr/share/poppler`,
  `/usr/lib` (`+ EXECUTE` só se algum módulo for carregado tarde; meta: zero `EXECUTE` depois da fase 0).
  Nenhuma escrita em lugar nenhum.
- `handled_access_net` = `BIND_TCP | CONNECT_TCP`, sem regras → nenhuma conexão TCP.
- `scoped` = `ABSTRACT_UNIX_SOCKET | SIGNAL`.
- `restrict_self` com `LOG_NEW_EXEC_ON` (e logs ligados): toda negação vai para o audit (tipo 1423).
- O fd do PDF chega aberto: o Landlock não interfere em fd já aberto (é o desenho desejado).

### 5.4 seccomp-bpf (lista permitida)
- Construída na fase 0 com `SECCOMP_RET_LOG` (registra sem bloquear) rodando o corpus de testes; depois vira
  `SECCOMP_RET_KILL_PROCESS` para o que for perigoso e `SECCOMP_RET_ERRNO(EPERM/ENOSYS)` para o que for
  inofensivo mas chamado por biblioteca (ex.: `getcwd`, `sched_getaffinity`) — para não repetir EP-095.
- Permitidas (estimativa a confirmar): `read`, `write`/`sendmsg`/`recvmsg` (só no fd 3 — filtrar por
  argumento), `pread64`, `lseek`, `fstat`/`newfstatat`/`statx`, `openat` (Landlock limita os caminhos),
  `close`, `mmap`/`munmap`/`mremap`/`madvise`/`brk`, `mprotect` **sem `PROT_EXEC`** (filtro por argumento),
  `memfd_create`, `fcntl` (selos), `ftruncate` (no memfd), `futex`, `clock_gettime`, `getrandom`,
  `rt_sigreturn`, `rt_sigprocmask`, `exit`, `exit_group`, `sched_yield`, `clone3`/`clone` **só com
  `CLONE_THREAD`** (se cairo/poppler usarem threads; senão proibir).
- Proibidas com KILL: `socket`, `connect`, `bind`, `execve`/`execveat`, `ptrace`, `process_vm_*`,
  `mount`/`unshare`/`setns` (depois do 5.1), `bpf`, `perf_event_open`, `keyctl`, `io_uring_*`, `userfaultfd`,
  `kexec_*`, `init_module`, `personality`, `prctl` com opções fora da lista.
- Arquitetura: filtrar `AUDIT_ARCH_X86_64` e matar outras (bloqueia o truque de syscalls x32/i386).
- Crate: `seccompiler` (pura Rust, usada no Firecracker) ou `libseccomp` (C, 2.6.0 no sistema). Decidir na fase 0.

### 5.5 Supervisão pela GUI
- `pidfd_open` no renderizador; GUI observa o pidfd no laço do GLib → morte detectada sem polling.
- Tempo máximo por pedido (ex.: 10 s para renderizar, 30 s para buscar) → `pidfd_send_signal(SIGKILL)`.
- Opcional: rodar o renderizador num `systemd-run --user --scope -p MemoryMax=… -p CPUQuota=…` (cgroup);
  avaliar custo de latência na fase 7.
- Reabertura automática após crash: no máximo 1 vez por documento; depois mostra o motivo.

### 5.6 Testes de fuga (obrigatórios antes de usar com PDF real)
Binário de teste do renderizador com modo `--sonda` (compilado só em testes) que, **depois** do
confinamento, tenta e precisa falhar: ler `/etc/passwd`, ler `~/.ssh`, listar `/home`, criar arquivo em
`/tmp`, `socket(AF_INET)`, `connect` para 127.0.0.1, conectar no socket Wayland e no D-Bus da sessão,
socket abstrato, `execve("/bin/sh")`, `kill(1, 0)`/`kill(pid da GUI)`, `ptrace(PTRACE_ATTACH, GUI)`,
`mprotect(PROT_EXEC)`, `memfd` + `execveat`, syscalls i386. Cada caso: resultado esperado + registro esperado
no audit (Landlock 1423 / SECCOMP). Mesmo padrão do `refer-20261122/testes/testar.py`.

---

## 6. Interface (GUI)

### 6.1 Funcionalidades v1 (visual "leitor comum")
- Barra superior: abrir, página atual/total (campo editável), anterior/próxima, zoom (−, %, +, ajustar
  largura, ajustar página), girar, busca, alternar painel lateral, menu (tema claro/escuro, sobre).
- Painel lateral com abas: **miniaturas** (renderizadas sob demanda, em baixa resolução) e **sumário** (outline).
- Área principal: rolagem contínua (padrão) ou página única; duas páginas lado a lado (fase 4b).
- Zoom com Ctrl+roda e pinça (touchpad); arrastar com botão do meio; atalhos comuns (Ctrl+F, Ctrl+O,
  Ctrl+±, Home/End, PgUp/PgDn, F11 tela cheia, F5 apresentação).
- Busca com destaque de todos os achados e navegação entre eles.
- Seleção de texto e copiar (o texto vem do renderizador; a GUI só monta a área de transferência).
- Links internos (pular página) e externos (com confirmação, ver 4.3).
- Modo escuro de verdade: inverter só o conteúdo da página (como o `recolor` do zathura), opcional.
- Arquivos recentes (só caminho + página, em `~/.local/state/leitor/recentes.json` 0600; opção de desligar).
- Arrastar e soltar arquivo na janela.

### 6.2 Fase 6 (depois da v1)
- **Impressão**: GUI pede ao renderizador bitmaps em 300 dpi por página → `GtkPrintOperation`. O PDF nunca
  vai para o subsistema de impressão (evita CUPS/filtros interpretando o arquivo).
- Anexos embutidos: listar; extrair só por "Salvar como" explícito, com aviso; nunca abrir automaticamente.
- PDFs com senha (fluxo da 3.3), propriedades do documento.

### 6.3 Desempenho
- Renderização em **ladrilhos** (tiles, ex.: 512×512) no zoom alto: só o que está visível + margem.
- Cache LRU de texturas na GUI (limite de memória), pré-busca da página seguinte.
- Pedidos cancelados quando o usuário rola rápido (`Cancelar{id}`); prioridade para a página visível.
- Meta: abrir PDF de 300 páginas em < 1 s até a primeira página; rolagem sem travar a interface (renderizador
  é outro processo, a GUI nunca bloqueia esperando).

---

## 7. Estrutura do código

```
~/.local/src/leitor-pdf/            (git local: user.name error, user.email error@localhost, core.hooksPath /dev/null)
├── Cargo.toml                      (workspace)
├── crates/
│   ├── protocolo/                  mensagens, limites, (de)serialização; sem dependências de GUI nem poppler
│   ├── confinamento/               Landlock, seccomp, rlimits, higiene (reaproveita a FFI do brave-confinado)
│   ├── render/                     binário leitor-render (poppler-glib + cairo); só depende de protocolo e confinamento
│   └── gui/                        binário leitor (gtk4-rs); depende de protocolo; NÃO depende de poppler
├── testes/                         sondas de fuga, corpus, scripts de audit
├── fuzz/                           cargo-fuzz: decodificador do protocolo (GUI) e entrada do renderizador
├── dados/                          .desktop, ícone, metainfo
└── deny.toml                       cargo-deny: licenças e fontes permitidas
```

- `#![forbid(unsafe_code)]` em `protocolo` e `gui`; `unsafe` só em `confinamento` (FFI) e no mínimo do
  `render`, cada bloco com comentário `// SAFETY:` (skill rust-unsafe-ffi).
- Bindings do poppler: crate `poppler-rs` (gtk-rs) **se** tiver `new_from_fd`; senão FFI mínima própria via
  `glib-sys`/`cairo-sys`. Verificar na fase 0.

---

## 8. Cadeia de suprimentos e licenças

- poppler é **GPL-2.0-or-later** → o projeto será **GPL-3.0-or-later** (ou GPL-2.0-or-later).
- `cargo-deny`: só crates.io, licenças compatíveis com GPL, sem duplicatas desnecessárias; `cargo-audit`
  (já instalado) no fluxo de commit; `Cargo.lock` versionado; dependências mínimas e revisadas.
- Motor alternativo avaliado: **PDFium** (o do Chromium, BSD, muito fuzzado pelo OSS-Fuzz) via
  `pdfium-render` — melhor robustez, mas **não está nos repositórios do Arch** (exigiria binário de terceiros
  ou compilar o PDFium: grande). MuPDF é AGPL. Decisão padrão: **poppler**, atualizado pelo pacman.
  O desenho por processo isolado permite trocar o motor depois sem mexer na GUI (só o `render` muda).

---

## 9. Aparência no KDE

- GTK4 puro segue o tema GTK configurado; `breeze-gtk` não está instalado hoje → sem ele, o GTK4 usa o
  Adwaita padrão. Opções: (a) GTK4 + **libadwaita** (visual GNOME moderno, consistente, ignora tema);
  (b) GTK4 puro + instalar `breeze-gtk` (visual próximo do KDE); (c) Qt6 via `cxx-qt` (nativo no KDE, mas
  bindings Rust menos maduros). Recomendação: **(a) ou (b)**, decidir com protótipo na fase 2.

---

## 10. Telemetria e perícia

- Landlock: negações no audit (1423) com `exe=…/leitor-render`; seccomp: registros SECCOMP.
- Estender `claude_execs/brave-confinado/consultar-eventos.py` (ou cópia) para mostrar `LEITOR-LANDLOCK` /
  `LEITOR-SECCOMP` por documento (o renderizador registra no próprio log o hash SHA-256 do PDF aberto, para
  correlacionar um bloqueio com o arquivo — sem registrar o conteúdo nem o caminho completo se for sensível).
- Na GUI: quando o renderizador morre por violação, mensagem "o documento tentou uma operação bloqueada"
  + horário, para buscar no audit. Isso é sinal forte de PDF malicioso (preservar o arquivo como evidência).
- Regra de audit opcional (padrão do `65-brave-extensoes.rules`): escrita no binário instalado do renderizador.

---

## 11. Fases, entregas e critérios de aceite

| Fase | Entrega | Aceite |
|---|---|---|
| **0. Verificação** (1–2 dias) | Protótipos descartáveis: `poppler_document_new_from_fd` renderizando para PNG; fontconfig sob Landlock só leitura; lista seccomp em modo LOG com o corpus; userns/netns funcionando; decisão `poppler-rs` vs FFI e `seccompiler` vs `libseccomp` | Relatório da fase 0 com o que mudou neste plano |
| **1. Renderizador CLI** | `leitor-render --png página arquivo` (sem confinamento) | Renderiza o corpus de teste; sem vazamento (valgrind/ASan) |
| **2. Protocolo + GUI mínima** | abrir, mostrar página, anterior/próxima, zoom fixo; memfd selado | proptest + fuzz do decodificador 1 h sem falha; GUI não linka poppler (teste) |
| **3. Confinamento** | 5.1–5.5 completos | Todas as sondas de 5.6 falham como esperado e aparecem no audit; corpus renderiza igual ao da fase 1 |
| **4. Interface v1** | 6.1 completo + desempenho 6.3 | Uso diário num PDF grande sem travar; teclado e mouse |
| **5. Confinamento da GUI** | lançador estilo brave-confinado (sem rede, Landlock, portal para arquivos) | GUI abre arquivo só via portal/argumento; sem TCP |
| **6. Extras** | impressão, senha, anexos, propriedades | impressão sem passar o PDF ao CUPS |
| **7. Robustez** | fuzz do renderizador com corpus (pdf.js, poppler, OSS-Fuzz), PDFs de CVEs antigos do poppler, bombas de descompressão/imagens gigantes | crash sempre contido; GUI se recupera; limites disparam em vez de travar a máquina |
| **8. Integração** | instalação em `/usr/local/{bin,libexec/leitor}` pelo executor contido, `.desktop`, padrão de PDF, registros (error_patterns/radar), remover zathura se desejado | Abrir PDF pelo gerenciador de arquivos, xdg-open e navegador (download) |

Ordem obrigatória: **3 antes de abrir qualquer PDF de fora** com o leitor novo.

---

## 12. Riscos e limitações conhecidas

- Bug do kernel (Landlock/seccomp/memfd) contorna tudo; mitigação: kernel hardened atualizado.
- Mesmo uid da sessão: o confinamento depende só de Landlock + seccomp + NNP + não-dumpable (sem separar
  usuário, de propósito: separar uid exigiria helper setuid, que é superfície pior).
- A GUI ainda processa dados vindos do renderizador (bitmaps, texto, coordenadas): a validação de 4.3 é
  crítica — é o que impede o salto renderizador → GUI. Fuzz contínuo nela.
- Fontes embutidas no PDF são interpretadas pelo FreeType **dentro do renderizador** (ok, contido); fontes
  do sistema só leitura.
- Recursos de PDF não suportados na v1 (formulários, assinaturas, 3D, multimídia) aparecem como "não
  suportado" — de propósito.
- Esforço grande e manutenção contínua (atualizações do gtk4-rs, poppler, Landlock). Reavaliar ao fim da
  fase 3 se vale seguir ou adotar o caminho B (Papers confinado).

---

## 13. Decisões em aberto (responder quando o projeto começar)

1. Nome do projeto e do binário.
2. Aparência: libadwaita ou GTK4 + breeze-gtk (seção 9).
3. `poppler-rs` ou FFI própria; `seccompiler` ou `libseccomp` (fase 0).
4. Namespace de rede/usuário como camada extra: sempre, opcional ou nunca.
5. Histórico de recentes: ligado ou desligado por padrão.
6. Manter o zathura-sandbox como alternativa depois da fase 8?

## 14. Referências

- Leitor de PDF do Chromium (PDFium em processo isolado): `chromium/src/pdf/` e documentação de sandbox do Chromium para Linux.
- Landlock: docs do kernel (userspace-api e admin-guide, v7.2).
- poppler-glib: `/usr/include/poppler/glib/` (API instalada) e documentação do poppler.
- Lições locais: EP-093 (REFER), EP-095 (getcwd/seccomp), `brave-confinado` (FFI Landlock, testes de fuga, consulta de audit).
