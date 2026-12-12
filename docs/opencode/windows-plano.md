# Port para Windows: plano

Pedido do mantenedor (12/12): build para Windows no mesmo repositório privado, testado no GitHub
Actions, com instalador simples e um log de diagnóstico que o usuário pode enviar por e-mail
quando algo quebrar. O log só cobre funções críticas que podem falhar conforme a versão e a
máquina, e não coleta **nada** do usuário. A postura de segurança do Linux vale igual.

## Princípio

O desenho não muda: GUI sem poppler e renderizador separado, confinado **antes** de ler qualquer
byte do PDF, com falha fechada. Mudam os mecanismos. Cada linha abaixo diz o que substitui o quê e
como o teste prova que funciona. Isto é o mesmo critério do CI-HANDOFF: teste de confinamento que
falha é achado, nunca motivo para afrouxar.

## Modelo de ameaça: o Windows do usuário não é confiável

Pedido do mantenedor (12/12): partir do princípio de que o sistema onde o leitor é instalado pode
ter malware, que pode atacar o instalador e o próprio aplicativo. São três níveis de atacante:

| Atacante | O que dá para garantir |
|---|---|
| **PDF hostil** (o de sempre) | Tudo o que o Linux garante: renderizador confinado, falha fechada |
| **Malware sem privilégio de administrador**, no mesmo usuário ou em outro | Ele não consegue trocar binários nem DLLs do leitor, não injeta módulos pelo ambiente nem por diretório de busca de DLL e não sequestra o instalador pela pasta Downloads. Se a instalação estiver adulterada, o leitor detecta e avisa |
| **Malware com administrador, ou que já injeta código em processos do usuário** | **Nada garante.** Ele é dono da máquina: troca qualquer arquivo e lê qualquer memória. É a primeira das "10 leis imutáveis da segurança" da Microsoft. A defesa aqui é o antivírus e o Windows atualizado; o leitor só não facilita |

Medidas, cada uma com teste no CI quando der:

1. **Instalação por máquina em `C:\Program Files\CountPDFSimple`**, que exige administrador uma
   vez. Nessa pasta, só administradores e o TrustedInstaller escrevem. Isso troca o plano
   anterior (instalar por usuário em `%LOCALAPPDATA%` sem administrador): nessa pasta qualquer
   processo do usuário, inclusive malware sem privilégio, poderia substituir o `cps.exe` ou uma
   DLL do GTK. *Teste:* depois de instalar, um processo comum tenta gravar na pasta e falha.
2. **Autoverificação ao iniciar.** O `cps.exe` confere, pela ACL efetiva, se a própria pasta
   **e** a do renderizador são graváveis pelo usuário atual sem elevação. Se forem (instalação
   copiada para um lugar inseguro, ou ACL adulterada), mostra um aviso permanente e registra o
   fato no log de diagnóstico. *Teste:* executar a partir de uma pasta gravável e conferir o aviso.
3. **DLLs só de lugares confiáveis.** A primeira coisa nos dois executáveis é
   `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32 | LOAD_LIBRARY_SEARCH_APPLICATION_DIR)`,
   além de `SetDllDirectoryW("")`: nada vem do diretório atual nem do `PATH`. As DLLs do GTK
   ficam na pasta do executável (protegida pela medida 1). *Teste:* uma DLL plantada no diretório
   atual e no `PATH` não é carregada.
4. **Ambiente saneado.** Malware sem privilégio pode definir variáveis de ambiente do usuário que
   o GTK, o GLib e o fontconfig leem, como `GIO_EXTRA_MODULES`, `GDK_PIXBUF_MODULE_FILE`,
   `GTK_EXE_PREFIX`, `FONTCONFIG_FILE`, `XDG_DATA_DIRS` e `GSETTINGS_SCHEMA_DIR`, e assim fazer o
   app carregar módulos do atacante. O `cps.exe` apaga ou fixa essas variáveis para a própria
   instalação **antes** de inicializar o GTK. O renderizador é criado com um bloco de ambiente
   montado do zero, sem herdar nada. *Teste:* `GIO_EXTRA_MODULES` apontando para uma DLL de prova
   não a carrega.
5. **Renderizador por caminho absoluto**, derivado da pasta do `cps.exe` (protegida), nunca do
   `PATH` nem do diretório atual. A linha de comando vai com aspas (o caso clássico de caminho sem
   aspas com espaço em `Program Files`).
6. **Instalador.**
   - Inno Setup em versão fixa, baixado no CI com o hash conferido. Ele já carrega DLLs de
     sistema só do System32, contra plantio de DLL na pasta Downloads.
   - O instalador não executa nada da pasta de onde foi aberto e não usa `%TEMP%` gravável por
     outros.
   - Grava só em `Program Files`, no menu Iniciar e na chave de desinstalação, e define as ACLs
     padrão da pasta, sem afrouxá-las.
7. **Processo da GUI menos exposto** (a avaliar). Uma DACL no próprio processo, com uma ACE
   `OWNER RIGHTS`, nega a outros processos do mesmo usuário escrever na memória ou criar threads
   nele depois de aberto. Isso não impede o malware de abrir a **própria** cópia do leitor já
   adulterada na memória: só protege a instância que o usuário abriu. Entra só se não quebrar
   acessibilidade (leitores de tela) nem o GTK.
8. **Download íntegro sem certificado.** O release publica `SHA256SUMS`, e o manual ensina a
   conferir com `Get-FileHash` no PowerShell. Sem assinatura de código, essa é a única forma de o
   usuário saber que o instalador não foi trocado no caminho. Quando houver certificado, a
   assinatura entra também nas DLLs e no renderizador.

Limite que fica, sem esconder: em máquina já comprometida por administrador, o leitor não
garante nada. O log de diagnóstico registra o que a autoverificação viu, para o mantenedor
diferenciar um bug de uma instalação adulterada.

## Mapeamento por camada

| Linux (hoje) | Windows (proposto) | Prova no CI |
|---|---|---|
| Processo filho + `socketpair` | `CreateProcessW` com `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` (herda **só** as duas pontas do pipe) | sonda lista os handles herdados |
| `SCM_RIGHTS` (fd do PDF) | GUI abre o PDF e chama `DuplicateHandle` para o processo do renderizador, só com `GENERIC_READ`; o número viaja na mensagem | sonda tenta escrever no handle recebido: tem de falhar |
| `memfd` selado (bitmap, texto) | seção de memória anônima (`CreateFileMappingW` no pagefile). A GUI valida o tamanho e **copia** para memória própria antes de usar, sem janela entre checagem e uso | teste com renderizador malicioso que reescreve a seção depois de responder |
| Landlock (nenhum arquivo) | **AppContainer** sem capacidades: sem acesso a arquivos do usuário, rede ou registro de escrita | sondas: ler `%USERPROFILE%`, abrir socket, gravar em `%TEMP%` → negados |
| seccomp (`execve`, `mprotect` exec, `kill`) | *job object* com `ActiveProcessLimit=1` e `PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY` (sem filhos); políticas de mitigação: `ProhibitDynamicCode` (sem memória executável nova), `ExtensionPointDisable`, `ImageLoad` (sem DLL remota ou de baixo nível de integridade), `StrictHandleCheck` | sondas: `CreateProcess`, `VirtualAlloc(PAGE_EXECUTE_READWRITE)`, `OpenProcess` na GUI → negados |
| rlimits (AS 2 GiB, CPU 300 s, NOFILE 32) | limites do *job object*: `ProcessMemoryLimit` 2 GiB, `PerProcessUserTimeLimit` 300 s, `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` (o renderizador morre junto com a GUI) | sonda que aloca 3 GiB → morre |
| `PR_SET_NO_NEW_PRIVS`, higiene | token sem privilégios; ordem de DLLs com `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32 \| APPLICATION_DIR)` nos dois processos | inspeção do token na sonda |

A verificar cedo, antes de escrever o resto:
- se o poppler e o fontconfig do MSYS2 leem `C:\Windows\Fonts` de dentro do AppContainer;
- se alguma dependência (glib, cairo, pixman, freetype, poppler) pede memória executável nova
  sob `ProhibitDynamicCode`. Nenhuma deveria, mas só a sonda prova.

Nos dois casos a resposta vem da comparação de bitmap confinado × não confinado, a mesma que o
Linux já exige. Se algo exigir afrouxar, vira achado no radar, com causa investigada, e não vira
exceção silenciosa.

## Transporte Windows (etapa 2): desenho

O renderizador fica num AppContainer e não consegue abrir o processo da GUI. Por isso é sempre a
GUI, o *broker*, quem move handles, como no sandbox do Chromium:

- **Canal:** dois pipes anônimos, um em cada sentido. O filho herda só as suas pontas, por
  `PROC_THREAD_ATTRIBUTE_HANDLE_LIST`, sem nome no namespace, para que outro processo não consiga
  se conectar. Os quadros têm prefixo de tamanho `u32`, com teto (`MAX_QUADRO`) conferido
  **antes** de alocar.
- **GUI → renderizador (PDF):** a GUI abre o arquivo e chama `DuplicateHandle` para o processo
  filho só com `FILE_GENERIC_READ` (leitura de dados e atributos, sem escrita nem
  exclusão), que é o que `CreateFileMapping` e o `GWin32InputStream` do poppler exigem. O número do handle vai no quadro.
- **Renderizador → GUI (bitmap, texto):** o renderizador cria uma seção anônima e manda o número
  do handle **dele**. A GUI puxa o handle com `DuplicateHandle(filho → GUI,
  DUPLICATE_CLOSE_SOURCE)`, mapeia só para leitura, confere o tamanho real pela vista
  (`VirtualQuery`) e **copia** para memória própria antes de validar. O renderizador pode
  continuar escrevendo na seção, mas isso só muda pixels que ele já controla, e a cópia validada é
  a única coisa que a GUI usa. Um número de handle mentiroso (o do PDF, por exemplo) falha no
  `MapViewOfFile` ou no tamanho, e o documento é encerrado.
- **Interface comum:** `transporte` passa a expor `Canal` e `Anexo` (`OwnedFd` no Linux,
  `OwnedHandle` no Windows). O Linux continua com socket SEQPACKET e memfd selado, sem mudança de
  comportamento. Os testes de protocolo rodam nas duas plataformas.

## Interface no Windows: bonita sem abrir mão da segurança

Pedido do mantenedor (12/12): o público do Windows espera uma interface no estilo do Windows 11,
com sombras, resposta visual e dicas de uso ao parar o mouse sobre cada parte da tela.

**Decisão:** a interface continua em GTK 4 + libadwaita, com o **tema Fluent** (`tema.rs` +
`fluent.css`) e as **dicas de uso** (`dicas.rs`). Alternativas descartadas:
- **WinUI 3:** o suporte em Rust é imaturo e exigiria uma segunda interface inteira para auditar.
- **WebView2/HTML:** colocaria um motor de navegador no processo que recebe dados do renderizador.

Com o GTK, a GUI auditada é a mesma nos dois sistemas.

- **Tema Fluent:**
  - paleta clara e escura com os valores públicos dos tokens do Windows 11 (fundo Mica sólido
    `#F3F3F3`/`#202020`, preenchimentos e bordas semitransparentes);
  - cantos de 4 px nos controles e 8 px em menus e cartões, com sombra;
  - botões "sutis" na barra superior, linha de destaque na caixa de texto com foco e barras de
    rolagem finas;
  - destaque e modo escuro seguem o sistema, via libadwaita.

  O CSS é embutido no executável e montado só de constantes: nada lido do disco (testado). Uma
  pasta de tema gravável seria um caminho para malware sem privilégio mexer na interface.
- **Dicas:**
  1. com o mouse **parado por 1,5 s**, um cartão com nome, atalho, o que o controle faz e como
     usar;
  2. o rótulo rápido do sistema (nome e atalho) só aparece com as dicas desligadas. No Windows
     real os dois juntos se sobrepunham: o backend Win32 não esconde o tooltip já aberto quando
     o cartão aparece.

  Regras:
  - nas regiões grandes (página, miniaturas), o cartão aparece uma vez por sessão e só depois de
    movimento real do mouse;
  - fecha ao mexer o mouse, clicar, rolar ou após 10 s;
  - texto puro, constante, sem markup, e nada vem do PDF;
  - redação revisada (skill de UX copy) com regras testadas: frases curtas que não repetem o
    título e atalhos que existem de verdade no app;
  - descrição acessível para leitores de tela;
  - um item no menu liga e desliga as dicas (padrão: ligadas no Windows).
- **Conferido em Xvfb** (claro e escuro, com xdotool movendo o mouse de verdade). Esse teste achou
  três bugs, todos corrigidos antes do commit:
  - laço infinito: o cartão anexado à lista de miniaturas gerou 2,7 milhões de avisos;
  - cartão de região disparado ao abrir a janela, sem o usuário pedir;
  - cartão fechando sozinho por um evento "saiu" falso do sistema de janelas.
- **Conferido no Windows real** (Windows Server 2022 e Windows 11 24H2 no CI, capturas como
  artefato `capturas-<runner>` e em base64 no log do job), com o PDF renderizado pelo processo
  isolado através do transporte Windows:
  - cartões com sombra e cantos arredondados sobre a janela, nos temas claro e escuro; janela
    com cantos e sombra do próprio Windows 11;
  - o mouse é movido com `mouse_event` (entrada real): só reposicionar o cursor não chega ao GTK
    como movimento;
  - achados, corrigidos: o tooltip nativo ficava atrás do cartão (acima); e o Win32 manda um
    "movimento" sem deslocamento quando a janela aparece sob o ponteiro, o que gastava a dica
    de região da sessão. Regiões agora exigem deslocamento real (≥ 2 px). O rastro
    `CPS_DEPURAR_DICAS=1` (nomes de evento e coordenadas) mostrou as duas causas.
- **A conferir ainda:** escala de 125/150% e o destaque de cor do sistema.

## Impressão: pelo sistema de impressão do próprio Windows

Pedido do mantenedor (12/12): imprimir pelo que todo Windows tem e deixar a segurança da impressão
com ele. O leitor só precisa garantir que funciona em qualquer Windows.

- **Caminho:** o `GtkPrintOperation`, que no Windows abre o **diálogo nativo de impressão** e
  desenha pelo GDI no spooler e nos drivers instalados. Funciona com qualquer impressora que o
  Windows conheça, inclusive a "Microsoft Print to PDF" que vem no sistema.
- **O PDF nunca chega ao spooler nem aos drivers:** é a mesma regra do Linux ("o PDF nunca vai ao
  CUPS", CI-HANDOFF). O renderizador confinado rasteriza cada página na resolução da impressora,
  com os limites do protocolo. A GUI recebe esses bitmaps validados e copiados e os desenha no
  contexto de impressão. Drivers de impressora são código de terceiros, muitas vezes frágil; eles
  recebem só imagens, nunca o arquivo hostil.
- **Teste no Windows real (CI):**
  - criar, por PowerShell, uma impressora com o driver "Microsoft Print To PDF" e uma porta que
    grava num arquivo (`Add-PrinterPort` + `Add-Printer`);
  - imprimir sem diálogo pelo leitor;
  - conferir o número de páginas e o tamanho do arquivo gerado;
  - comparar cada página rasterizada com a referência (PSNR, como no Wayland).
- Depende das etapas 2 e 3: sem transporte e confinamento no Windows, não há página para imprimir.

## Rigor dos testes no Windows real

- **Matriz:** `windows-2022` (base do Windows 10 21H2) e `windows-2025` (base do Windows 11
  24H2). O `windows-11-arm` entra se o runner estiver liberado para repositório privado.
- **Em Windows de verdade, nunca em simulação:**
  - sondas do confinamento;
  - comparação de bitmap confinado × não confinado;
  - impressão em arquivo;
  - captura de tela da interface real na sessão de desktop do runner, com o tema e uma dica
    aberta, guardada como artefato do CI;
  - instalação e desinstalação silenciosas do instalador, conferindo as ACLs da pasta.

## Build e CI

- Toolchain: MSYS2 UCRT64 (`msys2/setup-msys2`, fixada por SHA) com `gtk4`, `libadwaita` e
  `poppler` do próprio MSYS2, e Rust `x86_64-pc-windows-gnu`. É o caminho documentado do gtk-rs
  para Windows.
- Job `windows` no `ci.yml`: compilar, rodar os testes portáveis (`protocolo`, `telemetria`,
  `render::javascript`), as sondas de confinamento do Windows e a comparação de bitmap. O
  `windows-latest` é Windows Server; um segundo job em `windows-11-arm` entra se esse runner
  estiver liberado para repositório privado (a confirmar no primeiro push).
- Pacote: pasta com `cps.exe`, `cps-render.exe` e as DLLs do MSYS2 que o `ldd` listar (copiadas
  pelo script, nunca à mão). Nada de `icon-theme.cache` (CI-HANDOFF).

## Instalador

- **Inno Setup**: assistente comum do Windows (avançar, avançar, concluir), instala **por
  máquina** em `C:\Program Files\CountPDFSimple` (pede administrador uma vez; motivo no modelo
  de ameaça), com atalho no menu Iniciar, associação opcional com `.pdf` e desinstalador em
  "Aplicativos instalados". Sem versão portátil `.zip`: ela rodaria de uma pasta gravável e
  dispararia sempre o aviso da autoverificação.
- **Assinatura de código:** sem certificado, o SmartScreen mostra "O Windows protegeu o
  computador" nos primeiros downloads. Um certificado custa dinheiro e exige identidade
  verificada: **decisão do mantenedor**. Até lá, os arquivos são publicados com `SHA256SUMS`.

## Log de diagnóstico enviável

Separado da telemetria de uso (que registra nome de arquivo e fica só local). Regras:

- **Só eventos de funções críticas:**
  - versão e build do Windows (`RtlGetVersion`), arquitetura;
  - versões de GTK e poppler, renderizador do GTK escolhido, escala do monitor;
  - cada passo do confinamento, com ok ou código de erro (`GetLastError`/`HRESULT`);
  - início e fim do renderizador, código de saída;
  - erros do instalador.
- **Nunca:** nome ou caminho de arquivo (caminhos contêm o nome do usuário), nome do computador,
  nome do usuário, conteúdo do PDF, termos de busca, rede, identificadores de máquina.
- **Defesa em profundidade:** antes de gravar, um filtro substitui por `<…>` qualquer ocorrência
  de `%USERNAME%`, `%COMPUTERNAME%`, `%USERPROFILE%` e de letras de unidade seguidas de caminho.
  Teste de unidade com nomes acentuados e com espaços.
- **Arquivo local**, com rotação, em `%LOCALAPPDATA%\CountPDFSimple\diagnostico.log`.
  Essa pasta é gravável pelo usuário, e portanto por malware sem privilégio. O leitor nunca
  interpreta o log como configuração (só acrescenta linhas), e quem recebe o relatório o trata
  como dado não confiável: pode ter sido forjado.
- **Envio só por ação do usuário.** Botão "Relatar problema" (e uma página no fim do instalador
  se a instalação falhar):
  1. mostra o texto **inteiro** que será enviado, para o usuário ler;
  2. salva uma cópia na Área de Trabalho;
  3. abre o cliente de e-mail com `mailto:` para o endereço do mantenedor, já com assunto e
     instruções. O `mailto:` não anexa arquivos, então o usuário anexa a cópia salva (ou o texto
     vai no corpo, se for curto).

  Nada é enviado sozinho. O programa não abre conexão de rede nenhuma.
- O endereço de e-mail entra **só** no build Windows, por pedido explícito do mantenedor, e
  aparece na tela antes do envio.

## Etapas

1. **CI mínimo:** compilar os crates portáveis e a GUI no MSYS2; renderizador ainda sem
   confinamento, então nada é publicado.
2. **Transporte Windows:** pipe, `DuplicateHandle`, seção de memória com cópia validada, com os
   mesmos testes do protocolo.
3. **Confinamento Windows:** AppContainer, job object e mitigações, mais as sondas e a comparação
   de bitmap. **Só a partir daqui há binário utilizável.**
4. **Log de diagnóstico** com filtro e testes, e botão "Relatar problema".
5. **Instalador** Inno Setup, pacote e `release.yml` com Windows.
6. **Auditoria** nas oito camadas, como a de 12/12.

Nenhuma etapa publica binário antes da 3: renderizador sem confinamento não sai do CI.
