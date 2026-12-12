<!-- @v:0.2 @h:cps1 @t:radar @s:ativo @c:docs/opencode/radar.md fixes: - deps: docs/opencode/revisao-fragilidades.md -->
# radar — riscos e pendências ativas

Revisão completa em `docs/opencode/revisao-fragilidades.md` (classes: corrigido, corrigível agora,
depende de ambiente, aceito). Aqui ficam só os riscos vivos e os fechados recentes.

## R-02 allowlist do seccomp não é mínima (P3 · aberto)
14 syscalls da lista não foram observadas num documento; filtros por argumento (`write` só no fd 3,
`clone` só `CLONE_THREAD`) já existem para `mmap`/`mprotect`/`clone`. Reduzir exige traçar corpus amplo.

## R-05 corpus de PDFs limitado (P3 · aberto)
Testados speex, ghostscript, ijs, PCB e o corpus hostil sintético (8 casos). Corpus pdf.js/OSS-Fuzz
exige rede e triagem; sem isso não se afirma cobertura do parser.

## R-10 descoberta do renderizador sem hash (P3 · aceito)
`cps` procura o binário em caminhos fixos e só confere `is_file`. Hash quebraria atualização e não
protege contra a mesma conta de usuário; o risco fica no mesmo domínio de confiança.

## R-11 seccomp não filtra fd em `write`/`sendmsg` (P3 · aberto)
A allowlist permite escrita sem checar descritor. Restringir ao fd 3 reduz exfiltração por um
renderizador comprometido, mas tem custo em chamadas da libc; medir antes.

## R-12 camada de namespace não implementada (P3 · decisão pendente)
`unshare(NEWUSER|NEWNET|NEWIPC)` foi validado na fase 0 e não entrou em `aplicar()`. Landlock+seccomp
cobrem o essencial; decidir se vira camada opcional com fallback registrado.

## R-14 links ainda não são seguidos nem classificados (P2 · aberto)
Quando entrarem, distinguir `Launch`/`GotoRemote`/`JavaScript`/`file:` de página interna e
`http(s)`/`mailto`. Reportar só dados; nunca executar.

## R-15 XFA/RichMedia/3D abrem sem aviso (P3 · aberto)
Não são renderizados nem executados, mas não disparam o banner de conteúdo ativo. Detectar por
anotação/formulário para avisar como já se faz com JavaScript/anexos.

## R-21 tiles obsoletos ainda são renderizados (P3 · aberto)
Ao trocar página/zoom, pedidos já enfileirados continuam no worker e a resposta é descartada.
Adicionar epoch compartilhado em `Comando::Tile` para pular trabalho inútil em rolagem rápida.

## R-22 fuzz sem ASan (P2 · depende de ambiente)
Decodificador 134 M e renderizador 833 mil execuções sem crash, com `-s none`. O ASan não inicia com
o ASLR deste kernel; a campanha cobre pânico/SIGSEGV/timeout, não corrupção silenciosa.

## R-27 renderizador bloqueado em `recv` (P3 · aceito)
Sem timeout de leitura no renderizador. A GUI tem timeout e mata o filho; `PDEATHSIG` cobre morte do
pai. Um renderizador ocioso após a GUI travar não tem acesso a nada e morre com o pai.

## R-28 política para `regras_leitura == 0` (P3 · aberto)
A sonda garante que o fs está negado, mas não exige ao menos uma regra de leitura. Em sistema sem
diretórios de fonte, decidir entre falhar na abertura (explícito) e degradar com aviso.

## R-29 teste em Wayland real e leitor de tela (P2 · aberto)
Interações foram automatizadas em X11. Falta uso diário em Wayland, ordem de foco com teclado real e
contraste medido nos temas claro/escuro.

## R-30 CVEs de poppler/fontconfig/glib do sistema (P2 · depende de terceiros)
`cargo-audit` cobre crates Rust, não bibliotecas do sistema. Isolamento limita impacto; acompanhar
avisos da distro e atualizar o poppler.

## R-31 renderizador enumera metadados do fs (P3 · aberto)
`newfstatat`/`statx`/`access`/`readlink` não são controlados pelo Landlock: um renderizador
comprometido descobre existência, tamanho e datas de qualquer caminho. Sem rede, o único canal é o
protocolo para a GUI. Reduzir exige negar essas syscalls fora das pastas de fonte (filtro por
caminho não existe no seccomp) ou um mount namespace — decidir com R-12.

## R-35 compatibilidade só provada por compilação (P2 · aberto)
Mínimos GTK 4.12/libadwaita 1.5 e aarch64 verificados por `cargo build`/`clippy`; ABIs 4–9 do
Landlock por simulação neste kernel. Falta executar: (a) userland Debian 13 (GTK 4.18, poppler
25.03); (b) kernel real 6.8–6.12 (recusa de bits desconhecidos); (c) aarch64 real (filtro seccomp e
syscalls que a libc ARM chama além da lista). `qemu-aarch64` (user) não serve: não aplica o seccomp
do kernel ARM. Caminhos: CI (GitHub Actions, executores ARM) ou VM local (qemu-system).

## Fechados recentes
- R-25 ABI 4/5: direitos de fs e tamanho do attr por ABI; ABI 4–9 simuladas (11/12).
- R-32 `chmod` permitido no seccomp (furo de integridade, EP-CPS-17): removido + sonda (11/12).
- R-33 memfd validado com tamanho antes dos selos (EP-CPS-18): ordem invertida (11/12).
- R-34 renderizador herdava o ambiente da GUI: `env_clear` + allowlist (11/12).
- R-01 seccomp em threads: `TSYNC` + `clone3→ENOSYS` (22/11).
- R-03 validação da GUI: dossiê, tetos, fds extras, `MSG_CTRUNC`, `Erro` limpa pendências (11/12).
- R-04 licença GPL-3.0-or-later integral (11/12).
- R-06/R-08/R-09/R-16/R-17/R-18/R-20: interface, protocolo, worker assíncrono, rolagem contínua,
  busca/seleção, tiles e cache entregues e testados (fase 4).
- R-07 teto de texto: `MAX_TEXTO < MAX_MENSAGEM`, texto no teto codifica (11/12).
- R-19 GPU: decidido não usar; rasterização em CPU.
- R-23 fuzz do renderizador: 832 979 execuções sem crash (11/12).
- R-24 sonda de negação do Landlock: pós-`restrict_self`, com controle negativo (11/12).
- R-26 `prctl`/`setenv`: retorno verificado, falha aborta o confinamento (11/12).
