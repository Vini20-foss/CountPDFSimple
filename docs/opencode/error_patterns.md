<!-- @v:0.1 @h:cps1 @t:error_patterns @s:ativo @c:docs/opencode/error_patterns.md fixes: - deps: docs/fase0/RELATORIO.md -->
# error_patterns — memória imunológica do CountPDFSimple

## EP-CPS-01 Landlock nega REFER e direitos não tratados por padrão — CONFIRMADO (herdado EP-093)
Sintoma: rename/link entre diretórios falha com EXDEV; auditoria mostra `fs.refer`.
Causa: ruleset que trata só parte dos direitos; o kernel nega o resto por padrão.
Regra: tratar **todos** os bits de fs (0..=16 na ABI 10), inclusive REFER/RESOLVE_UNIX, e provar com
sonda. Aqui não há escrita no renderizador, então REFER fica negado de propósito — mas negado
explicitamente, não por omissão.

## EP-CPS-02 SECCOMP_RET_TRAP devolve o número da syscall, não -ENOSYS — CONFIRMADO (22/11)
Sintoma: `getpid` "retorna" 39; `access` "retorna" 21; falha vira sucesso falso.
Causa: no par kernel 7.2/glibc, o registrador de retorno mantém o número da syscall.
Regra: TRAP serve para descobrir uso, não para medir comportamento. Na lista final, negar com
`EPERM`/`EACCES`; nunca `ENOSYS` para fs (bibliotecas tratam como "arquivo não existe").

## EP-CPS-03 fontconfig depende de access/readlink; negar degrada o render em silêncio — CONFIRMADO
Sintoma: bitmap diferente do baseline, sem erro fatal; "Cannot load default config file".
Causa: allowlist sem `access`/`readlink`; fontconfig conclui que `fonts.conf` não existe.
Regra: `access` e `readlink` são de carga real. Comparar hash do bitmap com baseline em todo teste de
confinamento, não apenas "renderizou sem crashar".

## EP-CPS-04 glib chama getcwd quando PWD diverge — CONFIRMADO (herdado EP-095)
Regra: renderizador sempre `chdir("/")` + `PWD=/`; `getcwd` permitido ou negado com errno tratado.
Testar abertura pelo gerenciador de arquivos, não só pelo terminal.

## EP-CPS-05 GUI: reentrar no RefCell dentro de callback derruba o app — CONFIRMADO (22/11)
Sintoma: ao abrir qualquer PDF, `panicked at ... RefCell already mutably borrowed`, seguido de
"thread caused non-unwinding panic. aborting." e core dump.
Causa: `trocar_bitmap` segurava `doc.borrow_mut()` e chamava `atualizar_zoom()`, que fazia
`doc.borrow()`. O pânico atravessa callback GTK (não unwinding) e aborta.
Regra: dentro de um `borrow_mut`, só mexer em campos que não releem o mesmo `RefCell`; atualizar
rótulos diretamente. Testar a GUI com interação real (clique/teclado), não só compilar.

## EP-CPS-06 xdotool `key --window` não chega ao GTK4 — CONFIRMADO (22/11)
Evento sintético via `XSendEvent` é ignorado. Para testar: focar com clique real e usar `xdotool key`
(XTEST), ou clicar com o ponteiro em coordenadas da janela. Capturar só a janela (`import -window`),
nunca a tela inteira.

## EP-CPS-07 GUI: clique por coordenada pode acertar a decoração — CONFIRMADO (22/11)
Sintoma: teste com `xdotool mousemove --window ... 56 46 click 1` fechou a janela; `import` ficou
pendurado num id morto e o processo de teste ficou órfão.
Causa: a posição (56,46) é o botão de fechar da decoração CSD, não o controle desejado.
Regra: para automação de GUI, preferir atalho de teclado dedicado (ex.: `Ctrl+B`) a coordenada; conferir
que o processo continua vivo antes de capturar; encerrar sempre `xdotool`/`import` e conferir.

## EP-CPS-08 GtkBox horizontal: filho precisa de hexpand — CONFIRMADO (22/11)
Sintoma: ao colocar o painel ao lado da página, a área da página encolheu para um quadrado mínimo.
Causa: `ScrolledWindow` dentro de `GtkBox` sem `hexpand(true)` não recebe a largura restante.
Regra: em layout horizontal, quem deve ocupar o restante recebe `set_hexpand(true)`; validar com captura.

## EP-CPS-09 teste de formato que só olha substring deixa JSON quebrado passar — CONFIRMADO (28/11)
Sintoma: `telemetria.jsonl` gravava `{"ts":X,{"evento":…}` — JSON inválido — e o teste unitário passava
porque conferia `contains("\"ts\":")` e `contains("\"evento":")`.
Causa: composição manual do objeto (`insert_str` antes do JSON serializado) + asserção por substring,
que valida presença, não validade.
Regra: quando o contrato é "formato legível", o teste tem de **parsear** o que alega verificar
(serde_json::from_str por linha), não buscar pedaços. E compor objetos com `#[serde(flatten)]` em vez
de colar strings; flatten+enum com tag interna não desserializa (limitação serde) — serializar com
flatten, validar com `serde_json::Value`.

## EP-CPS-10 foco num widget do tamanho da página faz o ScrolledWindow rolar sozinho — CONFIRMADO (28/11)
Sintoma: ao arrastar para selecionar texto, o conteúdo "tremia"/parecia deslocado; a telemetria mostrou
`tamanho_chegou pagina 1` logo depois de `selecao_iniciada`, sem o usuário ter rolado.
Causa: `grab_focus()` no overlay da página (adicionado para o Ctrl+C funcionar) agenda a rolagem até o
widget focado; como o overlay tem o tamanho da página inteira, o `GtkScrolledWindow` se desloca de forma
assíncrona **no meio do gesto**.
Regra: não usar foco para habilitar atalho — verificar o estado (há seleção?) na própria condição do
atalho. E desligar `kinetic_scrolling` quando o arrasto é interpretado pelo app (seleção/mão).
Confirmação sem pixels: telemetria não deve registrar `tamanho_chegou`/`tile_chegou` de páginas
vizinhas entre `selecao_iniciada` e `texto_selecionado`.

## EP-CPS-11 `cd && app &` faz `$!` ser o subshell, não o app — CONFIRMADO (28/11, repetido)
Sintoma: testes de GUI pegam a janela de uma instância antiga (app de instância única) ou "SEM JANELA";
`kill $pid` não encerra o app e sobra renderizador/instância.
Causa: `&` aplica-se à lista `cd … && app`, então `$!` é o PID do subshell.
Regra: rodar com `workdir` da ferramenta e comando direto (sem `cd &&`), ou `pkill -x cps` para limpar;
conferir `ps -C cps` antes e depois.

## EP-CPS-12 GTK4 não tem redraw parcial; overlay do tamanho da página treme no arrasto — CONFIRMADO (11/12)
Sintoma: durante o arrasto de seleção a imagem "tremia"/parecia se deslocar.
Causa: a seleção era desenhada num `GtkDrawingArea` que cobria a página inteira e era invalidado a cada
movimento; GTK4 redesenha o widget inteiro (não existe `queue_draw_area`), então cada movimento
re-snapshotava a página toda.
Regra: para feedback vivo sobre conteúdo grande, use um **widget pequeno posicionado por margens**
(seleção) e deixe o `DrawingArea` só para marcas que mudam raramente (achados). Nunca invalide a
página inteira por movimento de mouse.

## EP-CPS-13 focar campo recém-revelado falha — CONFIRMADO (11/12)
Sintoma: `Ctrl+F` abria o painel, mas digitar não ia para o campo de busca.
Causa: `grab_focus()` no mesmo evento em que o `Revealer` recebe `reveal_child(true)`; o campo ainda
não está mapeado/focável.
Regra: adiar o foco (`timeout_add_local_once` ~60 ms) depois de revelar; idem para qualquer widget
dentro de container que acabou de ser mostrado.

## EP-CPS-14 resposta fora do teto matava o servidor inteiro — CONFIRMADO (11/12)
Sintoma: busca numa página com MediaBox > 16 384 pt; o renderizador sumia e a GUI dizia
"renderizador encerrou".
Causa: retângulos de `Achados` eram recortados ao tamanho da página em **pontos**, mas o protocolo
limita coordenadas a `MAX_LADO_PX`; `codificar_resposta` falhava, `responder` propagava com `?` e
`servir` encerrava o laço.
Regra: erro de **codificação** de resposta vira `Resposta::Erro` (código 6) e o laço continua; só
erro de transporte encerra. Teste ponta a ponta com página 20 000×20 000 e termo no rodapé.

## EP-CPS-15 `Resposta::Erro` não limpava pedidos pendentes — CONFIRMADO (11/12)
Sintoma: após erros repetidos, spinner preso, tiles nunca repedidos (32 pendentes) e busca em
"Buscando…" para sempre.
Causa: o handler de `Erro` só mostrava o código; `tiles_pendentes`, `slot.pedidos`, `ids_tamanho`,
`miniatura_ids` e `paginas_buscadas` ficavam como estavam.
Regra: o frame traz o `id`; ao receber `Erro`, remover o id de todos os mapas, devolver o slot e
contabilizar a página de busca. `Erro` de busca também conclui o resumo.

## EP-CPS-16 `cmsg` com vários fds deixava os extras abertos — CONFIRMADO (11/12)
Sintoma: um `sendmsg` com dois fds em um único `SCM_RIGHTS` entregava o primeiro e deixava o segundo
instalado no processo da GUI (leak), sem `MSG_CTRUNC`.
Causa: `receber` lia só o primeiro fd do `cmsg` e ignorava o resto e o flag de controle truncado.
Regra: iterar todos os fds do `cmsg`, manter o primeiro e fechar os demais; tratar `MSG_CTRUNC` como
erro. Teste conta fds do mesmo inode (imune a paralelismo).

## EP-CPS-17 Landlock não controla chmod/chown/utime/xattr — CONFIRMADO (11/12)
Sintoma: sob `aplicar()` completo, leitura e escrita de um arquivo do usuário eram negadas, mas
`chmod` mudava o modo de 0600 para 0777.
Causa: limitação documentada do Landlock (metadados não são direitos de fs) + `chmod` (90) na
allowlist do seccomp desde a fase 0.
Regra: o que o Landlock não cobre só o seccomp barra. A família de metadados fica fora da allowlist
(teste `metadados_que_o_landlock_nao_cobre_ficam_fora_da_allowlist`) e há sonda `chmod`. Ao mexer na
allowlist, comparar hash de páginas renderizadas **sob confinamento** antes/depois (EP-CPS-03).
Resíduo: `newfstatat`/`statx`/`access`/`readlink` seguem permitidos e revelam existência e metadados
de qualquer caminho (só leitura; sem rede para exfiltrar) — R-31.

## EP-CPS-18 validar memfd recebido: selos antes do tamanho — CONFIRMADO por leitura (11/12)
Causa: `fstat` antes de `F_GET_SEALS` deixa o emissor encolher e selar no meio; tamanho velho passa
e o `mmap` além do fim dá SIGBUS na GUI. Regra: usar `Memfd::de_fd_recebido` (selos → tamanho).
A corrida não é reproduzida em teste; o teste fixa a ordem e o caso encolher+selar.

## EP-CPS-19 Landlock recusa direito que a ABI do kernel não conhece (EINVAL) — CONTRATO + SIMULADO (11/12)
Sintoma esperado: em kernel com ABI 4–8 (Debian 13 = 6.12/ABI 6; Ubuntu 24.04 = ABI 4) o renderizador
não sobe ("confinamento: Invalid argument") e nenhum PDF abre — falha fechada, invisível no kernel novo.
Causa: `handled_access_fs` com os 17 bits da ABI 9+; `landlock_create_ruleset` rejeita bit desconhecido.
Regra: `direitos_fs(abi)` (REFER 2, TRUNCATE 3, IOCTL_DEV 5, RESOLVE_UNIX 9; `linux/landlock.h`). Testar
caminhos de ABI antiga com `landlock_para_abi(abi)` em filho (kernel novo aceita subconjuntos). Limite:
a recusa em kernel antigo real ainda não foi observada (R-35).

## EP-CPS-20 literal numérico de x86_64 quebra em outra arquitetura — CONFIRMADO por leitura (11/12)
Exemplos: `O_DIRECTORY` = 0o200000 em x86_64, mas no aarch64 esse bit é `O_DIRECT`; números de syscall
diferem (e `access`/`readlink`/`unlink`/`poll`/`fork`/`chmod` nem existem no aarch64).
Regra: usar constantes da `libc` da arquitetura alvo; separar variantes antigas por `cfg`; arquitetura
não revisada não compila (`compile_error!`). Ao migrar, teste dourado do conjunto numérico na
arquitetura antiga. Syscalls ≥ 424 têm o mesmo número em todas (útil quando a `libc` ainda não exporta).

## EP-CPS-21 qemu-user não valida seccomp de outra arquitetura — CONHECIMENTO (11/12)
`qemu-aarch64` traduz as syscalls no próprio processo x86_64; o filtro BPF de aarch64 não é aplicado
pelo kernel como num ARM real. Validar confinamento ARM só em hardware/VM (`qemu-system-aarch64`) ou
executor ARM nativo de CI.

## EP-CPS-22 features de crate acima do que o código usa excluem distribuições — CONFIRMADO (11/12)
`gtk4 v4_24`/`libadwaita v1_10` exigiam GTK 4.24/libadwaita 1.10 sem usar nada deles. Achar o mínimo
descendo as features até falhar a compilação: GTK 4.12 (`load_from_string`), libadwaita 1.5
(`AlertDialog`/`AboutDialog`). Compilação não prova execução com a biblioteca antiga (R-35).

## EP-CPS-23 ícone do app não aparece no Plasma (menu e dock) — CAUSA CONFIRMADA no fonte (11/12)
Sintoma: `kiconfinder6` acha o ícone, mas menu e gerenciador de tarefas do Plasma mostram genérico.
Causa: (1) o KIconThemes monta a lista de subpastas do tema quando o processo inicia e descarta as que
não existem (`QFileInfo::exists(currentDir)` no construtor; sem KDirWatch). `~/.local/share/icons/hicolor/
scalable/apps` foi criada às 20:28, o plasmashell rodava desde 18:22. (2) Só instalávamos SVG; a spec
freedesktop §7 exige no mínimo PNG 48x48 em `hicolor/48x48/apps` (SVG é opcional).
Regra: `make install` gera PNG 16..512 + SVG (vale para KDE, GNOME, COSMIC). Sessão já aberta: sinal
`dbus-send --session --type=signal /KIconLoader org.kde.KIconLoader.iconChanged int32:0` ou reiniciar o
plasmashell/sessão. Teste com processo novo (`kiconfinder6`) não prova o que o Plasma vivo enxerga.

## EP-CPS-24 poppler 24.02 não acusa JavaScript em `/OpenAction` — CONFIRMADO no CI (12/12)
Sintoma: `detecta_javascript_no_documento` falha em Ubuntu 24.04 (x86 e ARM): `Aberto { javascript:
false }` para um PDF cujo catálogo tem `/OpenAction<</S/JavaScript/JS(...)>>`. Passa em Debian 13
(poppler 25.03) e Arch (26.11).
Causa: o `poppler_document_has_javascript` do 24.02 não olha a ação de abertura do catálogo. Provado
**fora** do confinamento: `pdfinfo -js` (poppler-utils 24.02) não lista nada para esse PDF e lista o
script quando ele está em `/Names/JavaScript`. Não é efeito do Landlock/seccomp.
Consequência: o banner de conteúdo ativo não aparece no Ubuntu 24.04 para o caso mais comum de
JavaScript (o que roda ao abrir). O script nunca é executado (poppler não tem motor JS); o que se
perde é o **aviso**. Teste mantido como está: a falha é verdadeira e fica vermelha até decidir (R-36).
Resolução (12/12): detector próprio no renderizador (`render::javascript`), combinado com o do
poppler; o mesmo teste, sem alteração, passa no poppler 24.02.
Regra: detecção que depende da versão da biblioteca do sistema precisa de teste executado na versão
mínima suportada, não só na da máquina de desenvolvimento.

## EP-CPS-25 teste "dourado" escrito numa arquitetura só — CONFIRMADO no CI (12/12)
Sintoma: `constantes_de_seguranca_batem_com_o_kernel` falhou no aarch64 real: exigia
`AUDIT_ARCH_ATUAL == 0xc000_003e` (x86_64) sem `cfg`, ao lado de uma asserção de `O_PATH` que já tinha
`cfg`. O código estava certo (`0xc000_00b7`); sondas e comparação de bitmap passaram no ARM.
Regra: constante que depende de arquitetura tem valor dourado por arquitetura (`EM_* | 64BIT | LE`),
e só executor nativo prova o caminho (EP-CPS-21). Compilar com `--target aarch64` não roda o teste.

## EP-CPS-26 executores do GitHub não têm kernel com Landlock antigo — CONFIRMADO no CI (12/12)
O `ubuntu-24.04` hospedado roda kernel 7.0 (`-aws`/`-azure`, HWE) com Landlock ABI 8, não o 6.8 de
lançamento (ABI 4). Containers herdam o kernel do executor. O objetivo 2 do CI-HANDOFF (ver um kernel
antigo real recusar bits desconhecidos) **não** é coberto pela matriz; o teste
`caminhos_de_abi_antiga_confinam_neste_kernel` exercita ABIs 4–8 por simulação num kernel novo.
Caminho: VM com kernel 6.8 (`qemu-system` + KVM no executor) ou máquina real (R-35).

## EP-CPS-27 seccomp padrão do Docker não atrapalha o confinamento — CONFIRMADO no CI (12/12)
Hipótese do CI-HANDOFF descartada: em `debian:trixie` e `archlinux:latest`, **sem**
`--security-opt seccomp=unconfined`, o processo de teste já tem filtro externo (`Seccomp: 2`) e mesmo
assim `landlock_*`, `seccomp(TSYNC)` e `prctl(NO_NEW_PRIVS)` funcionam: sondas, ABIs simuladas e
comparação de bitmap passam. Filtros seccomp empilham; o mais restritivo vence por syscall.

## EP-CPS-28 confinamento funciona dentro do Flatpak; SDK GNOME sem poppler — CONFIRMADO no CI (12/12)
Sob `flatpak run` do GNOME SDK 51 (sem `--devel`), com `Seccomp: 2` e `NoNewPrivs: 1` herdados,
Landlock ABI 8 e o filtro do renderizador aplicam normalmente: sondas, ABIs simuladas e comparação de
bitmap passam. O SDK não traz poppler-glib (compilar no manifesto). Fontes do host ficam em
`/run/host/fonts`, fora das regras do Landlock (R-37).

## EP-CPS-29 página borrada em HiDPI/escala fracionária — CORRIGIDO e medido (12/12)
Tiles em pixels lógicos ampliados pelo GTK: 25,8 dB (1,5) e 23,2 dB (2) contra `cps-render` na
mesma escala. Renderizar em pixels físicos não basta: a origem da página cai em meio pixel físico
(x 470 × 1,25 = 587,5; rolagem de 90 px = 112,5 px), e cairo/gl borram (23 dB) enquanto o ngl
arredonda cada tile para um lado (costuras de 1 px). Correção: tiles em pixels físicos +
`FixedAlinhado` (origem levada ao pixel físico mais próximo no snapshot) + `queue_draw` na
rolagem (sem ele, 25,5 dB depois de rolar em 1,25 — controle negativo). Filtro nearest piora o GTK
4.14 com gl (buffer de escala inteira + redução no compositor): descartado. Sintoma para
reconhecer: fração de pixels de borda na captura bem acima da referência (0,08 x 0,04).

## EP-CPS-30 automação no sway headless: teclado efêmero e sem ponteiro — CONFIRMADO (12/12)
`wtype` cria um teclado virtual por chamada; sem pausa (`-s 300`) a tecla chega junto com o
`enter` e o GTK a perde (nenhum erro, a vista simplesmente não muda). `swaymsg seat cursor` não gera
eventos: sem dispositivo, o assento não anuncia ponteiro (`wl_seat.capabilities(0)` no
`WAYLAND_DEBUG`). Sem D-Bus de sessão, o app_id vira o prgname (corrigido no app). Testes de
arrastar ficam para cliente `zwlr_virtual_pointer` próprio ou máquina real (R-29).
Tempo fixo também é oráculo frágil: o `sleep 2` antes do `grim` capturou meia página (12,5 dB) no
primeiro uso do ngl num runner lento (run 48976828559). Agora `medir.sh` espera os `tile_chegou` da
telemetria local e 1 s sem eventos novos. Não bastou: `tile_chegou` marca a chegada dos dados,
não o quadro na tela, e o ngl em llvmpipe falhou de novo (12,6 dB, run 48998240072). O oráculo
final mede o que importa: capturas repetidas até duas seguidas saírem idênticas.

## EP-CPS-31 detector de JavaScript quadrático em entrada hostil — CORRIGIDO (12/12)
`dicionario_antes` voltava até 64 KiB a cada `stream`: 15 MiB de `stream\n` levavam 130 s (release),
e 512 MiB travariam o renderizador até o `RLIMIT_CPU`. Encontrado na auditoria
(`docs/opencode/auditoria-2026-12-12.md`, A-1) com `crates/render/examples/js_estresse.rs`.
Correção: orçamentos de volta (16 KiB por stream, 64 MiB no total), de streams (1 milhão) e de
object streams (4096). **Orçamento esgotado conta como JavaScript**: senão o lixo gastaria o
orçamento e esconderia o script depois dele. Medido: 30 ms (15 MiB); pior caso 2,9 s em 256 MiB.
Sintoma para reconhecer: o tempo cresce com o quadrado do tamanho num arquivo de padrão repetido;
nesse caso, meça com `js_estresse` em 16 e 256 MiB e compare.

## EP-CPS-32 verificador de links leu HTML velho — CORRIGIDO (12/12)
Local `verificar_links_manual.py` deu 0 problemas e o job `manual` do CI falhou: a âncora
`#limitação-conhecida-ubuntu-2404` sumiu com o fechamento do R-36, mas `target/manual` não tinha
sido recompilado. Regra: verificar sempre por `make manual` (compila e depois confere).


## EP-CPS-33 handle "fechado" que continua válido no mesmo processo — CORRIGIDO (12/12)
No Windows real, `DuplicateHandle(..., DUPLICATE_CLOSE_SOURCE)` com origem e destino no mesmo
processo devolveu o mesmo número de handle: o teste "o número antigo não vale mais" falhou porque o
número passou a ser o handle novo. Não era defeito do transporte. Regra: provar transferência de
handle entre **dois processos** (como no uso real; no CI, um `ping` filho); nunca concluir algo
a partir de números de handle reaproveitados no próprio processo, que os testes paralelos também
alocam.
