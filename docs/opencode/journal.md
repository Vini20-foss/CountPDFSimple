<!-- @v:0.1 @h:cps1 @t:journal @s:ativo @c:docs/opencode/journal.md fixes: - deps: - -->
# journal — CountPDFSimple

## 22/11/2026 — fase 0 (verificação)

- @log `poppler_document_new_from_fd` renderiza com o arquivo apagado antes da chamada → o poppler usa
  o fd, não o caminho. 65 páginas, ~14 ms/página.
- @log Landlock ABI 10 em runtime; todos os direitos (REFER, IOCTL_DEV, RESOLVE_UNIX) aceitos;
  fd aberto antes do `restrict_self` continua legível.
- @log `FcInit` funciona **depois** do Landlock somente-leitura; bitmap idêntico ao sem sandbox
  (`64ca0cc12edf8084`) → §5.2 do plano não precisa pré-inicializar fontes.
- @log `unshare(CLONE_NEWUSER|NEWNET|NEWIPC)` sem privilégio: rede vazia.
- @log seccomp sem root: 36 syscalls suficientes (0 traps, hash igual). `access` e `readlink` são de
  carga; `SECCOMP_RET_TRAP` devolve o número da syscall, não `-ENOSYS`.

## 22/11/2026 — fase 1 (renderizador CLI)

- @log `poppler-rs` 0.26.0 expõe `Document::from_fd`; adotada com `cairo-rs` 0.22.
- @log `cps-render --png 0 speex.pdf` gera PNG **byte-idêntico** ao protótipo FFI (mesmo SHA-256).
- @log `cairo-rs` 0.22 mudou `write_to_png` para `&mut impl Write` (não caminho).
- @log cargo-mutants: 53 mutantes, 46 mortos, 0 sobreviventes, 7 inviáveis (após teste de integração).
- @log valgrind: 768 B definitely lost (3 blocos) dentro do fontconfig; mesmo valor no protótipo sem
  crates → não é vazamento do projeto.

## 22/11/2026 — fase 2a (contrato e transporte)

- @log `protocolo`: quadro de 12 B + postcard; decodificador valida versão, tipo, tamanho e campos.
  16 testes, 4 proptests (roundtrip, bytes arbitrários, truncamento) e mutação 75/0.
- @log desvio do plano: `Aberto { paginas }` sem vetor de tamanhos — 100 000 páginas não cabem nos
  64 KiB por mensagem. Tamanho da página vem com o bitmap.
- @log `transporte`: socketpair SEQPACKET/CLEXEC, `SCM_RIGHTS` com `MSG_CMSG_CLOEXEC`, detecção de
  `MSG_TRUNC`; memfd com `F_SEAL_*` e mapeamento separado para escrita/leitura. 13 testes,
  mutação 158/0 (11 mutantes equivalentes: `|`↔`^` em bits disjuntos e `-1` sobrescrito pela syscall).
- @log gtk-rs 0.11/0.9 mudaram o nome dos crates: agora `gtk4` e `libadwaita` (não `gtk`/`adw`).
- @log portão `make no-poppler` confirma que `cps` não linka poppler.
- @log GUI compila mas ainda não foi aberta (exige sessão gráfica; verificação visual pendente).

## 22/11/2026 — fase 2b (renderizador em modo protocolo)

- @log `cps-render --socket <fd>`: recebe Abrir (fd do PDF por SCM_RIGHTS), Renderizar e Encerrar.
  Erros viram `Resposta::Erro` com códigos 1–5; mensagem malformada encerra o processo.
- @log bitmap vai em memfd: cairo escreve direto no mapeamento, o mapeamento morre **antes** de selar
  (`F_SEAL_WRITE` com mapeamento vivo falharia com EBUSY).
- @log três testes de integração sobem o binário real com `pre_exec`+`dup2` para o fd 3 e verificam
  Aberto, Pagina (200x100, stride 800, selos exatos) e os erros sem documento/fd.
- @log mutação do render: 60 mortos, 2 sobreviventes de guarda de `EINTR` (um equivalente sem sinal).

## 22/11/2026 — fase 2c (GUI consome o protocolo)

- @log a GUI lança `cps-render` ao lado do próprio binário, com `pre_exec`+`dup2` para o fd 3, e entrega
  o PDF por `SCM_RIGHTS`; o caminho nunca é enviado.
- @log bitmap validado antes de mapear: dimensões, `stride == largura*4`, tamanho real do memfd e selos
  completos; só então vira `gdk::MemoryTexture` (B8g8r8a8Premultiplied, ARGB32 do cairo em little-endian).
- @log `SO_RCVTIMEO` de 10 s na ponta da GUI evita congelamento infinito enquanto não há supervisão.
- @log passagem de argumento posicional para `adw::Application` falha ("cannot open files"): capturar o
  PDF antes e chamar `run_with_args(&[])`; o GApplication não deve interpretar o caminho.
- @log verificação visual: manual do Speex aberto pela GUI, página 1 de 65, tema escuro, controles ok.
- @log limitação conhecida: troca de mensagens é síncrona (UI espera até 10 s); vira assíncrona na fase 3.

## 22/11/2026 — fase 3 (confinamento)

- @log ordem no renderizador: higiene → Landlock → seccomp, tudo antes de receber/interpretar o PDF.
  Falha em qualquer passo encerra o processo (fail closed).
- @log higiene: `close_range(4+)`, `chdir("/")`+`PWD=/`, NNP, dumpable=0, `PDEATHSIG=SIGKILL`,
  RLIMIT_AS 2G/CPU 300/FSIZE 512M/NOFILE 32/CORE 0.
- @log RLIMIT_FSIZE **512 MiB, não 0**: memfd é arquivo regular em tmpfs e `ftruncate` do bitmap é
  sujeito ao limite; 0 quebraria toda renderização.
- @log seccomp: allowlist medida na fase 0 + socket/pthreads; lista de morte para exec/socket/ptrace/
  mount/bpf/io_uring/pidfd_getfd; `clone3` → ENOSYS (fallback para `clone`), `clone` só com
  `CLONE_THREAD`; `mmap`/`mprotect` só sem `PROT_EXEC`; default `EPERM`; instalado com TSYNC.
- @log Landlock: todos os direitos de fs (bits 0..=16), rede TCP sem regra, escopo sinal/abstrato;
  leitura só de fontes, fontconfig, poppler-data. Render de PDF real sob confinamento ok.
- @log sondas em processos próprios: arquivos negados, `mprotect(PROT_EXEC)` negado, `kill` negado,
  exec/socket/execveat morrem por SIGSYS.
- @log cadeia de suprimentos: `postcard` puxava `heapless 0.7` (10 avisos RustSec "unsound", sem
  correção) pela feature padrão; com `default-features = false` a árvore ficou limpa (0 avisos).

## 22/11/2026 — fase 4 (perfil de conteúdo ativo e mapa de segurança)

- @log novo campo no contrato: `Aberto { paginas, javascript, anexos }` (teto de 10 000 anexos).
  Detecção via `Document::has_javascript()` e `n_attachments()` no renderizador; a GUI só avisa.
- @log testes com PDFs sintéticos: OpenAction com `/JavaScript` → `javascript=true`; `/EmbeddedFiles`
  → `anexos>=1`; documento limpo → ambos falsos.
- @log decisão de arquitetura: **não reescrever/sanitizar bytes do PDF**. Risco real em imagem/vídeo/
  texto é corrupção de memória em JPX/JBIG2/FreeType, que isolamento e fuzz tratam; reescritor novo
  seria superfície nova. Vetores e status em `docs/seguranca-pdf.md`.
- @log pendência: a API de alto nível não expõe `PopplerAction.action_type`; classificar links
  (`Launch`, `GotoRemote`, `Javascript`, `file:`) exigirá FFI mínima em `poppler-sys` (R-14).

## 22/11/2026 — fase 4a (zoom e atalhos)

- @log zoom por botões (×1,25), `Ctrl+roda` e ajustar-à-largura; escala limitada a 25–800%.
  O bitmap é re-renderizado na nova escala (não é upscale de textura).
- @log atalhos: `Ctrl+O` abrir, `Ctrl+±` zoom, setas/PgUp/PgDn navegam, Home/End primeira/última.
- @log política confirmada: PDF com conteúdo ativo abre com banner de aviso; nada executa.

## 22/11/2026 — fase 4a (verificação e correção)

- @log bug corrigido: `atualizar_zoom()` dentro do `borrow_mut` de `trocar_bitmap` abortava o app ao
  abrir qualquer PDF. Rótulo agora é atualizado direto (EP-CPS-05).
- @log verificação real: clique no botão de zoom → 125%; `Page_Down` → página 2; `Ctrl++` → 125%.
  Capturas só da janela, em `XWayland` (`GDK_BACKEND=x11`).
- @log teste automatizado de GUI ainda não existe; a verificação foi manual e está registrada no
  journal. Fase 7 pode cobrir isso com `dogtail`/AT-SPI, se valer o custo.

## 22/11/2026 — fase 4b (painel lateral e miniaturas)

- @log protocolo ganhou `Miniatura { pagina, largura }` → `Miniatura { pagina, largura, altura, stride }`
  com memfd selado; largura limitada a 1024 px e mesma validação de bitmap na GUI.
- @log renderizador: função única `bitmap()` usada por página e miniatura (cairo escreve no memfd, sela
  depois de soltar o mapeamento).
- @log GUI: `Revealer` com `ListBox` de miniaturas, busca de miniaturas em `idle` (não congela a UI),
  seleção navega, destaque próprio para página exibida, rodapé `atual / total`, `Ctrl+B`/F9 alternam.
- @log ferramentas de captura (`xdotool`/`import`) são transientes: nenhum processo ficou rodando e
  nenhuma permissão de injeção de entrada é persistida; verificado ao fim.

## 22/11/2026 — ajustes pedidos no teste de uso

- @log campo de página no topo (`pág.`) aceita número + Enter e salta; seleciona o texto ao focar
  (seleção adiada para idle, senão o clique desfaz).
- @log zoom agora **amplia** de verdade: a página recebe o tamanho do bitmap (`set_size_request`), pode
  ficar maior que a janela e rola; `ContentFit::Contain` só dentro do tamanho real, sem esticar.
- @log arrastar com botão esquerdo move o documento ampliado (`GestureDrag` ajusta as barras); cursor
  `grab`/`grabbing`.
- @log atalhos passaram para fase de captura; setas/Home/End não são capturados quando o foco está no
  campo de página.
- @log verificado: 244% com rolagem, arrasto desloca a vista, salto para página 30.

## 22/11/2026 — base de desempenho (assíncrono + cache + miniaturas preguiçosas)

- @log pedidos agora vão para uma thread que possui o socket; respostas chegam por canal e são
  aplicadas no `MainContext`. A UI nunca bloqueia esperando render.
- @log resposta velha é descartada: todo pedido gera id novo (inclusive acerto de cache) e o worker
  pula renders cujo id não é mais o último — corrigida corrida em que uma página antiga podia aparecer.
- @log cache LRU de texturas na GUI (teto 192 MiB, chave página+escala); voltar página/zoom reaproveita.
- @log miniaturas: cada linha pede a sua ao ficar visível (`connect_map`), em vez de buscar até 2 000.
- @log medições (release): página texto 43–57 ms a 100%, 153 ms a 300%; documento de 477 páginas
  abre com o mesmo custo por página. Rasterização em CPU não é o gargalo; re-render e falta de cache eram.
- @log decisão registrada: **não** mover rasterização para GPU nesta fase — exigiria outro motor ou
  shaders e daria acesso a `/dev/dri`/driver ao processo que interpreta o PDF. GPU segue só na composição
  das texturas pela GUI. Ladrilhos (tiles) ficam como próximo passo para zoom extremo/páginas enormes.

## 22/11/2026 — validação de uso

- @log usuário testou a release com o manual de 65 páginas e aprovou: zoom, arrasto, painel, salto por
  página e resposta do cache. Nenhum defeito novo relatado.

## 22/11/2026 — ladrilhos (tiles)

- @log protocolo: `Tamanho` (página em px na escala) e `Tile` (recorte x/y/w/h); o renderizador recorta
  o que couber na página e devolve também as dimensões inteiras.
- @log renderizador: `bitmap_tile` usa `cairo.translate(-x,-y)` + `scale`; memfd selado como sempre.
- @log GUI: canvas `GtkFixed` com um `GtkPicture` por ladrilho 512×512; pede só o visível + 256 px de
  margem, no máximo 24 pendentes; cache LRU por (página, escala, tx, ty).
- @log verificado: 100%, 156%, 244% e 381% com texto nítido e sem emendas; salto para página 30 e
  arrasto funcionando sobre os ladrilhos.
- @log pendência: pedidos de tile de página já trocada ainda são processados (resposta descartada);
  um epoch no worker evita CPU desperdiçada em rolagem muito rápida (R-21).

## 22/11/2026 — mudança de casa e documentação

- @log projeto movido de `~/.local/src/countpdfsimple` para `/home/error/opencode/CountPDFSimple`
  (mesmo repositório git, histórico preservado).
- @log documentação criada: `docs/GUIA.md` (operação/atalhos/limites), `docs/ARQUITETURA.md`
  (processos/protocolo/confinamento), `docs/PROCESSO.md` (decisões, problemas, diferencial).
- @log limpeza: artefatos do `cargo-mutants` fora do índice (`.gitignore`), nota de seccomp corrigida
  para BPF próprio.
- @log documentado com honestidade: seleção/cópia e busca textual ainda **não** existem.

## 22/11/2026 — rolagem contínua

- @log páginas empilhadas num `GtkBox` vertical (slots); estimativa 612×792×escala até o `Tamanho`
  chegar, para o documento ter extensão de rolagem desde o início.
- @log só páginas que cruzam a viewport (mais margem) pedem `Tamanho`/`Tile`; página atual = a que
  cobre o centro da viewport.
- @log ↑/↓ e roda rolam; PgUp/PgDn rolam uma tela; ←/→ saltam página; campo `pág.` rola até a página.
- @log verificado: rolagem até a página 3, salto para a 30, zoom 156% em modo contínuo.
- @log limite: 2 000 páginas empilhadas; acima disso o salto por número continua funcionando.

## 28/11/2026 — seleção/cópia, busca e telemetria sombra

- @log protocolo: `SelecionarTexto` (retângulo em pontos) devolve texto em **memfd selado** (teto
  4 MiB, validação de tamanho/selos na GUI); `Buscar { pagina, termo }` → `Achados` com retângulos
  (≤256/página, `total` coerente, coordenadas finitas e ordenadas).
- @log renderizador: `find_text_with_options(IGNORE_DIACRITICS)` com conversão da origem de `y`
  (base→topo) para bater com a seleção; texto selecionado via `selected_text(Glyph)`.
- @log GUI: `gtk::Overlay` + `DrawingArea` por página desenha seleção (azul) e achados (âmbar) ao
  vivo; busca assíncrona com geração cancelável; menu lateral com destaque âmbar (`pagina-achado`)
  distinto do azul da página aberta e rótulo `pág. N • X achado(s)`.
- @log segurança do conteúdo copiado: UTF-8 validado, controle/ANSI e overrides bidi removidos antes
  do clipboard; memfd conferido por tamanho real + selos (nunca mapeado sem os quatro selos).
- @log decisão de fluxo com o usuário: verificação por **telemetria sombra local** (eventos e
  latências, sem conteúdo) + veredito do usuário; X11/automação só como último recurso.
- @log `crates/telemetria`: JSONL em `$XDG_STATE_HOME|~/.local/state/CountPDFSimple`, `0600`,
  rotação/truncagem 2 MiB, `CPS_TELEMETRIA=0` desliga; `#![forbid(unsafe_code)]`; 9 testes,
  22 mutantes mortos — 6 equivalentes aceitos (constante de política e fronteiras `>`→`>=` onde o
  tamanho nunca coincide exatamente com o limite).

## 28/11/2026 — correção do jitter ao arrastar

- @log causa provada pela telemetria: `grab_focus()` no overlay da página (feito para o Ctrl+C) fazia o
  `GtkScrolledWindow` rolar até o widget focado de forma assíncrona durante o gesto; aparecia como
  conteúdo tremendo/duplicado.
- @log correção: removido o foco no arrasto; `Ctrl+C` agora considera ter seleção (texto ou pedido em
  andamento) em vez de exigir foco; `kinetic_scrolling` desligado para não competir com o arrasto.
- @log verificação sem depender de pixels: entre `selecao_iniciada` e `texto_selecionado` não há mais
  `tamanho_chegou`/`tile_chegou` de páginas vizinhas; captura durante o arrasto mostra retângulo único.
- @log pan (botão do meio) segue movendo a vista como esperado, sem duplicação.

## 11/12/2026 — tremor do arrasto, Ctrl+F e cadeia de suprimentos

- @log tremor: a seleção viva era desenhada num `DrawingArea` do tamanho da página, invalidado a cada
  movimento (GTK4 não tem redraw parcial). Agora a seleção é um widget pequeno posicionado por margens;
  a página não é repintada durante o gesto. Verificado com captura durante o arrasto.
- @log `Ctrl+F` falhava ao focar o campo recém-revelado; foco adiado 60 ms.
- @log `cargo-audit` acusou 3 vulnerabilidades novas em `serde_json 1.0.154` (RUSTSEC-2026-0649/0650/0659)
  e crates yanked (`serde 1.0.229`, `pin-project-lite 0.2.18`); atualizado para serde_json 1.0.157,
  serde 1.0.230, pin-project-lite 0.2.19. Audit/deny limpos.

## 11/12/2026 — tier A (uso diário seguro)

- @log `LICENSE` GPL-3.0-or-later integral (texto local SPDX), sem rede.
- @log `make install` de usuário: `~/.local/bin/cps`, `~/.local/libexec/countpdfsimple/cps-render`,
  `.desktop` com Exec/TryExec absolutos, ícone SVG; `gio mime application/pdf` passou a apontar para
  o app (antes: zathura; `TryExec` relativo fazia o GLib descartar a entrada).
- @log descoberta do renderizador por candidatos: ao lado, `~/.local/libexec`, `/usr/local/libexec`
  (testes unitários).
- @log instância única: `HANDLES_OPEN` + uma `Tela` por processo; segunda chamada abre na janela
  existente (1 processo, 1 renderizador). `run_with_args(&[])` removido.
- @log documento morto: erro/timeout do worker mata o filho e marca o documento inutilizável, com
  mensagem; envios são bloqueados para não enfileirar contra processo morto.
- @log corpus hostil (8 casos: xref quebrado, MediaBox 1e6, 0 páginas, Kids recursivo, stream mentiroso,
  aninhamento 4000, truncado, lixo) no `make check`: nenhum sinal, nenhum timeout.

## 11/12/2026 — fuzz do decodificador

- @log harness `fuzz/` (cargo-fuzz) com alvo `decodificador`: alimenta bytes arbitrários em
  `decodificar_pedido`/`decodificar_resposta`; qualquer pânico é falha.
- @log 134 134 114 execuções em 61 s, nenhum crash. ASan não inicia neste kernel (shadow memory
  interleave com ASLR de alta entropia); rodado com `-s none`. Isso reduz detecção de erro de memória:
  o fuzz cobre pânico/SIGSEGV, não corrupção silenciosa. Anotado como limitação (R-22).
- @log `setarch -R` também não contornou; alternativa futura: `vm.mmap_rnd_bits=28` (root) ou ambiente
  com ASLR reduzido.

## 11/12/2026 — executor de testes pesados

- @log watchdog exercitado: renderizador morto (SIGKILL) com o documento aberto; ao navegar a GUI
  mostrou "renderizador encerrou (enviar: Pipe quebrado) — reabra o documento" e seguiu responsiva.
- @log `scripts/pesado.sh` adaptado do wifi-lab 1.7: tetos de memória/CPU/tarefas/E-S via
  systemd-run --user, lock, offline por padrão e TMPDIR obrigatoriamente no SSD separado
  (`/run/media/error/Backup/Experimentos/countpdfsimple-tmp`). Validado com `true` e
  `cargo test -p protocolo` (rc=0, io.max aplicado).
- @log regra: fuzz/corpus pesado só via `scripts/pesado.sh`, com temporários no disco separado.

## 11/12/2026 — cadeia de ferramentas

- @log inventário: dependências diretas já na última estável; 10 atualizações transitivas compatíveis
  e `target-lexicon` retido por dependente. Atualização do lock fica para o fim da campanha de fuzz.
- @log componentes rustup instalados em stable/nightly/1.99.1/1.100.1: clippy, rustfmt, llvm-tools,
  rust-src; miri no nightly.
- @log `make security` (audit+deny+geiger), `make miri` (protocolo, sem FFI) e `make fuzz` (via
  pesado.sh) adicionados; GUIA documenta cada ferramenta.

## 11/12/2026 — UX (trilha de design)

- @log brief e auditoria em `docs/opencode/ux-brief.md` e `ux-audit.md`;
  `project-execution` (trilha UI) e `audit-context-building` carregadas.
- @log incremento 1: estado vazio com CTA, spinner de carregamento, zoom desabilitado sem
  documento, foco fora do overlay, rótulos acessíveis, título com o nome do arquivo e rodapé
  vazio sem “—”. Evidência visual em `/tmp/opencode/ux-vazio2.png` e `ux-titulo2.png`.

## 11/12/2026 — fuzz do renderizador e atualizações

- @log fuzz do renderizador (poppler em processo) via `pesado.sh`: 832 979 execuções em 601 s,
  nenhum crash, com corpus-semente (speex, ijs, PCB) no disco de Backup. Sem ASan pela limitação de
  ASLR já registrada; cobre pânico/SIGSEGV/timeout (10 s), não corrupção silenciosa.
- @log `rustup update`: stable 1.99.1 → 1.100.1 (rustc 1.100.1), nightly 2026-12-10;
  clippy/rustfmt/llvm-tools/rust-src em todos os toolchains, miri no nightly.
- @log binários na última estável: cargo-audit 0.23.0, cargo-deny 0.22.3, cargo-mutants 27.1.0,
  cargo-fuzz 0.13.2, cargo-geiger 0.14.0, cargo-outdated 0.20.0 (novo).
- @log `cargo update`: 10 transitivas (borsh, getrandom, rand, toml*, cpufeatures, memchr, r-efi);
  `make check` verde e `make security` (audit+deny) verde.
- @log `make miri`: 14 testes do protocolo sem UB (4 proptests filtrados por `getcwd` sob isolamento);
  filtro do Makefile passou de `tests::` (casava `proptests::`) para `--skip proptests::`.
- @log `cargo geiger` exige manifest absoluto e sai com 2 quando há unsafe (esperado: libc/syscalls/FFI);
  `unsafe-audit` virou inventário documentado, fora do portão `security`.

## 11/12/2026 — auditoria da fronteira e correções

- @log dossiê `audit-context/` (42 funções, R1–R12): renderizador tratado como não confiável;
  confirmadas 4 lacunas e uma aceita por desenho.
- @log H1 CONFIRMADO: retângulo de busca acima de 16 384 pt fazia `codificar_resposta` falhar, `?`
  encerrava `servir` e o renderizador morria. Correção: resposta fora do teto vira `Resposta::Erro`
  (código 6); só erro de transporte encerra. Prova ponta a ponta com página 20 000×20 000
  (`render_erro 6`, processo vivo após novas buscas) e teste `render --bins`.
- @log H2 CONFIRMADO: `Erro` não limpava `tiles_pendentes`, `slot.pedidos`, `ids_tamanho`,
  `miniatura_ids` nem `paginas_buscadas` (spinner preso, 32 tiles travados, "Buscando…" eterno).
  Correção: limpa pelo `id` do frame; erro de busca contabiliza a página; resumo fecha.
- @log H4 CONFIRMADO (parcial): `sendmsg` com vários fds em um `cmsg` deixava os extras abertos e
  `MSG_CTRUNC` era ignorado. Correção: mantém o primeiro fd e fecha os demais; controle truncado é
  erro. Testes contam fds do mesmo inode.
- @log H3 endurecido: `Tile`/`Miniatura` reimpõem 1 024 de lado no consumidor (antes só 16 384);
  miniatura de página muito alta é reduzida para caber em 1 024.
- @log H5 aceito: worker serial e resposta com id trocado derrubam o renderizador (fail-closed);
  não há ressincronização, por desenho. Documentado em `contracts.md`.
- @log mutação: 447 mutantes (3 crates): 317 mortos; protocolo tinha 32 sobreviventes por falta de
  teste de `Tamanho`/`Tile` e fronteiras. Após testes novos: 157 mortos, **0 sobreviventes**,
  14 inviáveis.

## 11/12/2026 — revisão de fragilidades e confinamento

- @log revisão consolidada em `docs/opencode/revisao-fragilidades.md`: corrigidos nesta rodada,
  corrigíveis agora, dependentes de ambiente/terceiros e aceitos por desenho.
- @log R-24 fechado: `landlock()` sonda dois caminhos de sistema fora das regras após
  `restrict_self`; se algum abrir, `aplicar()` falha e o renderizador não sobe. Controle negativo por
  `fork` prova que a sonda acusa ausência de confinamento; 4 testes de sonda e GUI verdes.
- @log R-25 mitigado: tamanho do `RulesetAttr` passa a 16 bytes em ABI < 6 e 24 em ABI ≥ 6; só há
  prova em ABI 10 neste kernel.
- @log R-26 fechado: `setenv(PWD)`, `PR_SET_DUMPABLE` e `PR_SET_PDEATHSIG` têm retorno verificado;
  falha aborta o confinamento em vez de seguir sem a proteção.
- @log R-07 fechado: `MAX_TEXTO = MAX_MENSAGEM - 1024`; teste codifica senha no teto e confirma que
  cabe no quadro.
- @log radar reescrito (v0.2): fechados R-01/03/04/06/07/08/09/16/17/18/19/20/23/24/26; vivos R-02,
  R-05, R-10 (aceito), R-11, R-12, R-14, R-15, R-21, R-22, R-25, R-27 (aceito), R-28, R-29, R-30.

## 11/12/2026 — avaliação externa e correções (chmod, selos, ambiente)

- @log documentação lida inteira e conferida contra o código; suíte com ~100 testes verde.
- @log CONFIRMADO por teste: sob `aplicar()`, `chmod` mudou 0600→0777 de arquivo do usuário (leitura e
  escrita negadas). Landlock não cobre metadados; `chmod` estava na allowlist. Removido; sonda `chmod`
  (mesmo modo, alvo do usuário) falhava antes e passa depois (d39f906).
- @log referência: 16 páginas (speex, ijs, Ghostscript, WavPack) renderizadas pelo protocolo sob
  confinamento, hash estável entre execuções; idênticas após cada mudança do dia.
- @log selos antes do tamanho do memfd (36c31bb); corrida não reproduzida em teste.
- @log `env_clear` + allowlist no renderizador; teste executa `env` com o mesmo comando (5f95a72).

## 11/12/2026 — compatibilidade Debian 13 / aarch64

- @log versões do Debian 13 (sources.debian.org): GTK 4.18.6, libadwaita 1.7.6, poppler 25.03,
  glib 2.84, cairo 1.18.4, rustc 1.85 (1.99 no backports), kernel 6.12 (7.3 no backports).
- @log Landlock pedia 17 bits sempre → EINVAL em ABI < 9; `direitos_fs(abi)` + simulação das ABIs 4–9
  neste kernel (393072c).
- @log seccomp/constantes pela `libc` da arquitetura; `O_DIRECTORY` literal de x86_64 errado no ARM;
  teste dourado 57/39 em x86_64; `rustup target add aarch64-unknown-linux-gnu`; clippy aarch64 limpo nas
  crates puras (4c5fd08).
- @log features GTK/libadwaita descidas até o mínimo que compila: 4.12/1.5 (142618f).
- @log ferramentas: docker sem acesso (fora do grupo), sem podman/debootstrap/gh; há qemu-system-aarch64
  e kvm. `qemu-aarch64` (user) descartado para validar seccomp (EP-CPS-21).

## 11/12/2026 22:01 — instalação de usuário atualizada

- @log antes: `~/.local` tinha o build de 72d38c0 (cps 24f2a4aa, cps-render 4f246ec9), sem as correções do
  dia, e o leitor é o PDF padrão. Backup em `~/claude/claude_execs/countpdfsimple/trabalho/backup-20261211-220058/`.
- @log `make install` em fa85203: cps 9eab3c86, cps-render b2965fea (iguais a `target/release`).
- @log verificado no binário instalado: sonda `chmod` bloqueada (alvo segue 600); 7 sondas de negação ok;
  exec/socket/memfd_exec mortos por SIGSYS; 16 páginas de referência idênticas sob confinamento e com
  ambiente reduzido; `.desktop` e PDF padrão inalterados. Falta o teste de uso pela janela (usuário).
- @log reverter: copiar `cps` → `~/.local/bin/` e `cps-render` → `~/.local/libexec/countpdfsimple/` do backup.

## 11/12/2026 22:05 — ícone e atalho do menu

- @log ícone novo escolhido pelo usuário: páginas verdes sobrepostas + monograma CPS em traços
  (variante amarela guardada em `dados/icone/`; gerador `scripts/gerar_icone.py`). Prévia em claro/escuro,
  256→16 px: legível até 32 px.
- @log `.desktop` com pt_BR, Keywords e SingleMainWindow (desktop-file-validate ok); "Sobre" e ícone de
  janela usam o app id. `StartupWMClass` mantido `cps` (troca não verificada no X11).
- @log instalado (b038484) com backup em `~/claude/claude_execs/countpdfsimple/trabalho/backup-20261211-220522/`;
  binários e SVG idênticos ao build; `kbuildsycoca6` rodado; renderizador instalado: sonda chmod ok e
  16 páginas idênticas. Falta conferência visual do menu e da janela pelo usuário.
