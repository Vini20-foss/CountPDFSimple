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

## R-29 teste em Wayland real e leitor de tela (P2 · parcial)
Coberto no CI (job `wayland-*`, sway headless, GTK 4.14 e atual): janela xdg_shell nativa, app_id
com e sem D-Bus, teclado, e nitidez medida contra a referência em 1; 1,25; 1,5; 1,75; 2 — na
abertura, após troca de escala e após rolagem, com os renderizadores cairo, ngl e gl (EP-CPS-29).
Falta: arrastar para selecionar + área de transferência e gesto de pinça no Wayland (o sway
headless não tem ponteiro; exige cliente próprio do `zwlr_virtual_pointer` ou máquina real), uso
diário em compositores GNOME/KDE, ordem de foco com teclado real, leitor de tela e contraste
medido nos temas claro/escuro.

## R-40 detecção de JavaScript: limites aceitos (P3 · aceito 12/12)
Dois efeitos conhecidos da detecção própria (auditoria de 12/12, A-5 e camada 6):
1. **Falso positivo por orçamento.** PDF legítimo com mais de 4096 object streams ou mais de
   64 MiB descomprimidos de ObjStm recebe o aviso. A escolha é intencional: o orçamento esgotado
   avisa, para que lixo não esconda o script. O aviso não bloqueia a leitura.
2. **Janela entre checagem e uso.** O fd é o do arquivo real. Um processo do mesmo usuário que o
   reescreva entre o detector e o poppler pode suprimir o aviso; `truncate` concorrente dá SIGBUS
   e o renderizador morre (falha fechada). Não há fronteira de privilégio, e o JavaScript nunca é
   executado. Se um dia houver cópia selada do PDF (memfd) por outro motivo, o problema some junto.

## R-39 distribuição pública dos binários (P2 · decidido: adiar)
Decisão do mantenedor (12/12): tudo fica neste repositório privado por enquanto; ele será
tornado público no futuro. Até lá, o workflow de release gera o rascunho com `.tar.gz`, `.deb` e
`SHA256SUMS` visíveis só a quem tem acesso ao repositório, e a atestação Sigstore fica desligada
(no privado exige Enterprise Cloud). Ao tornar público: nada a mudar no workflow — a atestação
liga sozinha (`if: !github.event.repository.private`). Antes disso, revisar `SECURITY.md` (prazos e
contato) e o histórico do repositório em busca de dados que não devem ficar públicos.

## R-38 escala fracionária com tamanho lógico fracionário (P3 · limitação externa)
Se o tamanho lógico da janela vezes a escala não é inteiro (ex.: 1920 px a 1,75 = 1097,14 px
lógicos, janela lado a lado no sway), o compositor reamostra o buffer da janela inteira: medido
20,6 dB em 1,75. Afeta qualquer aplicativo; não é corrigível no leitor. Com tamanho lógico inteiro
o mesmo caso dá 52,6 dB. Os testes usam saída de 1280x800 px lógicos por isso.

## R-30 CVEs de poppler/fontconfig/glib do sistema (P2 · depende de terceiros)
`cargo-audit` cobre crates Rust, não bibliotecas do sistema. Isolamento limita impacto; acompanhar
avisos da distro e atualizar o poppler.

## R-31 renderizador enumera metadados do fs (P3 · aberto)
`newfstatat`/`statx`/`access`/`readlink` não são controlados pelo Landlock: um renderizador
comprometido descobre existência, tamanho e datas de qualquer caminho. Sem rede, o único canal é o
protocolo para a GUI. Reduzir exige negar essas syscalls fora das pastas de fonte (filtro por
caminho não existe no seccomp) ou um mount namespace — decidir com R-12.

## R-35 compatibilidade só provada por compilação (P2 · parcialmente fechado 12/12)
CI no GitHub Actions (`.github/workflows/ci.yml`, relatório em `docs/opencode/ci-relatorio.md`):
- (a) userland Debian 13 (GTK 4.18.6, libadwaita 1.7.6, poppler 25.03): **executado**, tudo verde;
- (c) aarch64 real (`ubuntu-24.04-arm`): sondas de fuga e comparação de bitmap confinado x livre
  **passam** (a libc ARM não degradou o render); um teste dourado só valia para x86_64 (EP-CPS-25);
- Arch (GTK 4.24, poppler 26.11) verde; Ubuntu 24.04 (GTK 4.14/libadwaita 1.5, perto dos mínimos)
  compila e passa em tudo menos a detecção de JavaScript (EP-CPS-24, R-36).
Aberto: (b) kernel antigo real. Os executores hospedados rodam kernel 7.0 com Landlock ABI 8
(EP-CPS-26); ABIs 4–8 só simuladas. Caminho: VM com kernel 6.8 (qemu-system + KVM no executor).
Flatpak (job exploratório): confinamento funciona dentro do sandbox (EP-CPS-28); falta manifesto.

## R-36 aviso de JavaScript ausente com poppler < 25.03 (P2 · fechado 12/12)
No Ubuntu 24.04 (poppler 24.02) `has_javascript()` ignora `/OpenAction` do catálogo (EP-CPS-24).
Decisão do mantenedor: detecção própria. `render::javascript` procura os nomes `/JS` e
`/JavaScript` (com escapes `#xx`) no arquivo e dentro de object streams `FlateDecode`
(descompressão com orçamento de 64 MiB, `miniz_oxide`, sem `unsafe`), já confinado, antes do
poppler; o resultado é combinado (OU) com o do poppler. Erra para o lado do aviso. Limite que
fica: em PDF criptografado os object streams estão cifrados e vale só o poppler. Teste original
passa sem alteração no poppler 24.02; testes de unidade, mutação aleatória e alvo de fuzz
`javascript`. A auditoria de 12/12 achou custo quadrático em entrada hostil (EP-CPS-31), já
corrigido com orçamentos; limites aceitos no R-40.

## R-37 fontes do host no Flatpak fora do Landlock (P2 · a testar)
O Flatpak monta as fontes do sistema em `/run/host/fonts` (e as do usuário em
`/run/host/user-fonts`); o fontconfig do runtime as enxerga, o Landlock do renderizador não as libera.
PDF que peça fonte só presente no host pode sair sem texto, em silêncio (EP-CPS-03). Testar com a
comparação de bitmap usando uma fonte que só exista no host antes de decidir se a regra entra.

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
