# Plano — voz própria no Linux (camada 2), com idiomas baixados à parte

Estado: **fases 0 a 3 concluídas** (seções 2.1, 6.1, 6.2 e 6.3); fases 4 e 5 não implementadas. Escrito em
2026-12-19, depois da camada 1 (speech-dispatcher, commit `8156734`). Medições feitas num
Ubuntu 24.04 (kernel 6.18, GTK 4.14.5), primeiro com o espeak-ng 1.51 da distribuição e depois
com o 1.52.0 compilado por `scripts/voz/construir-espeak.sh`. Para repetir:
`scripts/voz/fase0/medir.sh`.

## 1. Para que serve a camada 2 (e para que não serve)

Ordem de tentativa no Linux, depois deste plano:

1. **Camada 1 — voz do sistema** (feita): speech-dispatcher pelo socket do usuário. Pulada
   quando a preferência "usar sempre a voz interna" está ligada (desligada por padrão).
2. **Camada 2 — voz própria** (este plano): um processo `cps-voz` confinado, com o motor
   espeak-ng embutido e os idiomas que o usuário instalou.
3. Nenhuma das duas: o rodapé diz o que falta e aponta o manual.

Ao conferir a premissa, as medições mudaram um pouco o que esperávamos:

- **Num sistema com apt/dnf/pacman, baixar idioma à parte não economiza nada.** O pacote
  `libespeak-ng1` do Ubuntu **depende** de `espeak-ng-data`, e esse pacote traz as 112 línguas
  (13 MB). Quem instala pela distribuição recebe todas de uma vez. Para esse usuário, o caminho
  certo continua sendo a camada 1 (`apt install speech-dispatcher-espeak-ng`).
- **Os idiomas à parte valem para quem não tem a voz do sistema e não pode ou não quer
  instalá-la**: o `.tar.gz` sem root, o Flatpak (o sandbox não vê o daemon sem permissão extra),
  máquinas travadas pela empresa, e quem prefere a leitura confinada à do daemon (ver 1.1).
- **O ganho de espaço é modesto.** Os dicionários dos 9 idiomas da interface somam ≈ 4,6 MB e o
  núcleo do motor ≈ 0,6 MB. Separar os idiomas reduz o pacote base em ~4 MB; o que pesa é russo
  (2,0 MB) e chinês (1,6 MB). O motivo forte para separar é outro: **o usuário só instala o
  código de análise (dicionário) da língua que usa**, e o pacote base fica pequeno e estável.

### 1.1 Por que ter uma voz própria se já há o speech-dispatcher

- **Segurança.** O daemon do speech-dispatcher e o módulo espeak-ng dele rodam **sem
  confinamento**, com todos os direitos do usuário. O texto lido vem do PDF, ou seja, de quem
  fez o PDF. O espeak-ng teve estouros de buffer explorados com texto: CVE-2023-49990 a 49994
  (corrigidos pelas distribuições em 2024). Na camada 2 o mesmo tipo de texto vai para um
  processo sem rede, sem `exec` e que só lê a pasta das vozes, como o renderizador.
- **Funciona onde o daemon não existe** (Flatpak, sistemas mínimos, sem root).
- **Previsível.** Não depende do módulo e das vozes que a distribuição configurou.

Preço: passamos a **manter um motor de voz**, isto é, acompanhar os CVEs do espeak-ng e lançar
versão quando sair correção. Isso entra no processo de lançamento (seção 7).

## 2. O que foi medido

| Medição | Resultado | Consequência |
|---|---|---|
| Licença | espeak-ng é GPL-3.0+, o projeto é GPL-3.0-or-later | Pode embutir e ligar estaticamente; o `cps-voz` publica a fonte junto. |
| Formato de saída | PCM s16le mono, 22 050 Hz (`espeak_ng_GetSampleRate`) | ≈ 44 KB por segundo de fala; teto de tamanho calculável. |
| Síntese síncrona pela API | `ENOUTPUT_MODE_SYNCHRONOUS` + callback funcionou em pt, en, es, ru, ar, cmn, hi, ja, ko | Não precisa da saída de áudio do motor. |
| **Rede, lib da distribuição** | `espeak_ng_InitializeOutput`, **mesmo no modo síncrono**, cria um memfd `pulseaudio` e faz `socket(AF_UNIX)` + `connect` ao PulseAudio (via libpcaudio) | Com o seccomp do projeto (`socket` → mata) o processo morreria. |
| Rede negada | Com `socket` devolvendo `EACCES` (injeção via strace), a síntese saiu igual (36 811 amostras) | O pcaudio falha sem derrubar o motor, mas o caminho é feio. |
| **Thread, lib da distribuição** | `espeak_ng_Initialize` cria uma thread (fila assíncrona) antes de qualquer configuração | Landlock vale para a thread que chama `restrict_self` e as que nascem depois; uma thread criada antes ficaria **fora** do Landlock. |
| Arquivos tocados (lib da distribuição) | `/dev/shm`, `/dev/urandom`, `/etc/machine-id`, `/etc/pulse/*`, `~/.config/pulse` (tudo do pcaudio/libpulse) e, do motor: `phontab`, `phonindex`, `phondata`, `intonations`, `<língua>_dict`, a árvore `lang/` e a árvore `voices/` (lista as 300+ variantes ao iniciar) | Sem o pcaudio, só sobra a pasta de dados, que é leitura. |
| Opções de compilação do 1.52.0 (conferidas no `CMakeLists.txt`/`cmake/config.cmake` da tag) | `USE_ASYNC`, `USE_LIBPCAUDIO`, `USE_MBROLA`, `USE_KLATT`, `USE_SPEECHPLAYER`, `USE_LIBSONIC`; `BUILD_SHARED_LIBS` é `OFF` por padrão | Dá para compilar **sem thread e sem áudio**, estático. |
| Tamanhos (1.51) | núcleo: phondata 551K, phontab 56K, phonindex 39K, intonations 2K, `lang/` 656K; dicionários: pt 68K, en 164K, es 48K, ru 2,0M, cmn 1,6M, ar 468K, hi 92K, ko 48K, ja 48K | Pacote base ≈ 0,8 MB com pt+en; o resto vira pacote de idioma. |

Conclusão das medições: **não usar a libespeak-ng da distribuição dentro do processo
confinado.** Ela traz o PulseAudio e uma thread que nascem antes do confinamento. Compilar o
motor nós mesmos, numa versão fixa, sem `async` e sem `pcaudio`, resolve as duas coisas e
ainda garante que dados e motor saem da mesma compilação (ver 4.1).

### 2.1 Resultados da fase 0 (motor 1.52.0 mínimo)

| Pergunta | Resultado medido | Efeito no plano |
|---|---|---|
| Rede, thread ou memfd em algum momento? | **Nenhum** `socket`, `connect`, `clone`, `clone3` ou `memfd_create` na execução inteira (strace `-f`) | o perfil seccomp do renderizador serve sem afrouxar nada |
| Dependências do binário | só `libc` e `libm` (sem libpulse, X11, dbus) | nada de terceiros carregado no processo confinado |
| Tamanho | `libespeak-ng.a` 622 KiB; programa de teste estático ≈ 450 KiB sem símbolos | o `cps-voz` fica abaixo de 1 MB |
| Velocidade | 1 KiB de texto em pt → 59 s de fala, sintetizados em **55 ms**; início do processo ≈ 4 ms | dá para sintetizar o trecho seguinte enquanto o atual toca, com folga |
| Syscalls durante a síntese (depois de iniciar) | só `write` e `munmap`; troca de idioma acrescenta `openat`, `read`, `fstat`, `newfstatat`, `close`, `mmap` | todas já permitidas pelo seccomp do renderizador |
| **Dentro do confinamento real** (protótipo Rust chamando `confinamento::aplicar()` depois de iniciar o motor) | sintetiza pt, troca para ru e volta para pt; `socket()` depois disso → **SIGSYS** (processo morto) | confirma o desenho da seção 3.1 |
| Pasta da voz fora do Landlock | o motor **não devolve erro**: imprime "Can't read dictionary file" e fala com fonemas errados | o perfil de voz precisa da pasta como regra de leitura (o perfil do renderizador só libera fontes), e o `cps-voz` deve conferir a voz carregada em vez de confiar no código de retorno |
| Dados entre versões | lib 1.52 com dados 1.51 e lib 1.51 com dados 1.52 **funcionam** os dois | corrige a premissa da 4.1 (ver lá) |
| Tamanho dos dicionários 1.52 (com as listas extras, padrão) | pt 75K, en 164K, es 48K, ar 467K, hi 90K, ko 46K, ja 47K, cmn 1,5M, **ru 8,1M**; sem as listas extras: ru 63K, cmn 71K | manter as extras (no russo a lista extra traz a tonicidade das palavras); o pacote ru fica com ~8 MB |
| CVE-2023-49990 a 49994 | os 5 vetores que o próprio espeak-ng guarda em `tests/crash_vectors` rodam sem travar no motor mínimo (sem ASan/valgrind) | a fase 5 repete com ASan |
| `GtkMediaFile` a partir de `GInputStream` | **aborta o processo inteiro** no GTK 4.14 (`gtkgstmediafile.c:290: code should not be reached`) | proibido usar `new_for_input_stream` (seção 3.4) |
| `GtkMediaFile` a partir de arquivo | tocou (PulseAudio nulo, 4,05 s, gravado com `parec`) | — |
| `GtkMediaFile` a partir de **memfd selado** via `/proc/self/fd/N` | **tocou igual**, sem arquivo em disco | caminho escolhido para a seção 3.4 |
| Pacotes de que o áudio depende | `libgtk-4-media-gstreamer` (módulo do GTK) + `gstreamer1.0-plugins-good` (traz `wavparse`, `pulsesink`, `autodetect`) | os dois entram no `Recommends` do `.deb` |

Fica para depois: ouvir a qualidade do japonês (o espeak-ng lê bem kana; kanji é limitado) e do
chinês. A fase 0 só contou amostras.

## 3. Arquitetura

```
GUI (gtk, sem confinamento)                          cps-voz (confinado)
 ├─ escolhe camada: speechd? → camada 1               ├─ higiene + rlimits + PDEATHSIG
 ├─ camada 2: separa o texto em trechos ≤ 1 KiB        ├─ abre pasta da voz (O_PATH) e inicia o motor
 ├─ escolhe idioma do trecho (escrita Unicode)         ├─ Landlock: só leitura na pasta da voz
 ├─ envia {idioma, texto} ──── socketpair ──────────▶  ├─ seccomp: sem socket/exec/clone de processo
 │                                                     ├─ espeak_Synth síncrono, flags só UTF-8
 ◀──── memfd selado com PCM s16le 22050 + cabeçalho ── └─ devolve áudio ou erro
 ├─ confere cabeçalho, tamanho, teto
 └─ toca (GTK media) e já pede o trecho seguinte
```

### 3.1 Peças novas

- **Crate `crates/voz`** (biblioteca + binário `cps-voz`):
  - corpo inteiro sob `#![cfg(target_os = "linux")]`; em outro sistema compila vazio;
  - FFI escrita à mão para as ~8 funções usadas (`espeak_ng_InitializePath`,
    `espeak_ng_Initialize`, `espeak_ng_InitializeOutput`, `espeak_SetSynthCallback`,
    `espeak_ng_SetVoiceByName`, `espeak_Synth`, `espeak_ng_Synchronize`,
    `espeak_ng_Terminate`), cada `unsafe` com `// SAFETY:`, no estilo do resto do projeto;
    sem bindgen;
  - liga com `libespeak-ng.a` compilada por `scripts/voz/construir-espeak.sh` (clona a tag
    1.52.0 e recusa se ela não apontar para o commit fixado no script; opções da seção 2 todas
    `OFF`);
  - o binário só é construído com a feature `voz-propria`. Sem ela, `cargo build --workspace`
    continua igual ao de hoje, inclusive no CI que não tem cmake.
- **Protocolo próprio da voz** (módulo em `crates/voz`, não no `crates/protocolo`). Mensagens
  `Falar { idioma: u8, texto }` e `Audio { amostras }` / `Erro { codigo }`. O protocolo do
  renderizador não muda.
- **Confinamento**: reaproveita `crates/confinamento` com um **perfil de voz**:
  - Landlock: só a pasta da voz extraída (seção 4.3), leitura;
  - seccomp: a mesma lista de morte (`socket`, `connect`, `execve`…). Com o motor sem pcaudio,
    `socket` nunca é chamado, então pode continuar matando;
  - rlimits (fase 1): 512 MiB de memória, 120 s de CPU, 16 MiB por arquivo (o memfd do áudio
    tem no máximo 8 MiB), 32 descritores;
  - o motor só é iniciado **depois** do confinamento inteiro (higiene, Landlock e seccomp).
    A fase 1 mediu que todas as syscalls da inicialização já estão na lista do seccomp, então
    nem a leitura dos dados acontece fora do confinamento. O texto chega depois disso.
- **Na GUI** (`voz.rs`): o laço `servir` do Linux ganha a camada 2 como alternativa quando
  `Cliente::conectar()` falha. A camada 1 não muda.

### 3.2 Regras de segurança do texto

- Flags de síntese: **só** `espeakCHARS_UTF8` (+ `espeakENDPAUSE`). `espeakSSML` e
  `espeakPHONEMES` ficam desligadas, senão `<…>` e `[[…]]` do PDF virariam comandos para o
  motor.
- A GUI tira caracteres de controle (exceto quebra de linha), normaliza espaços e corta trechos
  em ≤ 1 KiB, preferindo fim de frase.
- O `cps-voz` confere de novo o UTF-8 e o tamanho; texto inválido gera `Erro`, sem sintetizar.

### 3.3 Regras do áudio que volta

- memfd selado (`F_SEAL_SHRINK|GROW|WRITE`), cabeçalho com taxa (tem de ser 22 050), canais
  (1), formato (s16le) e contagem de amostras, conferidos contra o tamanho real.
- Teto por trecho: 1 KiB de texto dá no máximo uns 70 s de fala ≈ 3 MB; teto de 8 MB, acima
  disso o trecho é descartado e o processo reiniciado.
- O processo morre ou demora mais que o prazo → a GUI mata, recria e avisa
  "a voz interna parou"; não tenta de novo o mesmo trecho em laço.

### 3.4 Tocar o áudio

Três caminhos avaliados:

| Caminho | Prós | Contras |
|---|---|---|
| **A. GTK media (`GtkMediaFile` com WAV em memória)** | nada novo no código além do GTK; respeita o volume do sistema | precisa do módulo `libgtk-4-media-gstreamer` (não instalado neste Ubuntu de teste); a partir de `GInputStream` **aborta o app**; a partir de memfd via `/proc/self/fd/N` toca (fase 0) |
| B. libpulse-simple / PipeWire direto na GUI | controle fino, baixa latência | dependência nova na GUI e código de áudio nosso |
| C. Processo `cps-som` separado | isola o áudio | mais um processo sem confinamento possível (precisa do socket do PulseAudio) |

**Decidido (2026-12-19): A**, com `Recommends: libgtk-4-media-gstreamer, gstreamer1.0-plugins-good`
no `.deb`. Como fica, medido na fase 0:

1. a GUI confere o PCM que veio do `cps-voz` (3.3) e escreve **ela mesma** o cabeçalho WAV de
   44 bytes + o PCM num memfd novo, selado;
2. toca com `GtkMediaFile::for_filename("/proc/self/fd/N")`. Nada vai para o disco;
3. **nunca** `for_input_stream`: no GTK 4.14 o módulo GStreamer aborta o processo;
4. módulo ausente → o `GtkMediaFile` informa erro, e a mensagem cita os dois pacotes.

B continua como reserva, caso uma versão futura do GTK quebre o caminho por arquivo.

### 3.5 Idioma de cada trecho

- Pela **escrita Unicode** do trecho: cirílico → ru; árabe → ar; devanágari → hi; hangul → ko;
  kana → ja; ideogramas sem kana → cmn (ou ja se a interface estiver em japonês).
- Escrita latina não separa pt, en e es. Usa o idioma da interface se for latino; senão pt.
- Menu "Idioma da leitura" (Automático / cada idioma instalado) para corrigir na mão.
- Idioma necessário não instalado → o rodapé diz "falta o idioma Русский para a voz interna —
  trecho pulado (veja o manual)" e a leitura pula para o próximo trecho legível.

## 4. Pacotes de idioma

### 4.1 Por que são presos à versão do motor

A primeira versão deste plano supunha que o motor recusaria dados de outra versão. **A fase 0
mostrou que não**: 1.51 e 1.52 aceitam os dados um do outro. Isso não muda a regra, só o
motivo. Um dicionário de outra versão pode carregar e falar errado sem aviso (o espeak-ng não
reporta erro de dados, ver 2.1). Assim, só se aceita o par conferido, e por isso:

- o pacote de idioma tem a versão no nome: `cps-voz-ru-1.52.0.cpsvoz`;
- o binário traz o **manifesto** (nome → SHA-384) só dos pacotes da versão dele;
- trocar a versão do motor exige publicar pacotes novos. O app avisa: "o idioma russo
  instalado é de outra versão da voz — baixe o novo".

### 4.2 Formato e verificação (hash antes de ler)

- Um arquivo por idioma, formato nosso e simples: assinatura mágica, versão, lista de
  `(nome, tamanho, bytes)`, com limites duros (≤ 16 entradas, ≤ 16 MB cada (o dicionário
  russo tem 8,1 MB), nomes só
  `[a-z0-9_/-]`, sem `..`, sem caminho absoluto).
- **A GUI calcula o SHA-384 do arquivo inteiro e só o abre se bater com o manifesto
  compilado.** Bytes não verificados nunca chegam ao leitor do formato, nem ao motor. Isso
  elimina a necessidade de um leitor de tar/zip exposto a arquivos baixados.
- Não há rede no app: o usuário baixa à mão (pedido explícito). O app continua sem código de
  rede, como hoje.

### 4.3 Onde ficam

- O usuário põe os `.cpsvoz` em `$XDG_DATA_HOME/CountPDFSimple/vozes/` (padrão
  `~/.local/share/CountPDFSimple/vozes/`; no Flatpak o XDG já aponta para
  `~/.var/app/<id>/data/`).
- Ao iniciar a voz, a GUI verifica cada pacote e extrai os válidos para
  `$XDG_CACHE_HOME/CountPDFSimple/vozes/<sha384>/` (arquivos 0444), junto com o núcleo
  embutido. O `cps-voz` recebe essa pasta. Inválidos são ignorados e listados em
  Leitura em voz alta › "Vozes…".
- **Limite honesto, para o manual:** o hash protege contra download errado, corrompido ou
  adulterado no caminho. Não protege contra um programa malicioso que já roda como o usuário.
  Esse programa já tem mais poder que o `cps-voz` confinado, então não ganha nada trocando a
  voz.

### 4.4 O que vai no pacote base e o que vai à parte

**Decidido (2026-12-19):** base com pt e en.

- **Base, em todo pacote Linux**: o motor + o núcleo de dados + **pt e en**. Medido no 1.52.0:
  `phondata` 542K + `phontab` 57K + `phonindex` 42K + `intonations` 2K + `lang/` 700K +
  pt 75K + en 164K ≈ 1,6 MB de dados, mais o `cps-voz` (< 1 MB). `voices/` (424K, variantes
  como "Alex" e "whisper") fica de fora.
- **À parte**: es, ru, zh (cmn), ja, ko, ar, hi; depois, sob pedido, qualquer uma das 112.
- Publicados no GitHub Releases do projeto, na mesma versão do app, com um `SHA384SUMS` ao lado
  (para quem quer conferir à mão; o app confere sozinho).

### 4.5 Instalar, do ponto de vista de quem usa

Dois jeitos, e o manual mostra os dois:

1. **Pelo app**: Leitura em voz alta › "Instalar idioma…" abre o seletor de arquivo (portal no
   Flatpak). O app confere e copia o arquivo para a pasta. Mensagem de sucesso com o nome do
   idioma.
2. **Pelo terminal**:
   ```bash
   mkdir -p ~/.local/share/CountPDFSimple/vozes
   ```
   ```bash
   mv ~/Downloads/cps-voz-ru-1.52.0.cpsvoz ~/.local/share/CountPDFSimple/vozes/
   ```

A janela Leitura em voz alta › "Vozes…" lista: camada em uso (sistema ou interna), idiomas instalados, inválidos
(com o motivo) e o endereço da página de downloads.

## 5. Garantias para o Windows

- `crates/voz` compila vazio fora do Linux, e a GUI só depende dele em
  `[target.'cfg(target_os = "linux")'.dependencies]`.
- `cps-voz` exige a feature `voz-propria`; os scripts do Windows (`scripts/windows/*`) não a
  ativam.
- `voz.rs`: o `mod sapi` do Windows não é tocado; a camada 2 entra só no `mod` Linux.
- Flatpak: a detecção de `/.flatpak-info` fica no `mod` Linux; nada disso existe no Windows.
- Frases novas entram nos 9 catálogos, como na camada 1 (o teste `catalogos_completos`
  exige). O Windows só ganha linhas de catálogo que nunca exibe.
- CI: o job Windows continua igual; o job Linux ganha uma etapa que compila o motor (com cache
  pelo commit fixado) e roda os testes da voz.

## 6. Fases e critério de aceite

| Fase | Entrega | Pronto quando |
|---|---|---|
| **0. Protótipo de medição — feita** | `scripts/voz/construir-espeak.sh` (tag 1.52.0 com o commit `4870adf…` fixado; o GitHub não serve o tarball neste ambiente, então o script clona e confere o commit); `scripts/voz/fase0/medir.sh` + `sintese.c` | todos os itens medidos; resultados na 2.1 |
| **1. `crates/voz` + `cps-voz` — feita** | FFI, perfil de confinamento, protocolo, memfd | testes: socket mata o `cps-voz`; leitura fora da pasta da voz negada; texto com `<speak>` e `[[a]]` lido literalmente; teto de áudio respeitado; sondas como as do renderizador |
| **2. Integração na GUI — feita** | fallback camada 1 → 2, idioma por escrita, menu "Idioma da leitura", mensagens | teste Xvfb + PulseAudio nulo (como na camada 1): lê, `Esc` para, fechar a janela para, sem speechd usa a camada 2 |
| **3. Pacotes de idioma — feita** | gerador de `.cpsvoz` + manifesto em `crates/voz/src/manifesto.rs`, "Instalar idioma…", extração no cache | pacote adulterado (1 byte) recusado; pacote de outra versão (hash fora do manifesto) recusado com a mensagem certa; os 9 idiomas leem uma frase |
| **4. Empacotamento e manual — feita** (falta a revisão de fora) | `.deb`/`.tar.gz`/Arch/Flatpak com o base; assets no Release; manual | `desktop-file-validate`, `empacotar.sh`, `funcional.sh` verdes; manual revisado por alguém de fora |
| 5. Endurecimento | fuzz do `cps-voz` com texto aleatório dentro do confinamento (o espeak-ng já tem `tests/fuzzing`); os vetores de CVE com ASan; vigilância de CVE do espeak-ng no checklist de release | 24 h de fuzz sem fuga do confinamento (travar ou morrer dentro dele é aceito e reiniciado) |

### 6.1 O que a fase 1 entregou

- `crates/confinamento`: `Perfil` com pastas de leitura e limites; `aplicar()` continua igual
  para o renderizador (`Perfil::renderizador()`), e `Perfil::voz(pasta)` libera só a pasta da
  voz, com 512 MiB de memória, 120 s de CPU e 16 MiB por arquivo.
- `crates/voz` (vazio fora do Linux):
  - `protocolo`: pedido `[0x56, 1, 1, idioma, tamanho, texto]`, resposta de 8 bytes; texto
    ≤ 1 KiB, sem caracteres de controle (exceto `\n` e `\t`), conferido nos dois lados;
  - `texto`: limpeza e divisão em trechos (pronto para a fase 2);
  - `audio`: a GUI confere os quatro selos, o tamanho e o teto (4 Mi amostras) e copia o PCM;
    o cabeçalho WAV é escrito pela GUI;
  - `cliente`: inicia o `cps-voz` com ambiente vazio, socket na posição 3 e prazo por resposta;
    resposta fora do protocolo mata o processo;
  - `motor` (feature `motor`): FFI de 9 funções, síntese síncrona com teto de amostras.
- `cps-voz` (feature `motor`): `--socket 3 --dados <pasta>` e `--sonda <caso>`.
- CI Linux: compila o motor e roda clippy e testes do `voz` com a feature.

Testes (24 no crate, 8 deles com o processo de verdade): os 9 idiomas falam; `<break
time="30s"/>` sai como texto (< 10 s de áudio); `[[h@'loU]]` é soletrado, não vira fonema;
pedido com caractere de controle ou idioma inexistente é recusado pelo próprio `cps-voz`, que
segue servindo; dicionário ausente → `IdiomaAusente`, sem derrubar; fechar o cliente encerra o
processo; sondas: `/etc/passwd` negado, gravar na pasta da voz e em `/tmp` negado, `socket` e
`exec` matam com SIGSYS.

Medido no caminho: dentro do confinamento o `setlocale(LC_CTYPE, "C.UTF-8")` do motor não lê
os arquivos de locale (Landlock), mas o glibc tem `C.UTF-8` embutido e o espeak-ng usa tabelas
Unicode próprias. Com e sem os arquivos de locale, o mesmo texto em 7 escritas gerou exatamente
o mesmo número de amostras.

### 6.2 O que a fase 2 entregou

- `crates/voz`: `escrita` (idioma do trecho pela escrita Unicode: qualquer kana → ja; senão a
  escrita majoritária; latina → idioma da interface se for pt/en/es, senão pt) e
  `texto::frases` (divisão em frases, para o idioma mudar no meio do texto).
- `crates/gui/src/voz_interna.rs` (só Linux): `Leitura` divide em frases, escolhe o idioma de
  cada uma e junta as vizinhas do mesmo idioma até 1 KiB; até 3 trechos sintetizados à frente;
  `Tocador` na thread principal toca cada WAV de um memfd selado por
  `GtkMediaFile` (`/proc/self/fd/N`); uma geração (contador atômico) descarta o que ficou de uma
  leitura parada. Pasta da voz procurada em `<target>/espeak-ng`, `<prefixo>/share/…`,
  `~/.local/share/…` e `/usr/local/share/…` (só a que tem `phontab`).
- `voz.rs`: a thread da voz tenta o speech-dispatcher e, sem ele, a voz interna; com "Usar
  sempre a voz interna" (ou no Flatpak) nem tenta o speech-dispatcher. O módulo do Windows não
  mudou.
- Menu → Leitura em voz alta: "Usar sempre a voz interna" (oculto no Flatpak) e "Idioma da voz
  interna" (Automático ou um dos 9). Preferências `voz_interna=sim|nao` e
  `idioma_leitura=auto|<código>`, só lidas e gravadas no Linux.
- Avisos traduzidos nos 9 idiomas: voz interna ausente, idioma que falta (trecho pulado, e o
  aviso fica no fim junto de "leitura concluída"), processo parado, áudio que não toca.

Teste ponta a ponta (Xvfb + PulseAudio com saída nula, áudio gravado com `parec`, PDF com
frases em pt, ru e en):

| Caso | Resultado |
|---|---|
| sem speech-dispatcher (socket órfão) | lê pela voz interna, ~23 s de áudio, "leitura concluída" |
| `Esc` no meio | áudio para em menos de 1 s, "leitura interrompida" |
| fechar a janela no meio | áudio para em menos de 1 s, nenhum `cps-voz` sobra |
| "Usar sempre a voz interna" com o speech-dispatcher rodando | nenhum `connect` a `speechd.sock`; `cps-voz` com ambiente de 1 variável (`PWD=/`) |
| idiomas enviados (strace do pedido) | frase 1 → pt, frase 2 → ru, frase 3 (inglês) → pt, pela regra da escrita latina |
| instalação em `<prefixo>/share/countpdfsimple/voz` sem `ru_dict` | russo pulado com aviso, o resto lido |
| padrão com o speech-dispatcher rodando | camada 1, `cps-voz` não é iniciado |
| menu | marca reflete a preferência; escolher English grava `idioma_leitura=en` |

Limite conhecido: a escrita latina não separa pt, en e es; texto em inglês com a interface em
português é lido com a voz pt até escolher English no menu. Detecção estatística de idioma fica
fora (mais código no processo da GUI, acerto ruim em frases curtas).

### 6.3 O que a fase 3 entregou

- `crates/voz`:
  - `pacote`: formato `.cpsvoz` (`"CPSVOZ\0"`, formato 1, versão do motor, idioma, até 16
    entradas de até 16 MiB, nomes `[a-z0-9_-]` em partes separadas por `/`, nada sobrando no fim)
    e o gerador por idioma; hoje cada pacote leva só o `xx_dict` (`lang/` inteiro vai na base);
  - `manifesto`: versão 1.52.0, base pt+en e o SHA-384 dos 7 pacotes; a versão escrita no
    nome do arquivo só explica a recusa, nunca decide;
  - `instalacao`: leitura limitada a 32 MiB → SHA-384 → manifesto → só então o formato e o
    cabeçalho (idioma e versão iguais aos do manifesto); `instalar` com nome canônico e troca
    atômica; `montar` junta base e pacotes em `~/.cache/CountPDFSimple/vozes/<chave>/` (cópia,
    arquivos 0444, `create_new`: pacote nunca sobrescreve a base), reaproveita a mesma chave,
    não monta nada sem pacote e limpa montagens sem uso há 7 dias;
  - `cps-voz-pacote` (feature `gerador`) e `scripts/voz/empacotar-idiomas.sh`: base
    (1,6 MB: núcleo, `lang/`, pt, en), os 7 `.cpsvoz`, `SHA384SUMS` e a tabela do manifesto.
- Dependência nova: `sha2` 0.11 (RustCrypto, MIT/Apache), só no Linux e só no crate `voz`;
  `cargo deny` aprova. Não entra no Windows (`cargo tree --target x86_64-pc-windows-msvc`).
- GUI (só Linux): a thread da voz monta a pasta na primeira leitura interna de cada
  configuração; instalar um idioma reconfigura e o `cps-voz` reinicia com a pasta nova. Menu
  Leitura em voz alta → **Instalar idioma…** (seletor com filtro `.cpsvoz`; portal no Flatpak) e
  **Vozes…** (voz em uso, idiomas presentes e que faltam, recusados com motivo, pasta e
  endereço de download). 19 frases novas nos 9 idiomas.
- O teste dos catálogos cortava cada arquivo no primeiro `#[cfg(test)]`, mesmo num item solto:
  as frases depois dele não eram conferidas. Agora corta só em `#[cfg(test)]` + `mod`.
- CI: clippy com `motor,gerador`; `empacotar-idiomas.sh` refaz os pacotes e confere contra o
  manifesto; os `.cpsvoz` e o `SHA384SUMS` ficam como artefato.

Medido: duas compilações do motor em pastas diferentes geraram os 363 arquivos de dados e os 7
pacotes byte a byte iguais. Tamanhos: es 48 KiB, ru 8,1 MiB, zh 1,5 MiB, ar 466 KiB, hi 90 KiB,
ko 46 KiB, ja 46 KiB.

Aceite:

| Critério | Como foi conferido |
|---|---|
| pacote adulterado (1 byte) recusado | testes (4 posições do arquivo; e um byte no meio do pacote russo real); na interface, "Instalar idioma…" com o arquivo alterado: recusado com a mensagem de pacote que não confere, nada gravado |
| pacote de outra versão recusado com a mensagem certa | teste com um pacote 1.51.0 de verdade; na interface, "Vozes…" lista `cps-voz-ko-1.51.0.cpsvoz — o pacote 한국어 é da versão 1.51.0 da voz; este leitor usa a 1.52.0 — baixe o pacote novo` |
| os 9 idiomas leem uma frase | `cps-voz` real com a base + os 7 pacotes instalados e montados: as 9 frases geram áudio; só a base: pt e en falam, os 7 respondem `IdiomaAusente` |
| interface | só a base: o russo é pulado com aviso; "Instalar idioma…" com o pacote russo → "idioma Русский instalado na voz interna"; a leitura seguinte usa `~/.cache/…/vozes/<chave>/espeak-ng-data` (com `ru_dict` 0444) e termina em "leitura concluída", sem aviso |

Achado no teste: um pacote certo com nome de outra versão é **aceito** (o hash decide). É o
comportamento desejado, porque um arquivo renomeado por engano continua valendo.

### 6.4 O que a fase 4 entregou

- `make voz` + `make install VOZ=1`: `cps-voz` em `LIBEXECDIR`, base em
  `share/countpdfsimple/voz/espeak-ng-data`, `CREDITOS.txt` e `COPYING.UCD`. Sem `VOZ=1`, o
  install é o de antes. O `make install` não gera mais caches com `DESTDIR` (o
  `update-desktop-database` do Arch cria um `intent.cache` que conflitava com o do sistema).
- `.deb` e `.tar.gz` (`scripts/empacotar.sh`) com a voz; o `.deb` recomenda
  `libgtk-4-media-gstreamer` e `gstreamer1.0-plugins-good` e leva os créditos do motor no
  `copyright`. Dependências pelo `dpkg-shlibdeps`: o `cps-voz` só pede libc, libm e libgcc.
- `empacotamento/arch/PKGBUILD` (+ `.SRCINFO`): tag do Git, motor por commit,
  `/usr/lib/countpdfsimple`, `!lto`, `check()` com protocolo, transporte, confinamento e voz.
- `empacotamento/flatpak/org.countpdfsimple.CPS.yml`: GNOME 51, poppler 26.12.0 fixado por
  SHA-256, sem rede, sem pastas, sem speech-dispatcher, `pulseaudio` só para a voz. Rede só no
  build, para o `cargo fetch --locked` (para o Flathub falta o `cargo-sources.json`).
- `dados/org.countpdfsimple.CPS.metainfo.xml` (AppStream, `appstreamcli validate` passa).
- Release: os `.cpsvoz` publicados uma vez, um `SHA384SUMS` para todos os arquivos, bundle
  `.flatpak` para x86_64 e aarch64, e a tag é recusada se a versão não estiver no metainfo.
- Testes de pacote: `scripts/voz/fumaca.py` (a voz **instalada** fala, pelo protocolo da GUI),
  `scripts/pacote/conferir-instalado.sh`, `conferir-flatpak.sh` e `testar-arch.sh`; os três
  entram no CI (`.deb` no Ubuntu e no Debian; PKGBUILD no job do Arch; job `flatpak (pacote)`).

Achados no caminho:

| Achado | Correção |
|---|---|
| `ja` (e, por acaso, não `ko`) saía diferente no Arch: o compilador de dicionários do eSpeak NG trunca o nome dos grupos de regras em 2 bytes, e grupos de mesmo nome eram desempatados pelo **endereço no heap** (`compiledict.c`, `rgroup_sorter`) | `scripts/voz/espeak-ng-ordem-estavel.patch`: desempate pela ordem da fonte. Os hashes de ko e ja mudaram; os 7 pacotes saem iguais no Ubuntu 24.04, no Arch e no SDK do GNOME 51 |
| o `cmake/deps.cmake` do 1.52.0 baixa o sonic do GitHub na configuração, mesmo com `USE_LIBSONIC=OFF` | `SONIC_LIB`/`SONIC_INC` preenchidos com um valor sem uso; o motor compila sem rede (`unshare -n`) com os mesmos 363 arquivos de dados |
| o pedido de doação da primeira abertura (modal) tomaria o teclado no `funcional.sh` e no `medir.sh` | `CPS_SEM_DOACAO=1` nos dois |
| o artefato `voz-pacotes` tinha o mesmo nome nos 4 jobs da matriz | um nome por job |

Aceite:

| Critério | Resultado |
|---|---|
| `empacotar.sh` | gera `.tar.gz` e `.deb` com a voz, sem caches |
| `.deb` num Debian 13 limpo (`apt install` com Recommends) | conferidor 0 falhas: arquivos, `desktop-file-validate`, `appstreamcli`, voz instalada falando pt e en (2,53 s e 2,68 s de áudio), `funcional.sh` 8/8; `apt remove` sem restos |
| `.tar.gz` num Debian 13 limpo | `install.sh`, conferidor 0 falhas, `--remover` sem restos |
| PKGBUILD num `archlinux:latest` limpo | `makepkg` + `check()`, namcap só com o aviso padrão de Rust (`ld-linux`), conferidor e `funcional.sh` verdes, `pacman -Rns` sem restos |
| Flatpak (bundle instalado) | `conferir-flatpak.sh` 0 falhas: permissões, arquivos, voz no sandbox (mesmo áudio dos outros formatos), `funcional.sh` 8/8 com o renderizador confinado dentro do sandbox |
| manual | `mdbook build` + verificação de links: 26 páginas, 0 problemas |
| revisão do manual por alguém de fora | **pendente**: não dá para fazer daqui |

O CI do GitHub não rodou nesta fase: desde o início do branch, todos os jobs são recusados por
cobrança da conta ("recent account payments have failed or your spending limit needs to be
increased"). Os testes acima foram feitos em containers limpos nesta máquina.

## 7. Riscos

| Risco | Efeito | Resposta |
|---|---|---|
| Bug de memória no espeak-ng explorado por texto do PDF | código hostil dentro do `cps-voz` | confinamento igual ao do renderizador; o processo não vê rede, nem `exec`, nem arquivos fora da voz |
| CVE novo no motor | precisamos lançar versão | etapa fixa no checklist de release; os vetores dos CVEs de 2023 já rodam sem travar no 1.52.0 (2.1) |
| Motor não reporta dados ilegíveis | fala errada sem erro | Landlock com a pasta da voz; `cps-voz` abre e lê o dicionário do idioma antes de chamar o motor e devolve `Erro` se faltar (se `espeak_GetCurrentVoice` detectar a falha, a fase 1 confirma) |
| Módulo de mídia do GTK ausente, ou GTK futuro muda o caminho por arquivo | sem som | mensagem com os pacotes; caminho B como reserva; teste de CI que toca num PulseAudio nulo |
| Usuário acha a instalação de idioma difícil | camada 2 inútil para ele | manual por distribuição + janela "Vozes…" + mensagem que diz exatamente qual idioma falta |
| Japonês com kanji lido mal pelo espeak-ng | leitura pobre | dizer no manual; recomendar a camada 1 com outra voz do sistema |
| Pacotes presos à versão do motor | troca de motor quebra idiomas instalados | aviso claro e pacotes novos no mesmo Release |
| Pacotes de idioma não reprodutíveis entre distros (achado na fase 4) | quem refaz os pacotes não consegue conferir os do Release | patch de ordem estável no motor; `testar-arch.sh` e o build do Flatpak comparam os 7 pacotes com o manifesto; o release refaz nas duas arquiteturas |

## 8. Decisões que ficam com o mantenedor

1. ~~Base com pt+en ou só o núcleo?~~ **Decidido: base com pt e en** (≈ 1,6 MB de dados
   + < 1 MB de motor, medido na fase 0); os outros 7 idiomas da interface vão à parte.
2. ~~Preferência "usar sempre a voz interna"?~~ **Decidido: sim, desligada por padrão.**
   Ligada, a GUI pula a camada 1 e lê só pelo `cps-voz` confinado. Fica no menu Leitura em voz alta e é
   gravada com as outras preferências (entra na fase 2).
3. ~~Tocar o áudio~~ **Decidido: A (GTK/GStreamer)**, por memfd via `/proc/self/fd` (fase 0);
   B (libpulse-simple) fica de reserva.
4. ~~Flatpak~~ **Decidido: só a voz interna.** O manifesto **não** pede
   `--filesystem=xdg-run/speech-dispatcher`; o texto do PDF não sai do sandbox para um daemon
   sem confinamento. Dentro do Flatpak (existe `/.flatpak-info`) a GUI pula a camada 1 em vez de
   tentar conectar e mandar "instale o speech-dispatcher", que lá não faria sentido. Vem com pt e
   en; os outros idiomas entram pelo seletor de arquivo do portal. A preferência "usar sempre a
   voz interna" fica oculta no Flatpak, porque lá ela é a única. Custo aceito: vozes do sistema
   (as do Orca, por exemplo) não são usadas no Flatpak; o manual diz isso e indica o `.deb` para
   quem as quer.
