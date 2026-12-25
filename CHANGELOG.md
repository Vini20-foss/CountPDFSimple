# Changelog

Todas as mudanças notáveis deste projeto são registradas aqui.

O formato segue o [Keep a Changelog](https://keepachangelog.com/pt-BR/1.1.0/), e o projeto adota o
[Versionamento Semântico](https://semver.org/lang/pt-BR/).

## [0.1.1] — 2026-12-25

Mais proteção para a senha no Windows. No Linux o comportamento é o mesmo da 0.1.0.

### Adicionado

- **Windows: senha coberta enquanto é digitada e vista** (R-70). Com o olho ligado, a janela sai das
  capturas de tela. O leitor recebe as teclas da senha antes dos programas que registram o teclado e
  não as repassa. O que o GTK libera durante o diálogo é zerado, inclusive a senha desenhada pelo
  olho (R-67), e a senha que espera a impressão ou a apresentação fica cifrada. Reduz o risco, não o
  elimina.
- **Windows: aviso quando uma proteção não liga** (R-68), numa faixa da janela ou no próprio pedido de
  senha, e no Relatar problema.

### Corrigido

- **Windows: o leitor não abria em computadores sem `vulkan-1.dll`.** O GTK precisa dela, e ela vinha só
  com o driver de vídeo. Agora o instalador a leva, e o empacotador recusa qualquer DLL que não esteja no
  pacote nem em todo Windows.
- **Windows: outra pessoa logada no mesmo computador** não consegue mais encerrar o leitor nem ver o
  nome e a pasta do PDF aberto (R-66).
- **Windows:** o renderizador não abre o PDF se não conseguir proteger as próprias threads; antes
  seguia sem avisar (R-68).

### Alterado

- Os testes automáticos do Windows rodam só no Windows Server 2025, que tem a mesma base do Windows 11
  24H2. O instalador ainda aceita o Windows 10 (1809 ou mais novo), mas ele não é mais testado: a
  Microsoft encerrou o suporte.
- `scripts/pesado.sh` foi refeito para funcionar em qualquer Linux com systemd: os limites saem do
  computador de quem roda. `CPS_CPU`, `CPS_PROC_MEM_KB`, `CPS_NET` e os ajustes `CPS_IO_*` deixaram de
  existir.

### Segurança: o que continua em aberto

- No Windows, a proteção do teclado disputa a vez com outros programas: um espião ativo durante a
  digitação ainda pode pegar alguma tecla. Administrador, driver e teclado adulterado estão fora do
  alcance.
- No Windows, há um instante sem proteção quando o programa abre e quando cada thread nasce.
- No Linux, com a senha à mostra no Wayland, o GTK envia o texto ao compositor.
- O instalador do Windows não tem assinatura digital de código.

A lista completa está em [Limites conhecidos](docs/seguranca.md#4-limites-conhecidos).

## 0.1.0 — 2026-12-20

Primeira versão publicada: instalador do Windows e pacotes do Linux (`.deb`, `.tar.gz`, Arch,
Flatpak).

### Adicionado

- **PDFs com senha**: o leitor pede a senha num diálogo (até cinco tentativas) e abre
  documentos AES-256, AES-128 e RC4, inclusive senhas antigas com acentos (Latin-1). A senha só
  vai ao renderizador confinado, nunca é gravada nem registrada, e cada cópia é apagada com
  zeros depois do uso. Novo código de erro
  7 (senha necessária ou incorreta); o código 1 passa a significar só PDF corrompido. A janela
  não guarda a senha depois de abrir: Imprimir e Apresentação pedem a senha de novo na hora, e
  ela só existe em memória enquanto a ação está em andamento. Nova dependência:
  `zeroize`. Código 8: senha com caracteres fora do alfabeto latino quando o poppler é 26.05 ou
  mais novo, que derrubaria o renderizador (falha do poppler; o leitor recusa antes). Correção do
  Windows confinado (`GetCPInfo` antes da conversão da senha) vinda do teste na VM.
- **Senha apagada da memória, com o poppler oficial**: o poppler deixa cópias da senha para trás ao
  abrir um PDF protegido. O renderizador, no Windows e no Linux, zera cada bloco de memória no
  momento em que ele é liberado e limpa a pilha no fim (EP-CPS-63).
- **Campo de senha apagado de verdade**: o GTK esvaziava o campo sem apagar os bytes; o leitor agora o
  sobrescreve (EP-CPS-67). No Linux, a janela também zera o que o GTK libera durante o diálogo,
  inclusive com a senha à mostra (EP-CPS-68), e fica não depurável antes da primeira tecla.
- **Windows: leitor fechado a outros programas da mesma conta.** Um programa comum não consegue
  mais ler nem alterar a memória do leitor e do renderizador, desviar suas threads, injetar DLL por
  gancho global, nem achar a senha no relatório de erros. Não protege de administrador nem de
  captura de teclado.
- **Windows: aviso de DLL atrasada.** Ao montar o pacote, `scripts/windows/conferir-dlls.sh` lista as
  bibliotecas do instalador com versão mais nova no MSYS2. O instalador passa a levar o poppler
  26.12.0 e outras sete bibliotecas atualizadas.
- **Pacotes do Linux com a voz interna**: `.deb` e `.tar.gz` passam a levar o `cps-voz` e a base
  (pt e en); o `.deb` recomenda também `libgtk-4-media-gstreamer` e `gstreamer1.0-plugins-good`,
  que tocam a voz. **PKGBUILD do Arch** (`empacotamento/arch`, compila a tag com `makepkg`,
  `/usr/lib/countpdfsimple`; `gst-plugins-good` é dependência, para a voz interna tocar sem
  passo manual, e `speech-dispatcher`/`espeak-ng` ficam opcionais) e **manifesto Flatpak** (`empacotamento/flatpak`, GNOME 51, poppler
  compilado no manifesto, sem rede e sem acesso a pastas; só a voz interna). Metainfo do
  AppStream para lojas de aplicativos. `make voz` + `make install VOZ=1` para quem compila.
- Os pacotes de idioma (`.cpsvoz`) passam a ser publicados no Release, com `SHA384SUMS`; o
  release refaz os pacotes nas duas arquiteturas e falha se um byte divergir do manifesto.
- `scripts/pacote/conferir-instalado.sh` (confere uma instalação de pacote, com a voz falando de
  verdade por `scripts/voz/fumaca.py`) e `scripts/pacote/testar-arch.sh` (PKGBUILD num Arch
  limpo: makepkg, namcap, instalar, conferir, remover); os dois entram no CI.
- **Doação por Pix**, no Windows e no Linux: na primeira abertura, uma vez, e sempre em ☰ →
  Sobre, com "Doe qualquer valor para nos ajudar", o QR Code, a chave aleatória e os botões
  Copiar chave e Copiar Pix copia e cola. Pix estático sem valor fixo, imagem embutida no
  programa (sem rede). Sobre passou a ser um diálogo próprio; licença e créditos seguem no
  diálogo padrão, pelo botão Licença e créditos. `CPS_SEM_DOACAO=1` pula a janela da primeira
  abertura (usado nos scripts de captura de tela).
- **Ler em voz alta no Linux**, pela voz do sistema (speech-dispatcher, a mesma do leitor de tela
  Orca), sem dependência nova e sem rede. Texto puro conferido antes de ler, só o serviço do
  próprio usuário, e parar ou fechar o leitor cala só a leitura dele. Sem o serviço, o rodapé
  diz como instalar; o manual traz os comandos por distribuição. O `.deb` recomenda
  `speech-dispatcher` e `speech-dispatcher-espeak-ng`.
- **Voz interna no Linux** (camada 2), para quando não há speech-dispatcher: o motor espeak-ng
  roda num processo à parte (`cps-voz`) confinado como o renderizador (sem rede, sem `exec`,
  só leitura da pasta da voz) e devolve o áudio por memória selada; o leitor toca pelo GTK.
  O idioma é escolhido por frase pela escrita do texto, ou fixado no menu Leitura em voz alta,
  que também tem "Usar sempre a voz interna" (desligado por padrão). Idioma que falta é pulado
  com aviso.
- **Idiomas da voz interna à parte** (`.cpsvoz`): pt e en vêm com a voz; es, ru, zh, ar, hi, ko
  e ja são um arquivo cada, instalado por Leitura em voz alta → Instalar idioma… ou copiado para
  `~/.local/share/CountPDFSimple/vozes`. O leitor confere o SHA-384 do arquivo inteiro contra a
  lista embutida antes de ler qualquer byte dele; pacote alterado ou de outra versão da voz é
  recusado com o motivo. "Vozes…" mostra o que está instalado, o que falta e o que foi recusado.
- A primeira abertura depois de instalar ou atualizar, que leva alguns segundos enquanto o Windows
  verifica os arquivos novos, agora é explicada na barra de status e no manual; aberto sem
  documento, o leitor já prepara o renderizador isolado em segundo plano.
- **Ler em voz alta**: selecione o texto e use o botão direito → Ler em voz alta, ou Ctrl+Shift+U.
  Usa as vozes do próprio Windows, sem internet; Ctrl+Shift+U de novo ou Esc para. O texto vai
  sempre como texto puro, sem marcações.
- Selecionar uma área sem texto (página escaneada ou desenhada) e pedir Copiar não fica mais
  parado em "extraindo texto selecionado…".
- Pedir outro documento enquanto um ainda abre mostra "Aguarde" em vez de subir mais um
  renderizador; a prévia da seleção na barra de status é curta e sem caracteres invisíveis.

- README e manual atualizados para a versão Windows, com 17 capturas da interface atual
  (`docs/manual/src/imagens/windows/`).
- **Interface em 9 idiomas**: português do Brasil, inglês, espanhol, chinês simplificado, russo,
  coreano, japonês, árabe (da direita para a esquerda) e hindi. Segue o idioma do Windows; sem
  tradução, inglês. Escolha manual em Aparência → Idioma. O instalador também segue o idioma do
  sistema.
- Falha da interface registrada e mostrada no início seguinte, com Relatar problema, inclusive
  queda dentro do GTK ou de uma DLL (código da exceção e últimos avisos, sem nome de arquivo).
- **Instalador do Windows** (`CountPDFSimple-<versão>-instalador-x64.exe`, 22 MB): instala em
  Program Files, com atalho no menu Iniciar e na área de trabalho e "Abrir com" para PDF como
  opções; publicado com `SHA384SUMS` e `SHA3-512SUMS`. Gerado por
  `scripts\windows\gerar-instalador.ps1`; `conferir-instalacao.ps1` confere a instalação.
- Ícone do programa no `cps.exe`, no instalador e nos atalhos, o mesmo SVG oficial.
- Proteções contra programas maliciosos sem administrador: DLLs carregadas só da pasta do
  programa ou do System32, variáveis de ambiente que redirecionariam o GTK apagadas ao iniciar e
  aviso permanente se a pasta do programa puder ser alterada pelo usuário comum.
- **Temas**: botão Aparência na barra (e no menu) com Automático (segue o sistema), Claro,
  Escuro (a página também escurece, com o matiz das imagens preservado), Leitura confortável
  (papel quente, menos azul) e Neon (interface multicolorida; a página fica como o PDF).
- **Ajuste de visão** da página na tela, combinável com qualquer tema: protanopia,
  deuteranopia, tritanopia (daltonização), alto contraste e tons de cinza. Aplicado na cópia do
  bitmap já validada; o PDF e a impressão não mudam.
- **Imprimir** (Ctrl+P): pré-visualização com as cores originais e depois o diálogo de
  impressão do sistema; as páginas vêm de um segundo renderizador confinado, até 300 dpi.
- **Modo apresentação** (F5, botão de tela cheia ou menu ☰): uma página por vez em tela cheia,
  avanço manual ou automático com tempo por página de 1 s a 1 h (10 s por padrão), pausa,
  recomeçar ao fim e escolha entre começar do início ou da página atual. A contagem só começa
  quando a página aparece; a tela não apaga durante a apresentação. Usa outro renderizador
  confinado, como a impressão, e as escolhas ficam guardadas nas preferências.
- Aviso educado de **anexos e vídeo/áudio**: a faixa explica que, por segurança, o recurso não
  está disponível no momento, e **Saiba mais** diz por quê, sem sugerir abrir o arquivo em outro
  programa. O detector próprio agora acha anexos presos a anotações (FileAttachment), que o
  poppler não contava, e mídia (RichMedia, Movie, Screen, Sound, Rendition, 3D).
- Tema e ajuste de visão ficam guardados em `preferencias.txt` (leitura estrita, 4 KiB).
- Teste ofensivo no Windows: 36 PDFs hostis gerados (ações para `\\servidor` e WebDAV, `Launch`,
  JavaScript, streams externos, bombas de descompressão, JBIG2/CCITT/JPEG/JPEG 2000 e TrueType
  com cabeçalhos mentirosos, padrões no limite, recursão, xref em ciclo) passam pelo
  renderizador confinado com escutas de rede ativas; novas sondas de fuga para tela, teclado,
  área de transferência, registro, janelas e caminhos UNC.
- **Relatar problema**: botão ao lado do erro e item no menu. Testa o confinamento do
  renderizador, mostra um relatório sem conteúdo, nome ou caminho do documento e abre no
  navegador uma issue do GitHub já preenchida com ele. O leitor não envia nada sozinho.

- Manual em mdBook (`docs/manual/`), com guia do usuário, empacotamento, segurança,
  desenvolvimento e referência; capturas de tela geradas com o leitor real (`scripts/capturas.sh`).
- `CONTRIBUTING.md`, `SECURITY.md`, `CODE_OF_CONDUCT.md` e modelos de issue e pull request.
- CI no GitHub Actions com execução real em Ubuntu 24.04 (x86_64 e aarch64), Debian 13, Arch Linux
  e, de forma exploratória, Flatpak (GNOME 51); `cargo audit` e `cargo deny`; compilação e
  verificação de links do manual.
- Zoom por pinça no touchpad (Wayland) e na tela de toque.
- Dicas de uso ao passar o mouse: com o mouse parado, um cartão com nome, atalho, o que o
  controle faz e como usar. Ligadas por padrão no Windows; no Linux, pelo item "Dicas ao passar
  o mouse" do menu. Com elas desligadas, cada controle mostra o rótulo simples do sistema.
- Tema no estilo do Windows 11 (claro e escuro), usado na versão para Windows.
- Testes em Wayland real (sway headless) no CI: nitidez por escala e renderizador do GTK, troca
  de escala com o app aberto, rolagem, app_id e teclado (`scripts/wayland/`).
- Teste que compara a página renderizada com e sem confinamento e exige igualdade byte a byte,
  para pegar degradação silenciosa causada pelo confinamento.
- Binários prontos para Linux x86_64 e aarch64: tarball com prefixo realocável e `install.sh`
  (instala em `/usr/local` ou `~/.local`, remove e verifica bibliotecas) e `.deb`. Os pacotes são
  reprodutíveis (`SOURCE_DATE_EPOCH`), e o instalador só aceita caminhos dentro do próprio prefixo.
  O workflow `release.yml` gera um rascunho de release com `SHA256SUMS` a cada tag `v*`.
- Caminho do renderizador definido na compilação (`CPS_LIBEXECDIR`), para pacotes que o instalam
  em `/usr/libexec/countpdfsimple` ou `/app/libexec/countpdfsimple`. O `make install` aceita
  `LIBEXECDIR`.

### Corrigido

- **Senha ficava na memória ao desistir da apresentação**: fechar o diálogo Apresentar sem começar
  não soltava a senha nem o arquivo (Windows e Linux).
- **Esc fecha os diálogos**: a janela capturava a tecla antes do diálogo, inclusive no da senha, na
  pré-visualização de impressão e na apresentação.
- **Senha: cancelar fechava outro documento.** Com o pedido de senha aberto, abrir outro PDF e
  depois cancelar fechava o PDF novo. Agora abrir outro documento encerra o pedido antigo.
- **Windows: abrir vários PDFs ao mesmo tempo podia falhar.** Cada janela recriava o perfil de
  isolamento do renderizador e atrapalhava as outras; agora ele só é criado se não existir
  (EP-CPS-65).
- **Busca em PDF malformado**: uma coordenada inválida vinda do documento podia encerrar o
  renderizador; o achado é descartado.
- `cargo deny` passa a analisar também as dependências do Windows, e os alvos de fuzzing
  `decodificador` e `javascript` compilam no Windows (o `renderizador` pede `--features poppler`).
- **Windows: executáveis sem a pasta de quem compilou.** As mensagens internas do Rust guardavam o
  caminho das bibliotecas na pasta do usuário da máquina que gerou o instalador. O caminho é trocado
  na compilação, e `montar-pacote.sh` recusa o pacote se algum aparecer.
- **Linux: o leitor deixa de abrir conexão X11 numa sessão Wayland.** O GTK já escolhia o
  Wayland, mas o driver Vulkan da NVIDIA abria uma conexão com o Xwayland sozinho quando achava
  `DISPLAY`, e no X11 um cliente pode observar outro. Numa sessão Wayland o leitor tira `DISPLAY`
  e `XAUTHORITY` do próprio ambiente antes de iniciar o GTK; `CPS_PERMITIR_X11=1` desliga, para
  diagnóstico. Sessões só X11 continuam como antes.

- **Windows: cursor do modo mão.** O GTK pedia os cursores `grab`/`grabbing` ao tema de cursores,
  que o pacote do Windows não tem, e mostrava um cursor genérico. O leitor desenha agora a mão
  aberta (modo mão) e a mão fechada (arrastando); abrir outro documento com o modo mão ligado já
  mostra a mão.

- Voz interna: os pacotes de idioma japonês e coreano saíam com bytes diferentes conforme a
  distribuição em que o motor era compilado (no Arch o `ja` não batia com o manifesto feito no
  Ubuntu). O compilador de dicionários do eSpeak NG desempatava grupos de regras de mesmo nome
  pelo endereço de memória; `scripts/voz/espeak-ng-ordem-estavel.patch` desempata pela ordem da
  fonte, e os 7 pacotes saem iguais no Ubuntu e no Arch (os hashes de ko e ja mudaram). O build
  do motor também deixou de baixar o sonic do GitHub, que não é usado: compila sem rede.
- A janela de doação da primeira abertura tomava o teclado nos testes Wayland (`funcional.sh`,
  `medir.sh`); eles passam `CPS_SEM_DOACAO=1`.
- O CI enviava o artefato `voz-pacotes` com o mesmo nome nos 4 jobs da matriz; agora é um por job.
- `install.sh --remover` dizia que as preferências ficavam em `~/.local/state`; ficam em
  `~/.config/CountPDFSimple`, e a mensagem agora cita também as pastas da voz.
- No Linux, a página ficava em branco ao abrir qualquer documento ("renderizador encerrou
  (enviar: Broken pipe)"): o renderizador nascia numa thread que terminava logo depois de abrir,
  e o Linux o encerrava junto com ela. Só o Linux era afetado.
- Em árabe, o contador de páginas aparecia invertido ("4 / 1" na página 1 de 4), no rodapé e na
  barra da apresentação.
- Pré-visualização de impressão: fechar não soltava o renderizador nem a memória das páginas
  (somava a cada abertura); um PDF com muitas páginas estreitas consumia mais de 1 GB; uma
  página pesada travava a janela por até 60 s e deixava as seguintes em branco; páginas muito
  grandes ou muito pequenas não tinham prévia e saíam em branco. A prévia mostra até 30 páginas
  (todas são impressas) e a janela não espera mais o renderizador.
- Aberto como administrador (por exemplo pelo fim do instalador), o leitor fechava ao abrir um
  PDF. Agora o instalador não abre o leitor no fim, e elevado ele recusa documentos com uma
  mensagem clara.
- "Abrir com" para PDF não aparecia depois de instalar.
- Na primeira abertura depois de instalar, a janela congelava e o PDF não abria ("pipe
  finalizado"). O documento agora abre sem travar a janela, e o primeiro início do
  renderizador tem mais tempo.
- Hindi aparecia em quadradinhos e o chinês misturava dois desenhos de letra; corrigido com
  a fonte certa de cada alfabeto. Textos revisados em hindi, chinês, japonês, coreano, russo e
  árabe; o botão Relatar problema e o resumo da busca agora também são traduzidos.
- **Segurança (Windows)**: o renderizador confinado ainda conseguia copiar a tela do usuário,
  instalar um gancho de teclado global e ler parte do registro do usuário (documentos
  recentes). Agora ele roda como AppContainer menos privilegiado (LPAC), numa estação de janelas
  e num desktop só dele; as sondas de fuga provam o bloqueio. Na bancada de desenvolvimento,
  rode de novo `scripts\windows\leitura-appcontainer.ps1`.
- **Segurança (Windows)**: um renderizador comprometido conseguia derrubar a interface enviando
  um bitmap com memória só reservada, ou apoiado num arquivo. A interface agora confere que
  toda a memória existe e recusa esse tipo antes de ler.
- **Segurança (Windows)**: a interface abria qualquer caminho recebido, inclusive *named pipes*
  e dispositivos. Agora recusa esses caminhos, abre sem deixar o outro lado se passar pelo
  usuário e exige arquivo em disco. Pastas de rede continuam funcionando.
- **Relatar problema**: um nome de usuário com certas letras Unicode derrubava o leitor ao montar
  o relatório (e o nome podia escapar para ele). E o conteúdo do arquivo de telemetria ia sem
  filtro para a issue pública; agora só passam campos e valores conhecidos.
- No tema do Windows, o botão "Abrir PDF" da tela inicial aparecia sem texto (branco sobre
  branco). Agora usa a cor de destaque do sistema, no claro e no escuro.

- No Windows 11 recente o renderizador confinado morria com `0xC0000142` antes de
  abrir qualquer documento: criado com console oculto, o `conhost.exe` dele nascia como processo
  filho, e a proibição de filhos barrava. Agora o renderizador nasce sem console
  (`DETACHED_PROCESS`), com todas as barreiras mantidas.

- No Windows a telemetria procurava o diretório em `HOME`/`XDG_STATE_HOME`, que não existem num
  `cps.exe` aberto pelo Explorador, e ficava desligada sem avisar. Agora usa
  `%LOCALAPPDATA%\CountPDFSimple`.

- O aviso de JavaScript não aparecia no Ubuntu 24.04 (poppler 24.02) quando o script estava na ação
  de abertura do documento. O renderizador agora tem detecção própria, independente da versão do
  poppler. Ela também enxerga nomes ofuscados (`/J#53`) e catálogos comprimidos em object streams.
  Tem limites de trabalho contra arquivos feitos para travá-la; um arquivo que os esgota recebe o
  aviso e abre normalmente.
  Nada mudou na execução: o leitor nunca executa JavaScript.
- Página borrada em monitores HiDPI e com escala fracionária no Wayland (1,25; 1,5; 1,75; 2): os
  tiles agora são renderizados em pixels físicos e alinhados à grade do monitor, inclusive depois de
  rolar e ao mover a janela para um monitor de outra escala. Medido contra a renderização de
  referência: de 23–26 dB para 52–61 dB (idêntico na prática).
- No Wayland sem D-Bus de sessão a janela recebia o app_id `cps` e perdia o ícone e o
  agrupamento na dock; agora é sempre `org.countpdfsimple.CPS`.
- Teste de referência de `AUDIT_ARCH` exigia o valor de x86_64 também em aarch64; agora há um
  valor por arquitetura. O filtro seccomp já estava correto.

### Problemas conhecidos

- Um PDF com fonte Type3 que chama a si mesma derruba o renderizador (falha do poppler). Fica
  contido: a interface avisa e o documento pode ser reaberto.
- PDFs muito grandes (mais de 4096 object streams) podem mostrar o aviso de JavaScript sem ter
  script; o documento abre normalmente.
- No Flatpak, fontes do host em `/run/host/fonts` ficam fora das regras do Landlock (a
  testar).

## Base importada — sem lançamento

Estado importado em 11/12/2026.

### Adicionado

- Interface GTK 4/libadwaita (`cps`) e renderizador isolado com poppler (`cps-render`), ligados
  por socket SEQPACKET; o PDF é passado por descritor e os pixels voltam em memfd selado.
- Confinamento do renderizador: higiene de processo, Landlock (ABI ≥ 4, direitos por ABI) e
  seccomp (x86_64 e aarch64), com falha fechada e sondas de fuga.
- Rolagem contínua, zoom de 25% a 800% em ladrilhos com cache, painel de miniaturas, salto por
  página.
- Seleção e cópia de texto higienizado; busca com destaque.
- Aviso de JavaScript e anexos embutidos.
- Telemetria local opcional, sem conteúdo do documento.
- Instalação de usuário com `.desktop` e ícones PNG e SVG.

[Não lançado]: https://github.com/Vini20-foss/CountPDFSimple/commits/main
[0.1.1]: https://github.com/Vini20-foss/CountPDFSimple/releases/tag/v0.1.1
