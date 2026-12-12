<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/DOSSIER.md fixes: - deps: docs/opencode/audit-context/functions/ -->
# Dossiê de contexto — CountPDFSimple

> **Retrato do commit `72d38c0` (11/12/2026).** As citações de linha valem para aquele commit. Depois
> dele: R3/R8 (`Erro` não limpava pendências) e H1/H4 foram corrigidos; o memfd passou a ser lido
> selos → tamanho; o renderizador nasce com ambiente limpo; `chmod` é negado; o Landlock pede direitos
> por ABI. Estado atual: `docs/opencode/revisao-fragilidades.md` e `contracts.md`.

Este documento mapeia o que o código assume, o que garante e o que deixa em aberto na
fronteira de confiança GUI ⇄ renderizador. Ele **não** classifica falhas, não propõe
correções e não declara vulnerabilidades. Onde uma premissa não tem nada que a estabeleça,
está escrito `nothing found`.

Convenção de citação: `caminho/arquivo.rs:Lx` ou `Lx-Ly`. FATO = lido no código;
INFERÊNCIA = derivado de fato; HIPÓTESE = em aberto; DESCONHECIDO = não estabelecido.

## 1. Fronteira e mapa de confiança

```
usuário ──arquivo──▶ GUI (cps, GTK4)                      processo confiável p/ o SO
                        │  abre o PDF (fd), nunca envia o caminho
                        │  socketpair SEQPACKET, fd 3 no filho
                        ▼
                    CWorker thread ──1 pedido por vez──▶ renderizador (cps-render)
                        ▲                                   poppler + cairo
                        │  Resposta + memfd selado          Landlock/seccomp/rlimits
                        └──────────────────────────────────┘
```

- A GUI é dona do descritor do PDF e o entrega por `SCM_RIGHTS` no pedido `Abrir`
  (`crates/gui/src/main.rs:L510-L511`, `L538`). O caminho do PDF não cruza o socket
  (`crates/gui/src/main.rs:L3-L4`, `L2304-L2305`).
- Pixels e texto não viajam no socket: viajam em `memfd` selado, com o fd anexado à
  mensagem (`crates/protocolo/src/lib.rs:L17`, `crates/transporte/src/lib.rs:L162-L271`).
- O renderizador é tratado como não confiável pela GUI: toda resposta passa por
  decodificação com limites (`crates/protocolo/src/lib.rs:L465-L470`) e todo `memfd` passa
  por conferência de selos e tamanho real antes de mapear
  (`crates/gui/src/validacao.rs:L55-L76`, `L25-L36`).
- O renderizador se confina antes de receber o PDF (`crates/render/src/servidor.rs:L116-L124`,
  `crates/confinamento/src/lib.rs:L466-L475`). O fd do PDF chega **depois** do confinamento,
  por `SCM_RIGHTS`; Landlock não revalida esse fd porque ele não é aberto pelo processo.

## 2. Regras que atravessam funções

**R1 — Um pedido em voo por socket, resposta em ordem.** A GUI usa um worker de thread
única que envia e espera a resposta antes do próximo comando
(`crates/gui/src/main.rs:L416-L492`, `L383-L407`). O renderizador lê, processa e responde
em laço serial (`crates/render/src/servidor.rs:L128-L451`). Nada no protocolo carrega mais
de um pedido por quadro; não há pipelining nem cancelamento.

**R2 — O quadro é a unidade de verdade.** Cabeçalho fixo de 12 bytes, corpo ≤ 64 KiB,
tamanho declarado tem de ser exatamente o real (`crates/protocolo/src/lib.rs:L15-L18`,
`L236-L262`). Os dois lados usam buffer de exatamente `12 + MAX_MENSAGEM`
(`crates/gui/src/main.rs:L392`, `crates/render/src/servidor.rs:L126`). Mensagem maior é
truncada pelo kernel e vira erro fatal via `MSG_TRUNC`
(`crates/transporte/src/lib.rs:L137-L142`).

**R3 — Limite aplicado no produtor e reconferido no consumidor para campos numéricos, mas
não para a correlação pedido↔resposta.** `codificar_resposta` valida antes de serializar
(`crates/protocolo/src/lib.rs:L459-L463`) e `decodificar_resposta` valida de novo
(`L465-L470`). A GUI confere adicionalmente o `memfd` contra `fstat`
(`crates/gui/src/validacao.rs:L55-L76`, `L25-L36`). O que a GUI **não** confere é que a
resposta é do tipo e da página pedidos: `trocar` compara apenas `id`
(`crates/gui/src/main.rs:L399-L401`).

**R4 — Coordenadas do protocolo são pontos e têm teto de 16384, inclusive para retângulos
de resposta.** `coordenada_valida` usa `MAX_LADO_PX` (`crates/protocolo/src/lib.rs:L271-L282`);
`SelecionarTexto` e `Achados` passam por ele (`L324-L338`, `L435-L439`). O renderizador
recorta retângulos de busca ao tamanho da página em pontos, que pode exceder 16384
(`crates/render/src/servidor.rs:L432-L436`).

**R5 — Posse de fd é transferida, não emprestada.** GUI entrega o fd do PDF e o renderizador
o repassa ao poppler (`crates/render/src/servidor.rs:L146-L149`); o renderizador entrega
`memfd` selado e a GUI o transforma em `File`/`Memfd` (`crates/gui/src/main.rs:L604-L625`,
`L627-L646`). O socket em si não carrega pixels.

**R6 — Confinamento antes do primeiro byte do PDF, falha fechada.** `servir` chama
`confinamento::aplicar()` e, em erro, retorna sem abrir nada
(`crates/render/src/servidor.rs:L116-L124`); o `main` do renderizador sai com código 1
(`crates/render/src/main.rs:L193-L198`).

**R7 — Ordem do confinamento: higiene → Landlock → seccomp.** `close_range(4..)`,
`chdir("/")`, variáveis/prctl, rlimits, regras Landlock, `NO_NEW_PRIVS`,
`LANDLOCK_RESTRICT_SELF`, depois o filtro BPF
(`crates/confinamento/src/lib.rs:L296-L334`, `L366-L441`, `L443-L475`).

**R8 — Um erro de transporte/protocolo mata o renderizador para a GUI; um `Resposta::Erro`
não.** `tratar` marca `vivo=false` e mata o filho em qualquer `Err`
(`crates/gui/src/main.rs:L1147-L1162`). `Resposta::Erro { codigo }` apenas mostra status
(`L1373-L1378`) e não limpa contabilidade pendente.

**R9 — Ids são globais por janela e crescentes, mas a correlação é só por id.** `novo_id`
incrementa `proximo_id` (`crates/gui/src/main.rs:L675-L679`, `L1930`); o handshake usa id 1
fixo antes de o worker existir (`L538`). A GUI remove o id de `ids_tamanho`, `tile_ids` ou
`miniatura_ids` ao tratar a resposta (`L1175`, `L1209`, `L1360`).

**R10 — Geração separa documentos e buscas.** `abrir` incrementa `geracao` a cada documento
bem-sucedido (`crates/gui/src/main.rs:L1474-L1475`); `escutar` abandona o laço quando a
geração muda (`L648-L657`). Busca usa `geracao_busca_ui` e descarta `Achados` antigos
(`L1292-L1296`).

**R11 — Mapeamento de bitmap é somente leitura e só depois dos selos.** A GUI mapeia com
`PROT_READ` (`crates/transporte/src/lib.rs:L231-L251`) e exige os quatro selos
(`L162`, `L317-L327`). O caminho de escrita (`as_mut`) entra em pânico em mapeamento de
leitura (`L310-L313`).

**R12 — Erro do renderizador é código curto, sem texto do PDF.** `Resposta::Erro { codigo }`
(`crates/protocolo/src/lib.rs:L183-L185`); os códigos são constantes do servidor
(`crates/render/src/servidor.rs:L17-L21`). A GUI só exibe o número
(`crates/gui/src/main.rs:L1376-L1377`).

## 3. Quem alcança o quê

| Capacidade | GUI | Renderizador |
|---|---|---|
| Ler o PDF | sim, abriu o arquivo | sim, pelo fd recebido |
| Caminho do PDF | sim | não (nunca enviado) |
| Sistema de arquivos | sim (usuário) | só leitura de fontes via Landlock (`crates/confinamento/src/lib.rs:L398-L420`) |
| Rede/socket novo | sim | não: `socket/connect/socketpair` matam (`crates/confinamento/src/lib.rs:L117-L123`) |
| `exec` | sim | não: `execve/execveat` matam (`L126`, `L142`) |
| Escrever bitmap | não (só lê memfd) | sim, no memfd antes de selar (`crates/render/src/servidor.rs:L53-L73`) |
| Área de transferência | sim, com texto higienizado (`crates/gui/src/validacao.rs:L40-L50`) | não |
| Sinais ao filho | sim (`Documento::drop`, `tratar`) | não |

O renderizador pode, em tese, enviar qualquer sequência de bytes e qualquer fd pelo socket.
A GUI só aceita o que passa por: quadro válido → `Resposta` conhecida → limites de campos →
`fstat` + selos do memfd → UTF-8/higienização (texto). O que ela não reconhece como
`Resposta` conhecida derruba o renderizador (R8).

## 4. Onde estão as partes complexas

1. **`tratar`** (`crates/gui/src/main.rs:L1147-L1381`): ~230 linhas de contabilidade por
   variante, com cinco mapas/células (`tempos`, `ids_tamanho`, `tile_ids`,
   `miniatura_ids`, `tiles_pendentes`) e regras de descarte diferentes por tipo.
2. **`servir`** (`crates/render/src/servidor.rs:L116-L452`): oito braços de pedido, cada um
   com clamps e códigos de erro próprios; qualquer erro de serialização/enviar propaga com
   `?` e encerra o laço inteiro.
3. **Landlock** (`crates/confinamento/src/lib.rs:L366-L441`): ABI mínima 4, máscara de 17
   bits, `scoped` só em ABI ≥ 6, `sizeof(RulesetAttr)` fixo, regras por diretório com
   `NotFound` ignorado.
4. **Filtro BPF** (`crates/confinamento/src/lib.rs:L248-L294`): offsets crus de
   `seccomp_data` (arch=4, nr=0, args=16..), saltos `jt/jf` contados à mão, três filtros de
   argumento (`mmap`, `mprotect`, `clone`) e `clone3→ENOSYS`.
5. **Handshake e ciclo de vida** (`crates/gui/src/main.rs:L494-L581`, `L94-L100`): `pre_exec`
   com `dup2` para 3, handshake síncrono com timeout de 10 s, thread worker, `Drop` que
   envia `Encerrar`, mata e espera.

## 5. Respostas às perguntas do dossiê

### Q1. O que o renderizador pode enviar e o que a GUI valida?

Pode enviar `Aberto`, `Pagina`, `Miniatura`, `Tamanho`, `Tile`, `TextoSelecionado`,
`Achados` e `Erro`, cada um com no máximo um fd anexado
(`crates/protocolo/src/lib.rs:L134-L185`; anexo único em
`crates/transporte/src/lib.rs:L74-L90`). A GUI valida, nesta ordem:

1. **Enquadramento**: cabeçalho, versão 1, tipo resposta, tamanho declarado = real e
   ≤ 64 KiB (`crates/protocolo/src/lib.rs:L236-L262`). Buffer maior que o esperado é
   rejeitado por `MSG_TRUNC` (`crates/transporte/src/lib.rs:L137-L142`).
2. **Campos**: página < 100 000; dimensões 1..=16384; `stride == largura*4`;
   `stride*altura ≤ 256 MiB`; `Aberto.paginas` 1..=100 000 e anexos ≤ 10 000; texto ≤ 4 MiB;
   até 256 retângulos, `total ≥ len(retangulos)`, retângulos finitos, não negativos, ≤ 16384
   e ordenados (`crates/protocolo/src/lib.rs:L352-L444`).
3. **Memfd**: `fstat` real, `tamanho == stride*altura` e `≤ 256 MiB`, quatro selos
   (`crates/gui/src/validacao.rs:L55-L76`); texto: `declarado != 0`, `≤ 4 MiB`,
   `real == declarado`, selos (`L25-L36`); UTF-8 e remoção de controles/bidi
   (`L40-L50`). Só então mapeia `PROT_READ` (`crates/gui/src/main.rs:L621-L624`).
4. **Desenho**: o bitmap é copiado para `Vec` e vira `MemoryTexture` B8g8r8a8 pré-multiplicado
   (`crates/gui/src/main.rs:L604-L625`, `L588-L602`).

Não valida: que a variante corresponda ao pedido (só o `id` é comparado,
`crates/gui/src/main.rs:L399-L401`); que `Tile.pagina/x/y/pagina_largura/pagina_altura`
batam com o pedido (o handler ignora esses campos, `L1196-L1201`); que
`Miniatura.pagina` bata com o índice (`L1348-L1372` cita `pagina` só na telemetria);
que o fd é de fato um `memfd` (usa-se `F_GET_SEALS`, `crates/transporte/src/lib.rs:L317-L324`);
que fds `SCM_RIGHTS` extras foram fechados (só o primeiro é lido, `L146-L157`, e
`MSG_CTRUNC` não é inspecionado); e `Resposta::Pagina` é ignorada por completo
(`crates/gui/src/main.rs:L1347`).

### Q2. O que o renderizador assume sobre o fd e sobre o ambiente?

- **fd 3 é o socket.** Contrato do pai (`crates/gui/src/main.rs:L517-L532`), comentado no
  filho (`crates/render/src/servidor.rs:L3-L4`, `L124`). `servir` aceita qualquer número
  vindo de `--socket` (`crates/render/src/main.rs:L43-L52`) e o adota com `from_raw_fd`
  sem verificar tipo nem que é < 4. `close_range(4, MAX)` pressupõe que o socket esteja
  abaixo de 4 (`crates/confinamento/src/lib.rs:L299`). Nada verifica isso em runtime:
  `nothing found`.
- **O fd do PDF chega depois do confinamento, por `SCM_RIGHTS`** e é repassado ao poppler
  (`crates/render/src/servidor.rs:L141-L166`). Landlock não valida fds herdados/recebidos;
  a premissa é que o confinamento só precisa cobrir abertura por caminho.
- **Landlock ABI ≥ 4** (`crates/confinamento/src/lib.rs:L376-L378`); máscara `FS_TODOS`
  cobre bits 0..=16 (`L37`); `handled_access_net = 0b11` sem regras de rede nega rede
  (`L382`); `scoped` só é preenchido em ABI ≥ 6, mas o tamanho passado é sempre
  `sizeof(RulesetAttr)` (`L379-L392`). A aceitação desse tamanho em ABI 4/5 é
  DESCONHECIDA (ver questões abertas).
- **Diretórios de fonte existem** sob `/usr/share/fonts`, `/etc/fonts`,
  `/usr/share/fontconfig`, `/usr/share/poppler` e, se `HOME` existir, os dois de fontconfig
  (`crates/confinamento/src/lib.rs:L398-L408`). `NotFound` é ignorado
  (`L411-L419`): é possível terminar com `regras_leitura == 0` e nenhuma checagem exige um
  mínimo. Quem garante que o render ainda funciona sem regras: `nothing found`.
- **A allowlist cobre tudo que poppler/cairo/fontconfig chamam.** É uma lista fixa
  (`crates/confinamento/src/lib.rs:L55-L114`); syscall não listada recebe `EPERM`
  (`L292`), lista de morte mata (`L117-L157`, `L255-L258`). Completude para PDF arbitrário:
  `nothing found` (radar R-02/R-13).
- **Não há threads na hora do seccomp.** O comentário afirma isso
  (`crates/confinamento/src/lib.rs:L449-L450`); `TSYNC` é usado de todo modo (`L451-L458`).
  Nada verifica a ausência de threads: `nothing found`.
- **`prctl(SET_DUMPABLE=0)` e `prctl(PDEATHSIG=SIGKILL)` funcionam.** Os retornos são
  ignorados (`crates/confinamento/src/lib.rs:L309-L313`); em falha, o processo segue sem
  essas proteções — direção fail-open para essas duas premissas.
- **Rlimits aplicados** (`L316-L332`); o retorno de `setrlimit` é checado, mas os valores
  efetivos nunca são lidos de volta. Quem garante que o limite vale: só a chamada.
- **`clone3` retorna `ENOSYS` e a libc cai para `clone`** (`L260-L262`). Se uma biblioteca
  não fizer fallback, criação de thread falha; nada testa esse caminho em runtime.
- **`from_fd` assume a posse do fd**, inclusive em erro (`crates/render/src/servidor.rs:L146-L149`).
  Se o poppler não fechar em falha, o fd vaza; comportamento do poppler é
  DESCONHECIDO (`nothing found`).

### Q3. Ciclo de vida: onde um comando/resposta pode ficar órfão?

Estados: **handshake** (síncrono na thread da GUI), **vivo** (worker), **morto**
(`vivo=false` após erro), **substituído** (novo documento), **dropado**.

- **Handshake**: a GUI mantém a ponta `render` dentro do `Command` até `drop(comando)`
  (`crates/gui/src/main.rs:L525-L536`), que acontece **antes** do `trocar` do handshake
  (`L538`). A partir daí só o filho tem a outra ponta, então morte do filho aparece como EOF
  (`trocar`, `L395`). O timeout de 10 s (`L27`, `L513`) cobre um filho vivo e mudo; a GUI fica
  bloqueada nesse intervalo.
- **Ordem/ids**: estritamente 1 pedido → 1 resposta, na ordem. Uma resposta extra ou
  não solicitada é consumida como resposta do pedido seguinte e falha o teste de `id`
  (`crates/gui/src/main.rs:L396-L401`), matando o renderizador via `tratar` (R8). Não há
  ressincronização.
- **Resposta tardia de seleção**: descartada se `id != id_selecao`
  (`crates/gui/src/main.rs:L1246-L1250`).
- **Resposta tardia de busca**: descartada por geração (`L1292-L1296`).
- **Resposta tardia de tile após zoom**: `definir_escala` limpa `tile_ids` e
  `tiles_pendentes` (`L1572-L1574`); o id não é encontrado e a resposta é descartada
  (`L1209-L1216`). O decremento usa `saturating_sub` (`L1210-L1211`), então não underflow.
- **`Resposta::Erro`**: não decrementa `tiles_pendentes`, não remove `slot.pedidos`, não
  remove `ids_tamanho` nem `miniaturas_pedidas` (`crates/gui/src/main.rs:L1373-L1378`).
  Consequência observável: o pedido correspondente não é reenviado; após 32 erros de tile,
  `MAX_TILES_PENDENTES` (`L35`, `L1109-L1111`) bloqueia novos tiles; `garantir_tamanho`
  vê o id ainda no mapa e não repete (`L1048-L1050`); a miniatura nunca é repedida
  (`L1427-L1429`). O contador de spinner considera `tiles_pendentes`/`ids_tamanho`
  (`L1606-L1609`).
- **Erro fatal**: `vivo=false`, filho morto (`L1153-L1160`), mas `doc` continua `Some` e os
  controles seguem habilitados por `tem_doc` (`L1612-L1624`). Novos pedidos são barrados
  pelos guardas de `vivo` (`L834`, `L1036`, `L1067`, `L935`, `L1428`).
- **Substituição**: `abrir` troca `doc` (`L1476`), o `Documento` antigo cai no `Drop`
  (`L94-L100`), que envia `Encerrar`, mata e espera o filho. O worker antigo pode estar
  bloqueado em `recv`; o kill produz EOF e ele tenta enviar ao canal antigo, cujo receptor
  é descartado quando a geração muda (`L648-L657`), então `send_blocking` falha e a thread
  sai (`L480-L489`).
- **Drop sem ack**: `Encerrar` é best-effort; não há espera por resposta de encerramento.

Premissas de erro: a GUI não sabe **qual** pedido falhou quando recebe `Resposta::Erro`
(só o código, `crates/protocolo/src/lib.rs:L183-L185`); assume que o renderizador sempre
responde ao id atual e que não envia espontaneamente. Nada estabelece nenhuma das duas:
`nothing found`.

### Q4. Premissas do confinamento sem verificação em runtime; fail-closed vs fail-open

Sem verificação posterior:

- **Landlock efetivo**: `aplicar()` devolve `Relatorio`, mas `servir` só olha o `Err` e
  descarta ABI/regras/instruções (`crates/render/src/servidor.rs:L119-L121`,
  `crates/confinamento/src/lib.rs:L466-L475`). Não há sonda tentando abrir caminho proibido
  e exigindo `EACCES`. Premissa sem teste: `nothing found`.
- **Pelo menos uma regra de leitura**: `regras_leitura` pode ser 0 e nada exige mínimo
  (`crates/confinamento/src/lib.rs:L409-L420`). Fail-closed para o fs (nega tudo), mas o
  render pode degradar em silêncio (erro_patterns EP-CPS-03).
- **Filtro BPF correto**: só o retorno de `seccomp()` é checado (`L451-L461`); os testes
  conferem a forma do programa, não o comportamento no kernel (`L481-L553`).
- **Arquitetura**: números de syscall e `AUDIT_ARCH_X86_64` são fixos
  (`crates/confinamento/src/lib.rs:L14-L22`, `L48`). Em outra arch, o primeiro teste mata o
  processo (`L250-L252`) — fail-closed, mas quebra portabilidade.
- **ABI 4/5 versus tamanho do `RulesetAttr`**: o struct tem três `u64` e o tamanho é sempre
  24 bytes (`L159-L164`, `L386-L392`); apenas `scoped` é condicionado a ABI ≥ 6
  (`L379`). Se o kernel 6.7–6.11 rejeitar o campo desconhecido, o confinamento falha e o
  renderizador não sobe. Comportamento exato: DESCONHECIDO.
- **Rlimits efetivos**: aplicados (`L323-L332`), nunca relidos; `getrlimit` está na
  allowlist (`L80`) e não é usado.
- **Sem dump/core/parentesco**: `PR_SET_DUMPABLE` e `PR_SET_PDEATHSIG` têm retorno ignorado
  (`L309-L313`) e `setenv` idem. Em falha, o processo continua — **fail-open** para
  dumpability e morte com o pai. A corrida clássica (pai morre antes do `prctl`) também não
  é tratada: `nothing found`.
- **`close_range`**: falha é fatal (`L299-L302`) — fail-closed. Mas se o socket não estiver
  em fd 3, ele é fechado e o renderizador perde o protocolo; nada detecta antes.
- **seccomp matar versus negar**: syscalls da lista de morte usam `RET_KILL_PROCESS`
  (`L255-L258`); as demais não permitidas usam `EPERM` (`L292`). A escolha é por lista, não
  por análise de argumento, exceto `mmap`/`mprotect`/`clone` (`L264-L286`).

Direções: falha de higiene/Landlock/seccomp ⇒ renderizador não sobe (fail-closed,
`crates/render/src/servidor.rs:L119-L121`, `crates/render/src/main.rs:L193-L198`).
Falha de `prctl` de dumpability/parentesco ⇒ segue rodando (fail-open). Falha de syscall
não permitida durante o parse ⇒ `EPERM` para a biblioteca, que pode degradar ou abortar a
operação, não necessariamente o processo.

### Q5. Quais limites valem no consumidor e quais só no produtor?

| Limite | Produtor (quem envia) | Consumidor (quem recebe) | Observação |
|---|---|---|---|
| `MAX_MENSAGEM` 64 KiB | `quadro` (`protocolo:L220-L223`) | `corpo` (`protocolo:L258-L260`) | buffers exatos nos dois lados (`gui:L392`, `servidor:L126`) |
| `MAX_TEXTO` 64 KiB (senha) | GUI ao codificar | renderizador ao decodificar | `MAX_TEXTO == MAX_MENSAGEM`; texto máximo pode não caber no quadro por overhead (radar R-07) |
| `MAX_PAGINAS` 100 000 | ambos | ambos | `Aberto.paginas` também 1..=100 000 |
| `MAX_ANEXOS` 10 000 | renderizador | GUI | só resposta |
| `MAX_LADO_PX` 16 384 | ambos | ambos | teto de lado, não de área |
| `MAX_BITMAP_BYTES` 256 MiB | renderizador (`geometria`) + protocolo | protocolo + `fstat` real (`validacao:L68-L70`) | consumidor é mais estrito: exige tamanho real |
| `MAX_ESCALA` 64 | GUI no pedido | renderizador no pedido | resposta não carrega escala; GUI limita a 0,25–8 (`gui:L1554`) |
| `MAX_MINIATURA_PX` 1024 | GUI no pedido | renderizador no pedido | **resposta** só é limitada por `MAX_LADO_PX` (`protocolo:L387-L389`): GUI aceita miniatura até 16384 de lado |
| `MAX_TILE_PX` 1024 | GUI no pedido | renderizador no pedido | **resposta** `Tile` também só é limitada por `MAX_LADO_PX`; a GUI não reimpõe 1024 |
| `MAX_TERMO_BUSCA` 256 | GUI (`gui:L929`) | renderizador | ambos |
| `MAX_ACHADOS_PAGINA` 256 | renderizador trunca (`servidor:L429`) | protocolo valida (`protocolo:L429-L434`) | `total` pode ser maior que a lista |
| `MAX_TEXTO_SELECIONADO_BYTES` 4 MiB | renderizador corta em fronteira UTF-8 (`servidor:L379-L380`) | protocolo + `fstat` (`validacao:L26-L31`) | declarado e real têm de bater |

Limites só da GUI, fora do protocolo: PDF ≤ 512 MiB (`gui:L28`, `L506`), 2 000 slots e
2 000 miniaturas (`L29-L30`, `L706`, `L1395`), cache de 192 MiB (`L32`, `L135-L139`),
32 tiles pendentes (`L35`, `L1109-L1111`). Limites só do renderizador: rlimits
(`confinamento:L316-L322`).

Interação produtor/consumidor: a validação de `Achados` exige cada coordenada ≤ 16384
*em pontos* (`protocolo:L271-L282`, `L435-L439`), mas o renderizador recorta ao tamanho da
página, que pode ser maior (`servidor:L432-L436`). Nesse caso `codificar_resposta` falha,
`responder` propaga o erro com `?` e `servir` encerra o laço inteiro
(`servidor:L438-L447`, `L116-L452`). O consumidor nunca vê a mensagem; o renderizador morre.

## 6. Premissas marcadas `nothing found`

- O fd recebido em `servir` é um socket e está em 3 (`servidor:L124`; `gui:L517-L532`).
- O binário `cps-render` encontrado é o esperado — só `is_file`, sem hash
  (`gui:L361-L376`; radar R-10).
- O `memfd` recebido é de fato `memfd` e não outro arquivo selável
  (`transporte:L317-L324`).
- Fds `SCM_RIGHTS` extras são fechados; `MSG_CTRUNC` é tratado
  (`transporte:L137`, `L146-L157`).
- A resposta corresponde ao tipo/página pedidos, além do `id`
  (`gui:L399-L401`, `L1196-L1238`).
- `Resposta::Erro` limpa a contabilidade do pedido que falhou (`gui:L1373-L1378`).
- O poppler fecha o fd quando `from_fd` falha (`servidor:L146-L166`).
- Ao menos uma regra Landlock foi aplicada e o fs ficou restrito de fato
  (`confinamento:L409-L420`; `servidor:L119-L121`).
- Não há threads quando o seccomp é instalado (`confinamento:L449-L450`).
- `prctl(SET_DUMPABLE/PDEATHSIG)` e `setenv` funcionaram (`confinamento:L309-L313`).
- `clone3→ENOSYS` faz toda biblioteca cair para `clone` (`confinamento:L260-L262`).
- Páginas com mais de 16384 pt não geram retângulos fora do teto de resposta
  (`servidor:L432-L436` vs `protocolo:L271-L282`).
- A GUI mantém coordenadas de seleção ≤ 16384 pt para páginas grandes: o cálculo é
  pixel/escala, sem clamp (`gui:L765-L800`, `L833-L855`); o protocolo rejeita no produtor
  (`protocolo:L324-L338`), e a falha de codificação no worker vira erro fatal
  (`gui:L389-L390`, `L479`, `L1148-L1161`).
- `Aberto.paginas` reflete o documento real quando `n_pages() <= 0`: o servidor força 1
  (`servidor:L150`) e a GUI confia (`gui:L538-L580`).

## 7. Questões abertas

1. **ABI Landlock 4/5**: o kernel aceita `RulesetAttr` de 24 bytes com `scoped` apenas em
   ABI ≥ 6? Se rejeitar com `E2BIG`, o renderizador não sobe nesses kernels, sem fallback.
   Precisa de teste em kernel 6.7–6.11 ou leitura da validação de tamanho no kernel.
2. **Landlock sem regras**: `HOME` ausente e diretórios de fonte ausentes produzem
   `regras_leitura == 0`. O render falha, degrada ou funciona só com fontes embutidas?
   Precisa de sonda pós-confinamento (abrir caminho proibido e exigir `EACCES`).
3. **FDs extras/`MSG_CTRUNC`**: o que acontece com o segundo fd de um `cmsg` que cabe nos
   64 bytes de controle? Fica aberto no processo da GUI? Precisa de teste com
   `sendmsg` de dois fds.
4. **Erro por pedido**: como a GUI deveria correlacionar `Resposta::Erro` ao pedido, se o
   protocolo só carrega `codigo`? Hoje o estado de `tiles_pendentes`/`pedidos` não é
   revertido.
5. **Tamanho de resposta vs tipo de pedido**: `Miniatura`/`Tile` podem chegar com até
   16384 de lado. O limite de 1024 é só do pedido. Qual é o custo de cópia e de textura
   nesse caso, e o cache de 192 MiB se comporta (ele mantém ao menos um item,
   `gui:L135-L139`)?
6. **Página > 16384 pt**: busca e seleção. A busca pode derrubar o servidor ao serializar
   retângulos; a seleção pode derrubar o renderizador porque o pedido não codifica. Qual é
   o comportamento esperado?
7. **`n_pages() <= 0`**: o servidor anuncia 1 página, mas qualquer `Tamanho/Renderizar`
   falha com `ERRO_PAGINA`. A GUI mostra documento aberto e não renderiza; é intencional?
8. **Ordem de `dup2` e `CLOEXEC`**: se a ponta do renderizador já estiver no fd 3,
   `dup2(3,3)` é no-op e o `CLOEXEC` original pode fechar o socket no `exec`. O arranjo
   atual (PDF aberto antes, socket em 4/5) evita o caso, mas nada o garante.
9. **Timeout do lado renderizador**: só a GUI define `SO_RCVTIMEO` (`gui:L513`); o
   renderizador bloqueia para sempre em `receber` se a GUI ficar muda sem fechar. Quem
   encerra? `PDEATHSIG` cobre morte do pai, não GUI viva e travada.
10. **`Relatorio` descartado**: ABI/regras/instruções não são registrados nem comparados
    com o esperado. Não há como saber, em produção, qual política foi aplicada.

## 8. Índice de funções

Protocolo:
[`Cabecalho::de_bytes`](functions/protocolo_lib__Cabecalho_de_bytes.md) ·
[`corpo`](functions/protocolo_lib__corpo.md) ·
[`validar_pedido`](functions/protocolo_lib__validar_pedido.md) ·
[`validar_resposta`](functions/protocolo_lib__validar_resposta.md) ·
[`codificar_pedido`](functions/protocolo_lib__codificar_pedido.md) ·
[`decodificar_resposta`](functions/protocolo_lib__decodificar_resposta.md)

Transporte:
[`par`](functions/transporte_lib__par.md) ·
[`definir_timeout_leitura`](functions/transporte_lib__definir_timeout_leitura.md) ·
[`enviar`](functions/transporte_lib__enviar.md) ·
[`receber`](functions/transporte_lib__receber.md) ·
[`Memfd::criar`](functions/transporte_lib__Memfd_criar.md) ·
[`Memfd::selar`](functions/transporte_lib__Memfd_selar.md) ·
[`Memfd::mapear_para_leitura`](functions/transporte_lib__Memfd_mapear_para_leitura.md) ·
[`selos_esperados`](functions/transporte_lib__selos_esperados.md)

Confinamento:
[`aplicar`](functions/confinamento_lib__aplicar.md) ·
[`higiene`](functions/confinamento_lib__higiene.md) ·
[`landlock`](functions/confinamento_lib__landlock.md) ·
[`seccomp`](functions/confinamento_lib__seccomp.md) ·
[`programa`](functions/confinamento_lib__programa.md)

Renderizador:
[`dimensoes`](functions/render_geometria__dimensoes.md) ·
[`responder`](functions/render_servidor__responder.md) ·
[`bitmap`](functions/render_servidor__bitmap.md) ·
[`bitmap_tile`](functions/render_servidor__bitmap_tile.md) ·
[`memfd_texto`](functions/render_servidor__memfd_texto.md) ·
[`servir`](functions/render_servidor__servir.md)

GUI:
[`Documento::drop`](functions/gui_main__Documento_drop.md) ·
[`iniciar`](functions/gui_main__iniciar.md) ·
[`iniciar_worker`](functions/gui_main__iniciar_worker.md) ·
[`trocar`](functions/gui_main__trocar.md) ·
[`escutar`](functions/gui_main__escutar.md) ·
[`textura_memoria`](functions/gui_main__textura_memoria.md) ·
[`ler_bitmap`](functions/gui_main__ler_bitmap.md) ·
[`ler_texto_selado`](functions/gui_main__ler_texto_selado.md) ·
[`tratar`](functions/gui_main__tratar.md) ·
[`pedir_tiles`](functions/gui_main__pedir_tiles.md) ·
[`garantir_tamanho`](functions/gui_main__garantir_tamanho.md) ·
[`pedir_selecao_texto`](functions/gui_main__pedir_selecao_texto.md) ·
[`iniciar_busca`](functions/gui_main__iniciar_busca.md) ·
[`abrir`](functions/gui_main__abrir.md)

Validação da GUI:
[`validar_bitmap`](functions/gui_validacao__validar_bitmap.md) ·
[`validar_texto_memfd`](functions/gui_validacao__validar_texto_memfd.md) ·
[`higienizar_texto_copiado`](functions/gui_validacao__higienizar_texto_copiado.md)
