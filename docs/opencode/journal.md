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

## 13–14/12/2026 — fork Windows: confinamento no Windows 11 real e bancada local (86c1225)

- @log decisão do mantenedor: fork exclusivo Windows, GTK 4 + libadwaita com tema Fluent, poppler
  mantido, código Linux continua compilando atrás de `cfg`. Prioridade: compatibilidade e UX
  Windows, **sem afrouxar o confinamento**.
- @log bancada: MSYS2 UCRT64 (rust 1.100.1) para gui/render; rustup `+1.99` MSVC para
  confinamento/transporte/telemetria/protocolo e `fmt`. ASLR do sistema nunca desligado: exceção
  só por executável do MSYS2 (`scripts/windows/excecao-aslr-msys2.ps1`, Pester).
- @log Git Bash da ferramenta falha nesta máquina (fork 0xC0000142): scripts rodam por
  `C:\msys64\usr\bin\bash.exe -l` com `MSYSTEM=UCRT64`, `CHERE_INVOKING=1` (EP-CPS-36).
- @log `cps.exe` de debug aberto com `Start-Process` gerou várias caixas "reinstale o programa"
  na tela do usuário (DLLs fora do PATH). Regra: abrir só pelo bash do MSYS2 com `nohup`
  (EP-CPS-37). O instalador (etapa 5) elimina a causa: DLLs ao lado do executável.

## 14–15/12/2026 — teste ofensivo e endurecimento no Windows

- @log renderizador passou a AppContainer **LPAC** (`ATRIBUTO_TODOS_OS_PACOTES`): no AppContainer
  comum a sonda leu `HKCU\…\RecentDocs` pelo SID S-1-15-2-1. ACL da bancada e da CI migrada para
  S-1-15-2-2 ("todos os pacotes restritos"); o script remove a regra antiga (Pester 32/32).
- @log estação de janelas e desktop próprios por renderizador: na `WinSta0`, mesmo em LPAC, ele
  abria o `Default`, copiava a tela e instalava gancho de teclado. Estação nomeada foi negada
  (EP-CPS-34); a sem nome funciona e o nome é lido de volta. Bloqueio de win32k fica de fora
  (0xC0000142, EP-CPS-35).
- @log `copiar_secao` exige `MEM_COMMIT` e recusa seção apoiada em arquivo;
  `transporte::abrir_documento` recusa `\\.\`, `\\?\` e `\\…\pipe\`, abre com
  `SECURITY_ANONYMOUS` e exige `FILE_TYPE_DISK` (EP-CPS-38).
- @log `crates/render/tests/hostil_windows.rs`: 39 PDFs hostis gerados (ações UNC/WebDAV,
  `Launch`, JS, bombas, decodificadores, recursão, xref em ciclo, anexo `.cmd`, vídeo RichMedia)
  com escutas em 127.0.0.1 e na 445: **nenhuma conexão**. Achado: recursão de fonte Type3 derruba
  o poppler (0xC0000005) mesmo com pilha de 8 MiB; contido no processo confinado, GUI mostra
  "renderizador encerrou — reabra o documento" (R-45, EP-CPS-39).
- @log sondas de fuga 14/14 (tela, teclado, área de transferência, registro, janelas, UNC, rede):
  todas negadas. Rede sob LPAC: `WSAStartup` 10107 virou pânico, sonda agora o captura.
- @log relato e telemetria: allowlist de campos; `casar_sem_caixa` corrige troca de nome com
  "İ"/"Ω" (índices de `to_lowercase` não batem com o original).

## 15/12/2026 — aviso de anexos/mídia e modo apresentação (9fd38a8)

- @log pedido do mantenedor: avisar **com educação** que, por segurança, abrir anexos e vídeos
  não está disponível, sem tentar o usuário a abrir em outro programa.
- @log detector próprio (`render::javascript::examinar` → `Conteudo { javascript, anexos, midia }`)
  acha `EmbeddedFile(s)`/`FileAttachment` e `RichMedia`/`Movie`/`Screen`/`Sound`/`Rendition`/`3D`,
  inclusive em object streams e com nomes escapados. Achado: anexo preso a anotação
  `FileAttachment` dava `anexos=0` pelo poppler (EP-CPS-40); agora `anexos=1`. Protocolo ganhou
  `Aberto.midia` (C-01).
- @log faixa curta + "Saiba mais" (`gui/src/conteudo_ativo.rs`); teste garante que o texto nunca
  sugere salvar, extrair ou abrir em outro programa.
- @log modo apresentação (`gui/src/apresentacao.rs`): F5, tela cheia, manual/automático 1–3600 s,
  pausa, repetir, início ou página atual; outro renderizador confinado numa thread com pré-busca
  das vizinhas; contagem só começa quando a página aparece; inibe protetor de tela. Teste achou
  estouro em `ajustar_intervalo(i64::MAX)` (EP-CPS-41). Preferências novas no formato estrito.
- @log verificado: clippy `-D warnings`, gui 58, render 34, protocolo 25, hostil 2/2 (39 casos),
  sondas 14/14; o mantenedor testou o app e aprovou. Commit 9fd38a8.

## 15/12/2026 — instalador (etapa 5): início

- @log levantamento: das medidas do modelo de ameaça (`windows-plano.md`), só a 5 (renderizador
  por caminho absoluto ao lado do `cps.exe`) existia. Faltavam 2 (autoverificação), 3 (busca de
  DLL restrita) e 4 (ambiente saneado), além do pacote e do Inno Setup.
- @log `Program Files` já concede RX a "TODOS OS PACOTES DE APLICATIVOS RESTRITOS" por padrão:
  o renderizador LPAC roda instalado sem mudar ACL nenhuma.
- @log dependências: `cps-render.exe` puxa 56 DLLs do UCRT64 (inclusive curl, nss e openssl,
  trazidos pelo poppler), `cps.exe` 61. Inno Setup não está instalado (download pendente de
  autorização do mantenedor).
- @log `confinamento::instalacao`: `restringir_busca_de_dll` (`SetDefaultDllDirectories`
  pasta do programa + System32, `SetDllDirectoryW("")`), `processo_elevado`, `pasta_gravavel`
  (cria arquivo oculto com `FILE_FLAG_DELETE_ON_CLOSE`), `arquivo_gravavel` (violação de
  compartilhamento conta como gravável: o acesso já foi concedido) e `locais_graveis`. Testes 3/3,
  inclusive DLL plantada no diretório atual que deixa de carregar.
- @log `gui/src/instalacao.rs`: remove `GIO_*`, `GTK_*`, `GDK_PIXBUF_*`, `GSETTINGS_*`, `GST_*`,
  `GOBJECT_*`, `GI_*`, `FONTCONFIG_*`, `FC_*`, `XDG_DATA_DIRS`, `XDG_CONFIG_DIRS` e
  `PANGOCAIRO_BACKEND` antes do GTK; `conferir()` devolve `Protegida`/`Elevado`/`Gravavel(n)`/
  `NaoConferida` (debug só confere com `CPS_VERIFICAR_INSTALACAO=1`, que só liga).
- @log medidas 3 e 4 ligadas: `cps.exe` e `cps-render.exe` chamam `restringir_busca_de_dll` antes
  de tudo (o renderizador sai com código 3 se falhar: falha fechada); o `cps.exe` limpa o ambiente
  e guarda o estado da autoverificação (`instalacao::definir_estado`). Faixa permanente com as
  cores de alerta do libadwaita (`--warning-bg-color`); relato ganhou a linha "Instalação".
- @log `cps.exe` de release passou a programa de janela (`windows_subsystem = "windows"`): antes
  abriria uma janela preta de console junto. Debug continua de console.
- @log ícone do Windows `dados/windows/cps.ico` gerado do SVG oficial verde por
  `scripts/windows/gerar-icone.ps1` (rsvg-convert + montagem própria do .ico, Pester). Embutido no
  `cps.exe` por `crates/gui/build.rs` com o `windres` do toolchain (sem crate nova), com
  VERSIONINFO em pt-BR. O mesmo ícone no instalador, no desinstalador, nos atalhos e na janela.
  Primeira versão com PNG em todos os tamanhos saiu como ruído (EP-CPS-43).
- @log `scripts/windows/montar-pacote.sh`: pasta com prefixo `bin/lib/share/etc`, fecho de DLLs por
  `ldd`, conferência estática por `objdump -p` (toda DLL importada está em `bin/` ou no System32),
  `arquivos.sha384`. Primeira montagem: 111 MB, 86 arquivos em `bin`.
- @log **decisão:** sem o módulo SVG do GdkPixbuf. Teste com a pasta montada, `PATH` só do System32
  e sem o módulo: ícones simbólicos idênticos (o GTK 4.24 desenha SVG simbólico sozinho), PDF
  aberto pelo renderizador isolado. Saem `librsvg` e `libxml2` (11 MB e um parser de SVG inteiro
  na GUI). Com `strip` nos dois executáveis (15 MB de símbolos): 85 MB, 82 DLLs.
- @log mantidos de propósito: `share/poppler` (12 MB, texto CJK sem fonte embutida) e as DLLs
  que o poppler importa (curl, nss, openssl): são importações diretas, sem elas o carregador
  falha. Não são usadas (renderizador sem rede, sem assinatura digital).
- @log Inno Setup 6.7.3 instalado por usuário via winget (autorizado pelo mantenedor; hash do
  pacote conferido pelo winget). `scripts/windows/instalador/CountPDFSimple.iss`: por máquina em
  Program Files sem escolha de pasta, atalho no menu Iniciar (marcado) e na área de trabalho
  (desmarcado) opcionais, "Abrir com" para PDF opcional sem tomar o padrão, abrir no fim como
  usuário comum, apaga `bin/lib/share/etc` antigos antes de atualizar, LZMA2 ultra sólido.
- @log **decisão do mantenedor:** hash forte em SHA-384 ou pós-quântico. Entregue: `SHA384SUMS`
  (confere com `Get-FileHash -Algorithm SHA384` em qualquer Windows) e `SHA3-512SUMS` (família
  Keccak, independente da SHA-2). Com Grover, SHA-384 mantém ~192 bits contra pré-imagem.
  Assinatura pós-quântica (ML-DSA/SLH-DSA) exige chave e processo de guarda: fica para decisão
  (R-50).
- @log resultado: instalador **22,1 MB** (85 MB descomprimidos), ícone e VERSIONINFO conferidos,
  `sha384sum -c` e SHA3-512 pelo openssl conferem. `gerar-instalador.ps1` orquestra tudo;
  `conferir-instalacao.ps1` (sem administrador) compara a instalação com o manifesto SHA-384,
  tenta escrever em cada pasta e lista atalhos e "Abrir com". Ensaio na pasta gravável do pacote:
  acusou as 5 pastas, como esperado. Pester 45/45.
- @log pendente: o mantenedor instala (precisa de administrador); depois `conferir-instalacao.ps1`
  e as sondas com `CPS_RENDER_BIN` no renderizador instalado; desinstalar e conferir a remoção.
- @log suítes depois das proteções e do instalador: fmt e clippy `-D warnings` limpos (MSVC e MSYS2);
  confinamento 7, transporte 25, protocolo 14, telemetria 19, gui 62, render 34, protocolo_windows
  2/2, sondas 14/14, hostil 39 casos sem rede; Pester 45/45. Manual: seção Windows em Instalação
  (conferir hash, tarefas opcionais, desinstalar, aviso amarelo), Bancada (gerar e conferir) e
  Arquivos instalados. Verificador de links do manual não rodado (sem Python nesta máquina).
- @log instalação real feita pelo mantenedor (15/12, 22:25). `conferir-instalacao.ps1`: 1227
  arquivos idênticos ao pacote (SHA-384), 105 pastas e os dois executáveis sem escrita para o
  usuário comum, atalhos do menu e da área de trabalho apontando para `bin\cps.exe`. Achados:
  desinstalador `unins000.*` contava como "sobrando" (agora esperado) e "Abrir com" ausente
  (EP-CPS-46). Sondas contra o renderizador **instalado** (`CPS_RENDER_BIN`): sonda 14/14,
  protocolo 2/2, hostil 2/2 sem rede.
- @log travamento em modo administrador pelo "Abrir agora" do instalador (EP-CPS-47): opção
  retirada, leitor elevado recusa documentos, falhas passam a ser registradas (`falha.rs`, 4
  testes). Gui 66 testes.
- @log mantenedor apontou falta de tradução para idiomas populosos e de escrita diferente (chinês,
  russo, coreano...). Interface hoje só em pt-BR, com textos fixos no código (~350 frases de
  interface em 14 arquivos). Inno Setup instalado traz Russian, Korean, Japanese, Arabic, Hebrew,
  Thai etc., mas **não** chinês simplificado (arquivo não oficial, precisa baixar).
- @log **decisão do mantenedor:** idioma segue o do sistema; sem tradução, inglês; escolha manual
  no aplicativo. Feito: `crates/gui/src/idioma.rs` (sem crate nova; só a feature
  `Win32_Globalization` do `windows-sys` que o projeto já usava). Origem pt-BR no código, frases
  marcadas com `t`/`tf`/`n_`, catálogos `crates/gui/traducoes/<código>.txt` embutidos no
  executável (um arquivo trocado no disco não muda o que o leitor mostra). Detecção por
  `GetUserPreferredUILanguages` (lista do Windows, na ordem); `zh-TW/HK/MO` não recebem
  simplificado; `pt-PT` usa pt-BR. Menu Aparência → Idioma ("Automático" e cada idioma no próprio
  nome); vale na próxima abertura, e o aviso sai já no idioma escolhido.
- @log 9 idiomas: pt-BR, inglês (reserva), espanhol, chinês simplificado, russo, coreano,
  japonês, árabe (da direita para a esquerda) e hindi. 165 frases cada. Teste
  `catalogos_completos` lê o código-fonte e exige toda frase em todo catálogo, com o mesmo número
  de `{}`, sem sobra. `exportar_frases` (ignorado) gera o modelo para um idioma novo.
- @log frases montadas por pedaços ("arquivos anexados e vídeo") viraram frases inteiras: juntar
  com " e " não funciona em outras línguas. Relato e mensagens técnicas internas seguem em pt-BR
  (são lidos pelo mantenedor).
- @log `LANG` definido antes do GTK no Windows (no Linux só `LANGUAGE`, para não cair em locale
  inexistente): diálogos do GTK traduzidos e direção RTL. Pacote leva `.mo` de GTK/libadwaita/
  GLib/gdk-pixbuf dos 8 idiomas (85 → 91 MB descomprimidos; instalador 22,1 → 22,4 MB).
  Conferido na tela, pasta montada: japonês (faixa, botões, PDF aberto) e árabe com a janela
  espelhada e escrita ligada corretamente.
- @log instalador: segue o idioma do Windows (`LanguageDetectionMethod=uilanguage`,
  `ShowLanguageDialog=no`), inglês primeiro como reserva; pt-BR, es, ru, ko, ja e ar com textos
  próprios das tarefas. Chinês simplificado e hindi não vêm com o Inno Setup (arquivos não
  oficiais, precisariam de download): nesses sistemas o instalador sai em inglês e o leitor no
  idioma deles. Gui 73 testes, clippy limpo. Traduções feitas sem revisão de falante nativo.
- @log mantenedor reinstalou: o leitor caiu de novo ao abrir um PDF (23:14, 9 s depois do fim do
  instalador). Sobrou só a marca `sessao-aberta`: sem `ultima-falha.txt` (não foi pânico do Rust),
  sem evento do Windows (serviço WerSvc desativado nesta máquina) e sem nenhuma linha de
  telemetria da sessão. Não reproduzido: instalado aberto por linha de comando, pelo atalho via
  Explorer, pelo botão Abrir (diálogo do Windows) com `teste.pdf` e com um PDF de 20 páginas —
  tudo abriu normalmente.
- @log conclusão: a queda é nativa (C, GTK/GLib ou DLL), que o gancho de pânico não vê. Feito em
  `falha.rs`: filtro `SetUnhandledExceptionFilter` grava código da exceção, nome da DLL e
  deslocamento; writer do GLib grava o erro fatal (antes do `abort`) e guarda os últimos 4
  avisos/críticos, que vão junto. Tudo higienizado (aspas tipográficas e `file://` tratados para
  o nome do arquivo não escapar). Testes derrubam um processo filho de verdade (acesso a ponteiro
  nulo e `g_error!`) e conferem o arquivo. Gui 77 testes, clippy limpo. Novo instalador gerado;
  próxima queda mostra o motivo no início seguinte.
- @log **causa achada (23:40).** O mantenedor deixou aberta a janela "travada": rodapé com
  "Não foi possível abrir: receber: O pipe foi finalizado (os error 109)". Não era queda: o
  vigia (`plataforma.rs`, prazo de 10 s) matou o renderizador, e `abrir()` chamava `iniciar()`
  na thread da interface, então a janela ficou congelada até lá ("Não está respondendo"; fechar
  nessa hora deixou só a marca de sessão das vezes anteriores). Só acontece logo depois de
  instalar (as duas vezes 10–11 s após o fim do instalador; minutos depois, sempre abriu em
  ~0,4 s): DLLs recém-copiadas e as 338 fontes do Windows fora do cache do disco, e o contêiner
  não tem cache do fontconfig (relê todas as fontes a cada início).
- @log correção: abertura em thread própria com resultado pela main loop (pedido mais novo
  vence; resultado antigo descartado, o Drop encerra o renderizador dele), "Abrindo o
  documento…" no rodapé; prazo do primeiro pedido 60 s (`TIMEOUT_INICIO`), depois volta a 10 s;
  quando o vigia mata, a mensagem diz "o renderizador não respondeu em N s" (teste do vigia
  confere). Confinamento e limites do job inalterados (CPU 300 s, 2 GiB). Gui 77 testes, clippy
  limpo, pasta montada abre normalmente. Novo instalador gerado.
- @log 16/12 mantenedor confirmou: instalado, primeira abertura demorou um pouco mais e abriu
  (EP-CPS-51 resolvido no uso real). Relatou um idioma com "caracteres inválidos" e pediu revisão
  das traduções pelo Google Tradutor.
- @log causa dos caracteres: catálogos íntegros (sem mojibake, UTF-8 sem BOM); era fonte. Hindi
  inteiro em quadradinhos (o Pango do Windows não acha devanágari sozinho) e chinês com dois
  desenhos na mesma frase (a Segoe UI puxa ideogramas de fonte japonesa por vínculo do Windows,
  sem os simplificados: 页, 这, 进). `gtk-font-name` não adiantou (o libadwaita passa por cima);
  feito CSS com prioridade de usuário e lista de fontes por idioma (`Idioma::fontes_windows`),
  com a fonte do idioma antes da Segoe UI no chinês, japonês e coreano. Conferido na tela: hindi,
  chinês, japonês, coreano, russo, espanhol e árabe corretos.
- @log textos que escapavam da tradução: botão "Relatar problema", "Digite e pressione Enter"
  (resumo da busca) e "texto chegou sem descritor". Agora 167 frases.
- @log revisão: hindi, chinês, japonês, coreano e árabe traduzidos de volta para o português no
  Google Tradutor (só os textos da interface); russo, inglês e espanhol lidos direto. Corrigido:
  hindi "Claro/Escuro" (गहरी = "profunda" → लाइट/डार्क); japonês, coreano, russo e árabe
  "Ajuste de visão" saía como "correção de cor/da visão" (estreito, e no russo soa como óculos)
  → 見え方の調整, 보기 조정, Настройка отображения, ضبط الألوان; coreano "Miniaturas" = 미리보기
  ("pré-visualização", igual à da impressão) → 썸네일; árabe عرض (largura/exibição/apresentação)
  desambiguado (العرض التقديمي, الاتساع); russo concordância "2000 страницами". Chinês sem
  correção. Gui 78 testes, clippy e fmt limpos, novo instalador.
- @log R-55, dois reforços: prévia da seleção por `previa_segura` (48 caracteres, tira controle,
  marcas bidi e de largura zero, limita acentos combinantes a 3 por letra; cópia inteira) e uma
  abertura pendente por vez (`Tela::abrindo`, liberado também se a thread morrer sem resposta).
  Duas frases novas nos 8 catálogos (169). Gui 79 testes, clippy e fmt limpos.
- @log leitura em voz alta (R-56): `voz.rs` com SAPI 5 por COM cru (feature `Win32_System_Com` do
  windows-sys, sem crate nova; Cargo.lock igual), menu do botão direito e Ctrl+Shift+U, Esc para.
  Testado no pacote com o guia do Wireshark: "lendo em voz alta" → "leitura concluída"; Esc →
  "leitura interrompida" com a seleção mantida. Com teste.pdf (só desenho, `pdftotext` vazio)
  achado EP-CPS-54. 6 frases novas e a linha de atalhos nos 8 catálogos. Gui 81 testes.
- @log exploração da impressão (R-57) no app instalado, versão igual ao pacote (hash conferido).
  PDFs hostis gerados por script no scratchpad: `altas-40.pdf` (40 × 20 × 780 pt), `pagina-lenta.pdf`
  (8 níveis de XObject × 10), `geometria-extrema.pdf` (3 pt, 5000 × 7000 pt, A4). Medidas: +1 GB em
  6 s; renderizador e memória presos depois de fechar, somando por abertura; Ctrl+P com a prévia
  aberta não duplica; janela "Não respondendo" 60 s; páginas extremas recusadas. Fora do app,
  `cps-render --png` na página lenta: memória sobe ~14 MB/s e aborta aos 60 s com exceção C++.
- @log correção: `impressao.rs` com `Trabalhador` em thread própria, `Servico` solto no `closed`,
  fechos com `downgrade`, `escala_previa` com altura máxima, 30 páginas de prévia, `MAX_ESCALA`
  nas escalas, tamanho em escala 1 para páginas grandes, reinício com o arquivo no início, uma
  impressão por vez. 3 frases novas nos 8 catálogos. Gui 84 testes. Repetido no pacote: 85 MB,
  0 amostras sem resposta em 90 s, página 2 impressa depois da ruim, X/Cancelar/Esc soltam o
  renderizador.
- @log primeira abertura lenta depois de instalar (pedido do usuário: explicar, não parecer defeito).
  Conferido: o perfil do contêiner do renderizador (`Packages\countpdfsimple.renderizador`) não guarda
  arquivo nenhum; a espera é verificação do antivírus e disco frio, não falha. Feito: aviso na barra
  depois de 4 s (`AVISO_DEMORA`, só se a mesma abertura segue pendente), `aquecer_renderizador` ao
  abrir sem documento (uma vez por processo, nunca elevado), seção no manual e linha em problemas.
  Gui 84 testes.

- @log 18/12, fechamento da rodada: o usuário instalou e testou o instalador novo e pediu commit,
  documentação em dia, capturas da interface e um pacote zip para o GitHub. Commit `edaf37c` (48
  arquivos). O CHANGELOG tinha entradas repetidas (uma cópia caíra na seção 0.1.0 e outra no
  segundo "Corrigido"); limpo antes do commit, só com acréscimos no diff.
- @log documentação: README e Introdução reescritos para o fork Windows (AppContainer LPAC, job,
  handle, seção de memória; antes diziam "Linux" e "ainda não imprime"). Guia do usuário com ler
  em voz alta, idioma, prévia de impressão de 30 páginas, atalhos novos e 17 capturas em
  `docs/manual/src/imagens/windows/` (26 links de imagem conferidos).
- @log capturas: feitas no app instalado com um PDF de demonstração gerado por script (texto
  fictício e gráfico colorido, nada do usuário). Janela por `PrintWindow` (PW_RENDERFULLCONTENT),
  que pega a janela mesmo coberta e sem outras janelas por cima. Popovers do GTK são janelas
  à parte que o `PrintWindow` não desenha; e `CopyFromScreen` pegou junto a janela do app Claude
  (descartada na hora). Menus saíram da captura da ferramenta de automação, que não inclui essa
  janela. O popover do GTK fecha quando a janela perde o foco entre passos da automação: temas,
  ajuste de visão e idioma foram trocados gravando `preferencias.txt` e reabrindo (preferências do
  usuário guardadas antes e devolvidas no fim). Achado: R-58 (contador "4 / 1" em árabe).
- @log R-58 corrigido a pedido do usuário: `idioma::contador` monta "atual / total" dentro de um
  isolamento LTR (U+2066 … U+2069); usado no rodapé e na barra da apresentação, os dois únicos
  lugares que juntavam número com número (busca e prévia de impressão já vêm de frases traduzidas
  com texto em volta). Teste novo, gui 85 testes, clippy limpo. Pacote recompilado e aberto em
  árabe: "1 / 4"; em português, igual a antes. Instalador novo gerado (EP-CPS-59).
- @log Versão 79ecde8 importada no branch `teste-79ecde8` (c147116): voz do Linux e doação por Pix; no
  Windows só a doação aparece. Correções anteriores conferidas no código, testes e sondas passam.
- @log EP-CPS-61: no Windows o modo mão mostrava cursor genérico (sem tema de cursores; `grab`/
  `grabbing` sem par `IDC_*`). `cursor.rs` desenha mão aberta e fechada com cairo e entrega como
  textura ao GTK, com o nome de reserva. gui 90 testes. Pedido de doação conferido no app
  instalado: aparece na primeira abertura e grava `doacao_vista=sim`.

## 19/12/2026 — porte do branch Windows 79ecde8 (Linux principal)

- @log pré-condições: main limpa em `1ad77b6`; tag `pre-porte-79ecde8`; branch
  `porte-windows-79ecde8`. Kit do zip em `/tmp/opencode/zip-cps/CountPDFSimple-teste-79ecde8`
  (SHA256SUMS 13/13 OK; `.cpsvoz` 7/7 conferem com `manifesto.rs`).
- @log commit `5a560d0` importa a árvore do commit `79ecde8` (fonte) sem mudanças: 7 crates
  (novo `voz`), manual mdBook, empacotamento, CI, voz interna, Pix, suporte Windows.
- @log commit `10ce3ec` reaplica o fix da main `2a4cf2e` (isolamento X11 em sessão Wayland) no
  `crates/gui/src/main.rs`, guardado por `cfg(target_os = "linux")`, com o teste original;
  renumerado como `EP-CPS-61` para não colidir com o `EP-CPS-24` do branch (detecção de JS);
  na integração com o commit do cursor (que já era EP-CPS-61) passou a `EP-CPS-62`.
- @log preservação Windows: 38 arquivos Windows/CI/empacotamento têm SHA-256 conferido contra o
  zip (manifesto em `/tmp/opencode/windows-preservado.sha256`); nenhum foi editado.
- @log dependências novas (`miniz_oxide`, `adler2`, `sha2`/`digest`/`block-buffer` etc.) baixadas
  do crates.io com `cargo fetch --locked`; `cargo test --workspace --locked` passou (23 alvos,
  0 falhas; GUI 112 testes, render 50 no Linux, voz 36). O relatório de auditoria de 12/12 antecede a
  cadeia `sha2` da voz: repetir `cargo audit`/`cargo deny` na integração.
- @log documentação atualizada em conjunto: `session_state`, `error_patterns` (EP-60/61 e quebra
  de linha), `contracts` (C-12 voz interna, C-13 Pix), `radar` (R-59/R-60), `project_index`,
  manual de arquitetura (32 pendentes, `voz`, `--stdio`) e README (Linux como principal).

## 19/12/2026 — teste do Flatpak no host (bundle 79ecde8) e Wayland/X11

- @log bundle `countpdfsimple-0.1.0-x86_64.flatpak` do kit instalado em instalação Flatpak
  isolada (`FLATPAK_USER_DIR=/tmp/opencode/flatpak-user`; instalação real e `~/.local` intactos).
  Runtime GNOME 51 do sistema; metadados sem rede e sem `--filesystem`, sockets
  wayland/x11/pulseaudio + fallback-x11, devices dri.
- @log abriu `amostra-flatpak.pdf` (cópia do manual Speex, 65 páginas) com override somente
  leitura do arquivo; telemetria local registrou `documento_aberto` (439545 B, 65 p,
  317 ms) e 4 `tile_chegou`; `cps-render --socket 3` rodou em `/app/libexec/countpdfsimple/`.
  Deixado aberto na sessão para teste do usuário; `CPS_SEM_DOACAO=1` na abertura.
  1ª tentativa com `/usr/share/doc/...` falhou só porque `/usr` é reservado pelo Flatpak.
- @log **Wayland preferido, X11 só fallback (medido no sandbox):** sessão Wayland →
  `WAYLAND_DISPLAY=wayland-1`, `DISPLAY` vazio, `/tmp/.X11-unix` vazio; env sem
  `WAYLAND_DISPLAY` → `DISPLAY=:0`, `/tmp/.X11-unix/X0`. O manifesto usa
  `--socket=wayland` + `--socket=fallback-x11`; o fix `EP-CPS-62` da branch é defesa em
  profundidade (o bundle do kit é anterior a ele).
- @log **voz:** dentro do Flatpak não há `/usr/bin/speech-dispatcher` nem socket; `Config`
  usa `usa_sistema = !interna_sempre && !flatpak`, então a voz interna (base pt/en, extras
  `.cpsvoz` manuais) é usada diretamente. No Linux nativo as duas camadas valem: tenta
  speech-dispatcher e cai na interna se falhar. Documentação atualizada em dois commits
  incrementais (`6a4583a` voz; este commit Wayland/X11/Flatpak).
- @log pendente: recompilar o Flatpak a partir da branch portada (requer `org.gnome.Sdk//51`,
  poppler/espeak); o bundle testado é o do kit 79ecde8. R-61 registrado no radar.

## 19/12/2026 — pacote Arch (pkgrel 2) e documento fix-display

- @log `empacotamento/arch/PKGBUILD`: `pkgrel 2`; `gst-plugins-good` movido de optdepends para
  **depends** (áudio da voz interna obrigatório no pacote); `speech-dispatcher`/`espeak-ng`
  continuam opcionais; `.SRCINFO` regenerado com `makepkg --printsrcinfo` (commit `da4e8a4`).
- @log build seguro em diretório temporário (`/tmp/opencode/cps-arch-build`), com a mesma
  substituição de fonte do `scripts/pacote/testar-arch.sh` apontando para o commit local
  `da4e8a4`; `makepkg` passou em `check()`: protocolo 25, transporte 19, confinamento 12, voz
  37+1+12. `gdb-add-index` reclamou da falta de debuginfo (normal).
- @log artefato: `dist/countpdfsimple-0.1.0-2-x86_64.pkg.tar.zst` (1,7 MiB; 4,18 MiB instalado;
  SHA-256 `75a4156701029333267e45943c0a9bbc7a2462a95e498734ae5fba4adc86caa9`). Revisão: 237
  arquivos (182 vozes), sem `icon-theme.cache`/`mimeinfo.cache`/`intent.cache`; `cps` com
  `/usr/lib/countpdfsimple` e `CPS_PERMITIR_X11`; `.desktop` com `/usr/bin/cps`; `cps-voz` só
  libc/libgcc/libm; `fumaca.py` pt/en ok.
- @log pacote NÃO instalado neste host (o app em uso é a instalação manual em `~/.local`).
  Para instalar: remover a manual antes e `sudo pacman -U dist/countpdfsimple-0.1.0-2-x86_64.pkg.tar.zst`.
  PKGBUILD ainda aponta a tag upstream `v0.1.0` (R-62); o build local usa override de commit.
- @log documento em `~/Downloads/fix-display.md` com as correções fora do branch do kit.

## 20/12/2026 — integração do porte no branch `claude-vini/jolly-cannon-pxnwwm`

- @log Os hashes da seção anterior (`2a4cf2e`, `1ad77b6`, `5a560d0`, `10ce3ec`, `da4e8a4`, `423cd57`)
  são do repositório local do usuário e não existem no GitHub. O porte entrou por mesclagem de três
  vias sobre `79ecde8` (19 arquivos; só `error_patterns` e `journal` tiveram conflito, com o commit
  do cursor) e o isolamento X11 virou EP-CPS-62.
- @log Isolamento conferido com controle: sessão Wayland (sway headless) + Xvfb `:99` +
  `GDK_BACKEND=x11`. Padrão: 0 conexões no Xvfb e janela no sway; `CPS_PERMITIR_X11=1`: 4 conexões
  no Xvfb e nenhuma janela no sway.
- @log Efeito colateral achado: `scripts/capturas.sh` (Xvfb) abriria o app na sessão Wayland de quem
  o roda; passa a tirar `WAYLAND_DISPLAY`. Conferido rodando-o dentro do sway: capturas no Xvfb,
  nenhuma janela no sway.
- @log Workspace: fmt, clippy `-D warnings`, 270 testes; `funcional.sh` 8/8. Arch (`testar-arch.sh`,
  `pkgrel 2`): `check()`, 7 pacotes de idioma = manifesto, conferidor e funcional, remoção limpa;
  `namcap` avisa "Dependency included, but may not be needed ('gst-plugins-good')", esperado: o
  plugin é carregado pelo GStreamer em tempo de execução, não ligado no binário. Flatpak
  recompilado do branch: `conferir-flatpak.sh` sem falhas (R-61 fechado).
