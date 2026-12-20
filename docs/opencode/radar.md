<!-- @v:0.3 @h:cps1 @t:radar @s:ativo @c:docs/opencode/radar.md fixes: - deps: docs/opencode/revisao-fragilidades.md, crates/protocolo/src/lib.rs, scripts/empacotar.sh -->
# radar — riscos e pendências ativas

Revisão completa em `docs/opencode/revisao-fragilidades.md` (classes: corrigido, corrigível agora,
depende de ambiente, aceito). Aqui ficam só os riscos vivos e os fechados recentes.

## R-02 allowlist do seccomp não é mínima (P3 · aberto)
14 syscalls da lista não foram observadas num documento; filtros por argumento (`write` só no fd 3,
`clone` só `CLONE_THREAD`) já existem para `mmap`/`mprotect`/`clone`. Reduzir exige traçar corpus amplo.

## R-05 corpus de PDFs limitado (P3 · aberto)
Testados speex, ghostscript, ijs, PCB, o corpus hostil sintético (8 casos) e, no Windows, 36 casos
gerados por `hostil_windows.rs` (ações remotas/UNC, bombas, decodificadores, recursão, xref) contra
o renderizador confinado, sem nenhuma conexão de rede. Corpus pdf.js/OSS-Fuzz exige rede e
triagem; sem isso não se afirma cobertura do parser.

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

## R-15 XFA abre sem aviso (P3 · aberto, reduzido)
RichMedia, Movie, Screen, Sound, Rendition e 3D agora disparam o aviso (`Aberto.midia`), e anexos
presos a `FileAttachment` contam como anexo mesmo quando o poppler diz 0 (caso
`anexo-cmd-em-anotacao` do teste hostil). Falta XFA: não é renderizado nem executado, mas não
avisa.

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
Flatpak (job exploratório): confinamento funciona dentro do sandbox (EP-CPS-28); o manifesto está em
`empacotamento/flatpak/`, testado por `scripts/pacote/conferir-flatpak.sh` (job `flatpak (pacote)`).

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

## R-41 GTK4 no Windows sem UI Automation (P2 · aceito 13/12)
O GTK 4 não expõe UIA no Windows: Narrador e NVDA não leem a interface. Decisão do fork (manter
GTK + Fluent) aceita a limitação; rever se o GTK ganhar backend UIA ou se a interface mudar.

## R-42 ASLR obrigatório do sistema × MSYS2 (P3 · contornado 13/12)
Com ASLR obrigatório e bottom-up ligados no sistema, o `fork` do runtime MSYS2 falha (0xC0000142).
O leitor não usa esse runtime. Bancada: exceção por caminho exato só em `C:\msys64\usr`
(`scripts/windows/excecao-aslr-msys2.ps1`, testado com Pester). Rodar de novo após pacotes novos.

## R-45 recursão de fonte Type3 derruba o renderizador (P3 · contido, depende do poppler)
Fonte Type3 cujo glifo usa a própria fonte (ou duas que se chamam) leva o poppler 26.11 a recursão
sem limite: `0xC0000005` no Windows. Com pilha de 8 MiB morre igual, só 19 s depois (testado e
revertido). Contido: o processo é o renderizador confinado, a GUI mostra "renderizador encerrou —
reabra" e não reinicia em laço. Casos `fonte-type3-recursiva`/`-mutua` em
`crates/render/tests/hostil_windows.rs`. Reportar ao poppler.

## R-50 instalador sem assinatura de código (P2 · decisão do mantenedor)
Sem certificado, o SmartScreen avisa "O Windows protegeu o computador" nos primeiros downloads, e
só o hash prova que o arquivo não foi trocado. Hoje: `SHA384SUMS` e `SHA3-512SUMS` ao lado do
instalador (15/12). O hash só vale se o usuário o pegar de um canal diferente do download (página
do release, não o mesmo espelho). Assinatura Authenticode exige certificado pago e identidade;
assinatura pós-quântica (ML-DSA, SLH-DSA) exige chave guardada e ferramenta de verificação que o
usuário tenha. Nenhuma das duas decidida.

## R-51 instalador testado em parte (P2 · parcial 15/12)
Feito: instalação real, arquivos e permissões conferidos, sondas no renderizador instalado.
Falta o resto abaixo, e confirmar a correção de "Abrir com" (EP-CPS-46) e a recusa elevada
(EP-CPS-47) num instalador novo.
Gerado e conferido por fora (hashes, ícone, versão, importações). Falta: instalar como
administrador, `conferir-instalacao.ps1`, sondas do isolamento com `CPS_RENDER_BIN` no
renderizador instalado, atalhos e "Abrir com", atualização por cima e desinstalação. Depois,
instalação silenciosa no CI (`windows-plano.md`, rigor dos testes).

## R-52 DLLs do MSYS2 no pacote precisam de atualização de segurança (P2 · processo)
O pacote leva 82 DLLs (poppler, GTK, e o que o poppler importa sem usar: curl, nss, openssl). Elas
só são atualizadas quando o instalador é gerado de novo. O renderizador é isolado e sem rede, mas
a GUI carrega GTK, GLib, cairo, pango e harfbuzz sem isolamento. Falta: rotina de release que
atualiza o MSYS2 (`pacman -Syu`), regera e publica quando sair CVE relevante; lista de pacotes em
`share/licenses/PACOTES-MSYS2.txt` serve de inventário.
## R-53 traduções sem revisão nativa (P2 · parcial 16/12)
Interface em 9 idiomas, 167 frases, catálogo completo por teste e cada idioma conferido na tela.
Revisão por volta ao português no Google Tradutor (hi, zh, ja, ko, ar) e leitura direta (ru,
en, es) corrigiu termos (EP-CPS-53). Falta: revisão por falante nativo antes de publicar;
chinês simplificado e hindi no instalador (`.isl` não oficiais, download a decidir); manual do
usuário só em pt-BR.
## R-54 primeira abertura lenta depois de instalar (P2 · explicada 18/12)
Era o vigia de 10 s matando o renderizador com a janela congelada (EP-CPS-51); corrigido
(abertura fora da thread da interface, prazo inicial de 60 s). Confirmado pelo usuário no
instalado (18/12): abre, só demora na primeira vez (antivírus e disco frio). Feito: aviso na
barra depois de 4 s, preparo do renderizador ao abrir sem documento e seção no manual. Falta:
avaliar cache de fontes do fontconfig para o contêiner (hoje relê as
338 fontes do Windows a cada início) e os inícios da impressão e da apresentação, que ainda
esperam na thread da interface.
## R-55 código C fora da caixa de areia (P2 · aberto 16/12)
O PDF (poppler, cairo, fontes do documento) só é lido no renderizador confinado. Na janela, que
não é confinada, rodam GTK/Pango/HarfBuzz/cairo sobre dados que vêm do renderizador já
conferidos pelo Rust: bitmaps (tamanho, stride e limite de 256 MiB conferidos antes de copiar)
e texto (UTF-8 válido, até 4 MiB na seleção, 64 KiB por mensagem). O texto do documento ainda
passa pelo shaping do HarfBuzz na janela (prévia da seleção, rótulos da busca) e vai para a
área de transferência: superfície pequena, mas existe. Feito 16/12: a prévia da seleção na barra
de status passa por `previa_segura` (48 caracteres, sem controle, sem marcas bidi/largura zero,
no máximo 3 acentos combinantes seguidos; o texto copiado segue inteiro) e só uma abertura fica
pendente por vez (`Tela::abrindo`; um pedido no meio recebe "Aguarde: outro documento ainda
está abrindo"). Resta: rótulos da busca e a área de transferência ainda levam texto do
documento ao Pango da janela.
## R-56 leitura em voz alta e leitores de tela (P2 · aberto 16/12)
O GTK 4.24.2 do MSYS2 foi compilado sem AccessKit (a DLL diz "accesskit - Disabled during GTK
build"): no Windows, Narrador/NVDA/JAWS não enxergam a interface, e a página é bitmap, então o
texto do PDF não chega a eles. Caminho proposto: botão "Ler em voz alta" com SAPI 5 (`sapi.dll`,
vozes locais, sem rede), texto da página extraído pelo renderizador confinado e conferido como a
seleção, `Speak` só com `SPF_IS_NOT_XML` (SSML pode puxar `<audio>` de arquivo ou URL) e
assíncrono. A voz roda fora da caixa de areia: mesma classe de risco do HarfBuzz (R-55). PDF
escaneado não tem texto (precisaria de OCR). Feito 16/12 para a seleção (C-10). Resta: o resto
da interface continua invisível para leitores de tela (GTK sem AccessKit), ler a página inteira
sem selecionar e OCR.
## R-57 pré-visualização e impressão sob PDF hostil (P1 · corrigido 18/12, resta P3)
Exploração no app instalado (18/12) com três PDFs feitos à mão: páginas altas (memória),
XObjects aninhados (tempo) e geometria extrema. Achados: EP-CPS-55 a 58 (vazamento do
renderizador e de 1 GB por abertura, memória sem teto, janela travada 60 s, reinício que lia o
arquivo no fim); páginas > 4096 pt e < 6,5 pt sem prévia e impressas em branco. Tudo corrigido
(C-11) e repetido contra o pacote novo: 85 MB em vez de 1 132 MB, janela sem travar, renderizador
fechado ao cancelar, página boa impressa depois de uma ruim. Não achado: estouro de memória,
leitura fora do bitmap ou execução na janela (bitmap conferido: stride = largura × 4, tamanho
exato, tetos de lado e bytes). Observado no renderizador confinado: na página de XObjects
aninhados o poppler lança uma exceção C++ que atravessa o Rust e termina em aborto ("Rust cannot
catch foreign exceptions"): saída limpa, dentro da caixa de areia. Resta: o `draw-page` do
diálogo do sistema ainda espera até 120 s por página ruim (contrato síncrono do GTK); um pedido
já em andamento não é interrompido ao fechar (vai até o prazo); a impressão real até o papel não
foi exercitada por mim (o diálogo moderno do Windows roda no shell).

## R-59 `Aberto.midia` sem incremento da versão do protocolo (P3 · aberto 19/12)
O branch adicionou `midia: bool` em `Resposta::Aberto` mantendo `VERSAO = 1`. GUI e renderizador
de versões diferentes (cache em `~/.local` ou app aberto durante atualização) falham ao decodificar
com "corpo inválido" e o renderizador é encerrado. Mitigação atual: ordem de busca prioriza o
`LIBEXECDIR` compilado. Decidir bump de versão/handshake.

## R-61 Flatpak da branch portada ainda não recompilado (P3 · aberto 19/12)
O teste de abertura usou o bundle do kit (`79ecde8`) em instalação isolada; ele abriu e renderizou
no runtime GNOME 51. Falta rebuildar o Flatpak da branch `porte-windows-79ecde8` (exige
`org.gnome.Sdk//51`, poppler 26.12 e eSpeak NG) para incluir `EP-CPS-61` e as mudanças de doc.
O manifesto já usa `--socket=fallback-x11`; medido no sandbox que Wayland é preferido e X11 só
aparece sem Wayland (C-14).

## R-60 fontes Noto fora dos Recommends do `.deb` (P3 · aberto 19/12)
`scripts/empacotar.sh` recomenda `fonts-dejavu-core` mas não `fonts-noto-core`/`fonts-noto-cjk`; em
Ubuntu 24.04/Debian 13 mínimos, hindi e chinês podem renderizar em quadradinhos (a própria análise
do zip já apontava isso). Adicionar às Recommends não altera o código Windows, mas o
`fonts-noto-cjk` é grande (dezenas de MB) e Recommends são instaladas por padrão: decidir.

## R-62 PKGBUILD só compila depois da tag `v0.1.0` (P3 · aberto 19/12)
`empacotamento/arch/PKGBUILD` usa `source=...git#tag=v0.1.0`, que ainda não existe no GitHub:
`makepkg` direto só funciona depois do release. Até lá, `scripts/pacote/testar-arch.sh` troca a
fonte por `git+file://…#commit=<sha>` (o pacote de teste do porte foi feito assim). No release,
conferir que a tag bate com `pkgver` e regenerar o `.SRCINFO` se algo mudar.

## Fechados recentes
- R-58 contador de páginas invertido em árabe ("4 / 1" na página 1 de 4, EP-CPS-59): rodapé e
  barra da apresentação por `idioma::contador`, isolado como LTR; conferido no pacote em árabe e
  em português (18/12).
- R-46 renderizador confinado capturava a tela, instalava gancho de teclado global e lia
  `HKCU\…\RecentDocs` (sondas `tela`, `gancho`, `registro`): agora LPAC + estação de janelas e
  desktop próprios; win32k lockdown inviável (GLib/cairo importam `user32`) (14/12).
- R-47 renderizador comprometido derrubava a GUI com seção `SEC_RESERVE` (violação de acesso ao
  copiar) e podia mandar seção apoiada em arquivo (`IN_PAGE_ERROR` em compartilhamento hostil):
  `copiar_secao` só lê páginas confirmadas e recusa seção de arquivo (14/12).
- R-48 relatório de problema: pânico com nome de usuário Unicode que muda de tamanho ao passar
  para minúsculas (e o nome vazava), e chaves/valores do arquivo de telemetria iam crus para a
  issue pública (Markdown, menções, caminhos): casamento por caractere e allowlist (14/12).
- R-49 GUI abria qualquer caminho: `\\.\pipe\…`, `\\host\pipe\…` e dispositivos. Com a abertura
  padrão do std, um servidor de pipe se passa pelo usuário assim que lê algo dele (medido; hoje a
  GUI só lê, então não era explorável). `transporte::abrir_documento`: recusa, QoS anônimo e
  `FILE_TYPE_DISK` (14/12).
- R-43 renderizador confinado morria com 0xC0000142 no Windows 11 build 26300: o `conhost` do
  console oculto nascia como filho e a proibição de filhos o barrava. `DETACHED_PROCESS`; suíte
  Windows inteira passa com ASLR obrigatório no sistema (14/12).
- R-44 telemetria dependia de `HOME` no Windows (desligada sem aviso fora do MSYS2): agora
  `%LOCALAPPDATA%`; achado pelo ASan rodando fora do MSYS2 (13/12).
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
