<!-- @v:1.3 @h:cps1 @t:contracts @s:ativo @c:docs/opencode/contracts.md fixes: - deps: crates/protocolo/src/lib.rs, crates/transporte/src/windows.rs, crates/confinamento/src/windows.rs, crates/confinamento/src/instalacao.rs, crates/gui/src/instalacao.rs, crates/gui/src/preferencias.rs, crates/voz/src/protocolo.rs, crates/gui/src/doacao.rs, empacotamento/flatpak/org.countpdfsimple.CPS.yml -->
# contracts — interfaces estáveis do CountPDFSimple

## C-01 Protocolo GUI ⇄ renderizador (QB-001)
- **Quadro:** cabeçalho fixo de 12 bytes (id `u32`, tipo, versão 1, tamanho) + corpo ≤ 64 KiB;
  tamanho declarado = tamanho real (`crates/protocolo/src/lib.rs`).
- **Um pedido em voo:** a GUI envia e espera a resposta antes do próximo; ids crescentes por
  janela; `Erro` carrega só `codigo`, mas o quadro carrega o `id` do pedido.
- **Bitmaps:** viajam em `memfd` selado, com `fstat` conferido pela GUI.
- **Tetos:** `MAX_PAGINAS` 100 000; `MAX_LADO_PX` 16 384; `MAX_BITMAP_BYTES` 256 MiB;
  `MAX_TILE_PX` e `MAX_MINIATURA_PX` 1 024, agora aplicados **também nas respostas**
  (`Tile`/`Miniatura`); `MAX_TEXTO_SELECIONADO_BYTES` 4 MiB; `MAX_ACHADOS_PAGINA` 256.
- **Códigos de erro:** 1 abrir, 2 sem documento, 3 página, 4 geometria, 5 bitmap,
  6 resposta acima do teto. Códigos são estáveis; texto do PDF nunca acompanha.
- **Mudança de contrato:** restringir `Tile`/`Miniatura` a 1 024 no consumidor (QB-001,
  11/12/2026) — o produtor já respeitava; o consumidor passou a reimpor.
- **`Aberto { paginas, javascript, anexos, midia }`** (15/12/2026): `midia` novo (RichMedia,
  Movie, Screen, Sound, Rendition, 3D). `javascript` = poppler **ou** detector próprio; `anexos` =
  maior entre poppler e detector (anexo em `FileAttachment`), teto `MAX_ANEXOS` 10 000. Servem só
  para avisar: nenhum caminho do código executa, abre ou reproduz esse conteúdo.
- **No Windows** os anexos de resposta (bitmap, texto) são seções de memória anônimas, não `memfd`
  (C-05).

## C-02 Posse de descritores
- A GUI abre o PDF e envia o fd por `SCM_RIGHTS`; o caminho nunca cruza o socket.
- O renderizador entrega pixels/texto em `memfd`; a GUI só mapeia após selos e `fstat`.
- Controle `SCM_RIGHTS` com mais de um fd é rejeitado/fechado; `MSG_CTRUNC` é erro.
- memfd recebido: **selos antes do tamanho** (`Memfd::de_fd_recebido`); tamanho só vale com
  `F_SEAL_SHRINK|GROW|WRITE|SEAL` presentes.

## C-03 Confinamento do renderizador
- Ordem: higiene → Landlock → seccomp; falha em qualquer etapa impede o desenho.
- Rede, `exec` e escrita no filesystem são negados; fontes são leitura via Landlock.
- Landlock: ABI mínima 4; direitos de fs = os que a ABI do kernel conhece (`direitos_fs`).
- seccomp: x86_64 e aarch64 (constantes da `libc`); metadados (`chmod`/`chown`/`utime`/`xattr`) nunca
  permitidos — o Landlock não os controla.
- Ambiente do renderizador: `env_clear` + `HOME`, `LANG`, `LC_ALL`, `LC_CTYPE`, `XDG_{CACHE,CONFIG,DATA}_HOME`,
  `FONTCONFIG_{FILE,PATH}`; `PWD=/`, cwd `/`.
- O renderizador nunca recebe caminho de arquivo, só o fd do documento.

## C-04 Instalação de usuário
- `~/.local/bin/cps`, `~/.local/libexec/countpdfsimple/cps-render`,
  `~/.local/share/applications/org.countpdfsimple.CPS.desktop` (Exec/TryExec absolutos),
  ícone em `~/.local/share/icons/hicolor/scalable/apps/`.
- Remoção: `make uninstall`; PDF padrão volta com `xdg-mime default <leitor> application/pdf`.

## C-05 Transporte no Windows (`crates/transporte/src/windows.rs`)
- Par de pipes anônimos no stdio do renderizador (`--stdio`); a GUI tem um vigia que encerra o
  renderizador se um pedido passar do prazo (pipes anônimos não têm timeout).
- PDF: a GUI abre com `abrir_documento` (recusa `\\.\`, `\\?\`, `\\…\pipe\`; `SECURITY_ANONYMOUS`;
  exige `FILE_TYPE_DISK`) e duplica o handle para o renderizador só com leitura; o número viaja no
  quadro, o caminho nunca.
- Respostas: o renderizador informa o número de uma seção dele; a GUI a puxa
  (`DuplicateHandle` com `DUPLICATE_CLOSE_SOURCE`), exige `MEM_COMMIT`, recusa seção de arquivo,
  confere o tamanho real da vista contra a geometria declarada e **copia** antes de usar.

## C-06 Confinamento no Windows (`crates/confinamento/src/windows.rs`)
- Criado pela GUI, suspenso: AppContainer **LPAC** sem capacidades
  (`CountPDFSimple.Renderizador`), estação de janelas e desktop próprios, lista de handles
  herdáveis só com o stdio, proibição de filhos, mitigações (`MITIGACOES`), job object com 1
  processo, 2 GiB, 300 s de CPU, restrições de interface e morte ao fechar o job.
- O renderizador confere com `verificar` (token de AppContainer e política de filhos) e recusa
  servir sem eles. Falha fechada em qualquer passo.
- Ambiente do renderizador: `SystemRoot`, `windir`, `LANG`, `LC_ALL` (+ `PATH` só na bancada,
  onde as DLLs estão no MSYS2); `TEMP`/`TMP`/`LOCALAPPDATA` apontam para a pasta do contêiner.
- Leitura do programa e das DLLs exige RX para S-1-15-2-2 ("todos os pacotes restritos"):
  `Program Files` já tem por padrão; a bancada e a CI concedem por `icacls`.

## C-07 Instalação no Windows (etapa 5; instalador gerado em 15/12)
- Por máquina, em `%ProgramFiles%\CountPDFSimple`, estrutura de prefixo: `bin\` (`cps.exe`,
  `cps-render.exe` e DLLs), `lib\gdk-pixbuf-2.0\2.10.0\` (só o módulo PNG), `share\`
  (esquemas, ícones Adwaita sem `icon-theme.cache`, dados do poppler, pt_BR, licenças),
  `etc\fonts\`. Só administradores e o TrustedInstaller escrevem. Pasta fixa (sem escolha no
  instalador); atualização apaga `bin/lib/share/etc` antigos antes de copiar.
- Montada por `scripts/windows/montar-pacote.sh`: toda DLL importada está em `bin\` ou no
  System32 (conferência estática), `arquivos.sha384` lista o hash de cada arquivo.
- Instalador `CountPDFSimple-<versão>-instalador-x64.exe` com `SHA384SUMS` e `SHA3-512SUMS`
  (formato `sha384sum`: `<hash> *<nome>`). Atalhos (menu, área de trabalho) e "Abrir com" são
  tarefas opcionais; "Abrir com" nunca muda o leitor padrão.
- `cps.exe` de release é programa de janela, com ícone e VERSIONINFO (`crates/gui/build.rs`).
- Os dois executáveis chamam `confinamento::instalacao::restringir_busca_de_dll` primeiro: DLL em
  tempo de execução só da pasta do programa ou do System32.
- O `cps.exe` remove do próprio ambiente, antes do GTK, as variáveis de
  `gui::instalacao::deve_remover` (prefixos `GIO_`, `GTK_`, `GDK_PIXBUF_`, `GSETTINGS_`, `GST_`,
  `GOBJECT_`, `GI_`, `FONTCONFIG_`, `FC_`; `XDG_DATA_DIRS`, `XDG_CONFIG_DIRS`,
  `PANGOCAIRO_BACKEND`).
- Autoverificação (`gui::instalacao::conferir`): pasta ou arquivo da instalação alterável pelo
  usuário atual → aviso permanente; elevado → aviso para abrir sem administrador. O relato leva
  só o estado, nunca caminhos.

## C-08 Preferências (`crates/gui/src/preferencias.rs`)
- `preferencias.txt` em `%LOCALAPPDATA%\CountPDFSimple` (Linux: `$XDG_CONFIG_HOME`), leitura
  estrita até 4 KiB, chave=valor, última linha válida vence, chave ou valor desconhecido ignorado.
- Chaves: `tema`, `visao`, `apresentacao_automatico` (`sim`/`nao`), `apresentacao_intervalo`
  (só dígitos, 1–3600), `apresentacao_repetir` (`sim`/`nao`). Quem grava relê antes, para não
  apagar o que outra parte guardou.

## C-09 Idioma da interface (15/12)
- Texto de origem: pt-BR no código. Toda frase visível passa por `idioma::t`/`tf` (ou `n_` em
  tabela estática, traduzida ao mostrar). `tf` só substitui `{}` em ordem; nada de frase montada
  por pedaços.
- Catálogos `crates/gui/traducoes/<id>.txt` (`pt:`/`tr:`), embutidos no executável. O teste
  `catalogos_completos` falha se faltar frase, sobrar frase ou mudar o número de `{}`.
- Escolha: preferência `idioma=` (`auto` ou id BCP 47) → idiomas do Windows na ordem → inglês.
  Frase ausente num catálogo cai para o inglês e depois para o original. Troca vale na próxima
  abertura.
- Relato de problema e mensagens técnicas internas ficam em pt-BR (leitor: o mantenedor).
- Instalador: idioma do Windows, inglês como reserva.
- Fontes no Windows: CSS de prioridade de usuário com `Idioma::fontes_windows` (fonte do idioma
  antes da Segoe UI nos ideogramas; todas as fontes de alfabeto sempre na lista, porque o menu
  mostra o nome de cada idioma). Idioma novo só entra conferido na tela.
## C-10 Leitura em voz alta (`crates/gui/src/voz.rs`, 16/12)
- Só lê a seleção, cujo texto veio do renderizador confinado e passou por `ler_texto`.
- `texto_para_voz`: no máximo `MAX_CARACTERES_VOZ` (20 000) caracteres, espaços colapsados, sem
  controle, marcas bidi/largura zero (ZWNJ/ZWJ ficam), BOM, uso privado; até 3 combinantes.
- SAPI 5 (`CLSID_SpVoice`) numa thread própria com COM multithread; `Speak` sempre com
  `SPF_ASYNC | SPF_PURGEBEFORESPEAK | SPF_IS_NOT_XML`. Nunca `SPF_PARSE_SSML`/XML: marcação
  poderia puxar áudio de arquivo ou URL. Vozes locais, sem rede.
- Voz e velocidade são as do Windows (Configurações → Hora e idioma → Fala).
- Ctrl+Shift+U alterna; Esc para sem limpar a seleção; abrir outro documento para a leitura.
- A tabela de métodos do ISpVoice é montada à mão: o teste `tabela_do_sapi_confere` a confere
  contra o SAPI real (GetVolume/GetRate/WaitUntilDone), sem tocar som.
## C-11 Impressão e pré-visualização (`crates/gui/src/impressao.rs`, 18/12)
- O renderizador da impressão vive numa thread própria (`Trabalhador`); a janela só espera por
  ele dentro do `draw-page` do diálogo do sistema.
- Prévia: no máximo `MAX_PAGINAS_PREVIA` (30) páginas, cada uma com 420 px de largura e no
  máximo `ALTURA_MAX_PREVIA` (1200) px de altura: pior caso ~60 MB. Todas as páginas são
  impressas; o diálogo avisa quando a prévia é parcial.
- Escalas nunca passam de `MAX_ESCALA`; tamanho de página acima de 4096 pt é pedido em escala 1.
- Uma impressão por vez (`Vez`); fechar a prévia por qualquer caminho solta o serviço, e o
  renderizador cai junto. Renderizador que morre é trocado, até `MAX_REINICIOS` (3) vezes, com
  o arquivo de volta ao início.

## C-12 Voz interna do Linux (`crates/voz`, `crates/gui/src/voz_interna.rs`, 19/12)
- Protocolo próprio GUI ⇄ `cps-voz`: pedido `[0x56, versão 1, tipo, idioma, tamanho u16, texto]`
  (texto ≤ 1 KiB UTF-8); resposta fixa de 8 bytes + memfd selado com PCM s16le mono 22 050 Hz
  (≤ 4 Mi amostras). A GUI confere selos, tamanho = amostras × 2 e teto antes de tocar.
- `cps-voz` usa perfil de confinamento próprio (`Perfil::voz`: Landlock só na pasta de dados,
  seccomp, 512 MiB, 120 s, 16 MiB) antes do primeiro pedido; `cps-voz-pacote` gera base e pacotes.
- `.cpsvoz` (base pt/en vai nos pacotes; es/ru/zh/ar/hi/ko/ja à parte): manifesto SHA-384
  compilado (`manifesto.rs`); hash conferido no arquivo inteiro antes de ler o formato; pacote
  adulterado/outra versão do motor é recusado. Instalação em `$XDG_DATA_HOME/CountPDFSimple/vozes`.
- Linux: duas camadas — primeiro speech-dispatcher por SSIP (socket Unix do usuário,
  `SO_PEERCRED`, `SSML_MODE off` conferido, `CANCEL self`); se ausente/falhar, `cps-voz`; sem
  nenhum dos dois, aviso no rodapé. No Flatpak o sandbox não tem speech-dispatcher nem socket
  (`Config::usa_sistema()` é falso com `flatpak=true`), então a voz interna é usada diretamente;
  base pt/en incluída e extras (`cps-voz-<código>-<versão>.cpsvoz`) instalados manualmente via
  **Leitura em voz alta → Instalar idioma…** (portal) ou pasta XDG do app.

## C-13 Doação Pix e preferências (`crates/gui/src/doacao.rs`, `preferencias.rs`, 19/12)
- QR Code PNG e chave Pix estáticos embutidos no binário; o app não abre rede. Janela na primeira
  abertura uma vez (`doacao_vista=sim` em `preferencias.txt`; `CPS_SEM_DOACAO=1` pula) e sempre
  em ☰ → Sobre.
- `preferencias.txt` (≤ 4 KiB, chave=valor, desconhecidos ignorados) guarda tema, visão, idioma,
  voz, apresentação e `doacao_vista`; gravação relê antes para não apagar outras chaves.

## C-14 Flatpak (`empacotamento/flatpak/org.countpdfsimple.CPS.yml`, 19/12)
- Runtime `org.gnome.Platform//51`; permissões `ipc`, `wayland`, `fallback-x11`, `pulseaudio`,
  `dri`; sem rede e sem `--filesystem` (PDFs pelo portal).
- **Wayland preferido, X11 só fallback.** Medido no sandbox: com Wayland, `WAYLAND_DISPLAY` é
  `wayland-1`, `DISPLAY` fica vazio e `/tmp/.X11-unix` não é exposto; sem Wayland, `DISPLAY=:0` e
  `/tmp/.X11-unix/X0` aparecem. O `cps` ainda aplica `EP-CPS-61` (`isolar_do_x11`) como defesa em
  profundidade.
- Voz: runtime sem speech-dispatcher/socket; a voz interna (`cps-voz` + base pt/en) é usada
  diretamente; extras `.cpsvoz` são instalados manualmente (portal) na pasta XDG do app.
- O renderizador continua confinado por Landlock+seccomp dentro do sandbox (job exploratório do CI).