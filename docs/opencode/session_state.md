<!-- @v:0.4 @h:cps1 @t:session_state @s:ativo @c:docs/opencode/session_state.md fixes: - deps: docs/fase0/RELATORIO.md, docs/plano.md, docs/opencode/journal.md -->
# session_state — CountPDFSimple

> **19/12/2026 — porte do branch Windows `79ecde8`.** O código Linux/Windows do kit de testes foi
> integrado na branch `porte-windows-79ecde8` (tag de retomada `pre-porte-79ecde8` em `1ad77b6`).
> A parte Linux é a principal e testável neste ambiente; o código Windows foi preservado (hashes
> conferidos) e não editado. Ver `docs/opencode/journal.md` (seção de 19/12) para commits, fix
> reaplicado (`EP-CPS-62`) e validação. O histórico abaixo é o da main até 11/12.
> **Flatpak (19/12):** bundle do kit testado em instalação isolada e deixado aberto; Wayland
> tem prioridade e X11 só é exposto sem Wayland (medido); voz no Flatpak é só a interna
> (speech-dispatcher ausente no sandbox), enquanto o Linux nativo mantém as duas camadas.

Projeto em `/home/error/opencode/CountPDFSimple` (movido de `~/.local/src/countpdfsimple`).

Objetivo: leitor de PDF GTK4 com renderizador poppler em processo separado (Landlock + seccomp).

## Estado

- Fase 0 **concluída**: relatório em `docs/fase0/RELATORIO.md`, protótipos em `docs/fase0/prototipos/`.
- Fase 1 **concluída**: `cps-render --png <pagina> <pdf>` com poppler-rs 0.26; PNG byte-idêntico ao
  protótipo FFI.
- Fase 2a **concluída**: `protocolo` (mensagens, tetos, proptest), `transporte` (socketpair SEQPACKET,
  fd por SCM_RIGHTS, memfd selado) e janela GTK4+libadwaita (verificada visualmente, tema escuro).
- Fase 2b **concluída**: `cps-render --socket 3` serve Abrir/Renderizar/Encerrar; testes ponta a ponta
  sobem o binário, entregam o PDF por fd e conferem o memfd selado.
- Fase 2c **concluída** (22/11): a GUI lança `cps-render`, entrega o fd, valida e exibe o bitmap
  (`GdkMemoryTexture`), navega com anterior/próxima e abre por diálogo ou argumento. Verificado
  visualmente abrindo o manual do Speex (página 1 de 65).
- Portões: `make check` (fmt, clippy `-D warnings`, teste, audit, deny, `no-poppler`); mutação:
  protocolo 75/0, transporte 158/0 (11 equivalentes), render 46/0.

## Decisões

- Projeto **CountPDFSimple**; GUI `cps`, renderizador `cps-render` (provisório).
- Aparência: **GTK4 + libadwaita** (gtk4 0.11, libadwaita 0.9; nomes de crate agora `gtk4`/`libadwaita`).
- `Aberto { paginas }` em vez de vetor de tamanhos: o teto de 64 KiB por mensagem não comporta
  100 000 páginas; tamanho vem junto com o bitmap.
- `poppler-rs` 0.26, `cairo-rs` 0.22, `serde`+`postcard`, `libc`.
- seccomp: BPF próprio (sem crate), instalado com `TSYNC`; fs negado com `EPERM`/`EACCES`, nunca `ENOSYS`.

- Fase 3 **concluída** (22/11): confinamento aplicado antes do primeiro byte do PDF — higiene
  (`close_range`, `chdir("/")`, `PWD=/`, NNP, não-dumpable, PDEATHSIG, rlimits), Landlock ABI 10
  somente-leitura nas fontes/poppler e seccomp com allowlist, lista de morte, `clone3→ENOSYS`,
  `clone` só `CLONE_THREAD`, `mmap`/`mprotect` sem `PROT_EXEC`, tudo com TSYNC.
- Provas: 8 sondas de fuga bloqueadas (`fontes`, `passwd`, `home`, `tmp`, `higiene`, `mprotect`,
  `kill`, `exec`/`memfd_exec`/`socket` mortos por SIGSYS) e o render de PDF real conferido na GUI.

- Fase 4 **em andamento** pela camada de segurança: `Aberto` carrega `javascript`/`anexos`; o
  renderizador detecta (`has_javascript`, `n_attachments`), a GUI mostra banner e nada é executado.
  Mapa completo de vetores em `docs/manual/src/seguranca/vetores.md` (JS, Launch/GoToR, URI, anexos, RichMedia, XFA,
  external streams, bombas em imagem/fonte, texto/metadados, assinaturas).
- Decisão registrada: **não reescrever o PDF**. A fronteira é semântica neutralizada + parser isolado;
  "sanitizar bytes" aumentaria a superfície sem eliminar o risco do parser.

- Fase 4a **concluída** (22/11): zoom por botões, `Ctrl+roda` e ajustar-à-largura; atalhos
  `Ctrl+O`, `Ctrl+±`, `←`/`→`, `PgUp`/`PgDn`, `Home`/`End`; percentual no cabeçalho; bitmap re-renderizado
  na nova escala.
- Política de conteúdo ativo definida pelo usuário: **abrir com aviso** (banner), nada executa.

- Fase 4b **painel lateral concluído** (22/11): `Revealer` alternável (ícone e `Ctrl+B`/F9) com
  miniaturas numeradas sob demanda em `idle`; destaque de seleção (padrão do `ListBox`) + barra de
  página exibida; clique na miniatura navega; rodapé com `atual / total`; busca presente e desabilitada
  até a 4c.

- Base de desempenho (22/11): pedidos assíncronos com descarte de resposta velha, cache LRU de texturas
  (192 MiB) e miniaturas buscadas só quando visíveis. UI não bloqueia; 381% verificado em sequência.
- Decisão: rasterização continua em CPU (sem GPU/driver no processo do PDF); ver R-19.
- **Validado pelo usuário em uso real (22/11)**: zoom-ampliação, arrasto, painel de miniaturas,
  salto por página e cache — "está tudo funcionando bem".

- Ladrilhos (22/11): `Tamanho`+`Tile` no protocolo, canvas de tiles 512×512 na GUI, só o visível com
  margem e cache LRU por ladrilho. Verificado a 100/156/244/381% e na troca de página.

- Rolagem contínua (22/11): páginas empilhadas com slots, estimativa de altura, só o visível pede
  tiles; roda/setas, salto por página e página atual pelo centro da viewport. Verificada com zoom.

- Seleção/cópia e busca (28/11): arrastar seleciona (overlay por página), `Ctrl+C`/menu direito copiam
  texto higienizado (memfd selado, ≤4 MiB), busca no painel destaca páginas em âmbar (distinto do azul
  da página aberta) com realce na página e cancelamento por geração.
- Telemetria sombra (28/11): `crates/telemetria` registra eventos e latências (nunca conteúdo) em
  `~/.local/state/CountPDFSimple/telemetria.jsonl` (`0600`), desligável com `CPS_TELEMETRIA=0`.
- Fluxo de verificação acordado com o usuário: app em Wayland nativo → usuário testa → veredito →
  análise da telemetria; headless/automação X11 como recurso secundário.

- Correção de jitter (28/11): `grab_focus` no overlay da página fazia o ScrolledWindow rolar de forma
  assíncrona no meio do arrasto; removido, atalho de cópia passou a olhar o estado da seleção, e
  `kinetic_scrolling` foi desligado. Provado pela telemetria (sem `tamanho_chegou` de página vizinha
  entre seleção e texto) e por captura durante o arrasto.

- Tier A "uso diário seguro" (11/12): `LICENSE` GPLv3 integral; `make install` no escopo do usuário
  (`~/.local/bin/cps`, `~/.local/libexec/countpdfsimple/cps-render`, `.desktop` com Exec/TryExec
  absolutos, ícone SVG); PDF padrão via `xdg-mime` (anterior: zathura); instância única com
  `HANDLES_OPEN` reaproveitando a janela; estado "documento morto" mata o renderizador e evita GUI
  pendurada; corpus hostil de 8 casos no `make check`.
- Validação: `gio mime application/pdf` → org.countpdfsimple.CPS.desktop; `xdg-open` abre o binário
  instalado; segunda chamada abre o arquivo na janela existente (1 processo/1 renderizador).

- Tier A **fechado** (11/12): instalação de usuário, PDF padrão, instância única, watchdog, corpus
  hostil, fuzz do decodificador (134 M) e do renderizador (833 mil, sem crash), milestones de
  ferramentas (rustup 1.100.1, audit/deny/mutants/fuzz/geiger/outdated na última estável, miri 14/14).
- Auditoria de fronteira (11/12): dossiê em `docs/opencode/audit-context/`; hipóteses verificadas e
  corrigidas — resposta fora do teto não derruba mais o servidor (Erro 6), `Erro` limpa pendências e
  conclui busca, `cmsg` com vários fds fecha extras e rejeita `MSG_CTRUNC`, `Tile`/`Miniatura` com
  teto de 1 024 no consumidor. Contratos em `docs/opencode/contracts.md` (QB-001).
- Revisão de fragilidades (11/12) em `docs/opencode/revisao-fragilidades.md`: Landlock com sonda de
  negação (R-24), `RulesetAttr` dimensionado por ABI (R-25), `prctl`/`setenv` fail-closed (R-26) e
  `MAX_TEXTO < MAX_MENSAGEM` (R-07). Radar reescrito; restam riscos de ambiente (ASan, ABI antiga,
  Wayland, CVEs do sistema) e de produto (links, XFA, corpus).

- Avaliação externa (11/12): arquitetura acima da média dos leitores nativos; três falhas achadas e
  corrigidas no mesmo dia — `chmod` permitido no seccomp (provado: 0600→0777 sob confinamento;
  EP-CPS-17), memfd validado com tamanho antes dos selos (EP-CPS-18), ambiente herdado pelo
  renderizador. Hashes de 16 páginas confinadas idênticos antes/depois.
- Compatibilidade (11/12): direitos do Landlock por ABI (o renderizador não subiria em Debian 13/
  Ubuntu 24.04; EP-CPS-19), confinamento portado para aarch64 (EP-CPS-20, teste dourado em x86_64),
  mínimos GTK 4.12/libadwaita 1.5 (EP-CPS-22). Só compilação/simulação: execução real pendente (R-35).
- Roteiro definido pelo usuário (11/12): binários Debian e Arch; talvez fork Flatpak; motor interno
  primeiro; impressão básica pela impressora do sistema; sanitização seletiva; mídia (GIF/vídeo) como
  extra. Posição técnica registrada em `docs/manual/src/apendices/processo.md` §8.

## Próximo passo

Flatpak testado com o bundle do kit (aberto e renderizando; Wayland preferido comprovado). Próximo:
testar a aplicação nativa local (`make install` com backup, ou `target/release/cps`) incluindo
voz interna (`make voz`), impressão e doação com `CPS_SEM_DOACAO=1`. Riscos abertos: R-59
(`Aberto.midia` sem bump de `VERSAO`), R-60 (fontes Noto nos Recommends do `.deb`) e R-62 (o
PKGBUILD só compila depois da tag `v0.1.0`). O Flatpak do branch foi recompilado e conferido (R-61
fechado em 20/12). Depois: R-14 (links/sumário), R-29 (Wayland real
restante) e corpus ampliado (R-05).

