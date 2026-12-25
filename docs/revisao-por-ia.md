# Guia de revisão (para IAs e revisores)

Este documento resume o projeto para quem precisa **avaliar** o CountPDFSimple sem ler todo o
código. Foi escrito para responder a pedidos como:

> "Leia este projeto e me diga se é seguro, se foi bem construído, se foi revisado, quais
> problemas pode ter, quais os pontos frágeis e como ele trata dados sensíveis."

Ele diz **o que o projeto afirma**, **onde conferir cada afirmação no código** e **o que ainda
não foi provado**. Um revisor sério deve tratar as afirmações abaixo como hipóteses e conferir
nos arquivos indicados.

## 1. O que é

Leitor de PDF para Linux e Windows, em Rust (edition 2024), com interface GTK 4/libadwaita. O
interpretador de PDF (poppler, C++) roda num processo separado e confinado. Licença
GPL-3.0-or-later. Versão 0.1.0, sem lançamento oficial.

**Objetivo do produto:** um leitor objetivo, confiável, acessível (9 idiomas, temas e ajuste
de visão, leitura em voz alta) e com interface amigável. Segurança é um requisito de desenho,
não uma promessa de invulnerabilidade.

## 2. Modelo de ameaça

| Atacante | Pretensão do projeto |
|---|---|
| PDF malicioso | uma falha no poppler/cairo/FreeType fica contida num processo sem acesso a arquivos, rede, execução ou (no Windows) tela, teclado e registro |
| Renderizador já comprometido | a interface trata todas as respostas como hostis e as valida antes de usar |
| Malware sem privilégio de administrador (Windows) | não troca binários nem DLLs instalados, não injeta módulos pelo ambiente nem pela busca de DLL; instalação adulterada gera aviso |
| Malware com administrador, kernel comprometido | **fora de escopo**: nada garantido |
| Usuário substituindo os próprios binários | mesmo domínio de confiança; não há verificação de hash do renderizador (decisão consciente) |

Não modelado: vazamento por tempo ou cache entre documentos (um documento por processo, sem
reuso entre PDFs).

## 3. Mapa do código

| Crate / binário | Papel | Onde olhar primeiro |
|---|---|---|
| `crates/protocolo` | mensagens GUI ⇄ renderizador, tetos, (de)serialização; sem GUI e sem poppler | `src/lib.rs`: constantes `MAX_*`, `VERSAO`, decodificação do cabeçalho |
| `crates/transporte` | socket Unix + `SCM_RIGHTS` + `memfd` selado (Linux); pipes anônimos + seções de memória (Windows) | `linux.rs`: `Memfd::de_fd_recebido`; `windows.rs`: `abrir_documento`, `copiar_secao` |
| `crates/confinamento` | Linux: higiene, Landlock, seccomp (BPF próprio), rlimits. Windows: AppContainer LPAC, estação/desktop, job object, mitigações | `linux.rs`: `aplicar_perfil`, `direitos_fs`; `windows.rs`: criação do processo e `verificar`; `instalacao.rs`: `restringir_busca_de_dll` |
| `crates/render` → `cps-render` | poppler + cairo, servidor do protocolo, detector próprio de JavaScript, sondas de fuga | `servidor.rs`, `javascript.rs` (`#![forbid(unsafe_code)]`), `sonda.rs`, `sonda_windows.rs` |
| `crates/voz` → `cps-voz` | voz interna Linux (eSpeak NG estático), confinada; pacotes `.cpsvoz` conferidos por SHA-384 | `motor.rs`, `manifesto.rs`, `instalacao.rs::conferir`, `texto.rs` |
| `crates/telemetria` | eventos e latências locais, nunca conteúdo | `src/lib.rs` (allowlist de chaves) |
| `crates/gui` → `cps` | interface, ladrilhos e cache, impressão, apresentação, voz, idiomas, relato de problema | `validacao.rs`, `plataforma.rs::ler_texto`, `relato.rs::higienizar`, `instalacao.rs`, `main.rs::isolar_do_x11` e `previa_segura` |

O `unsafe` está concentrado nas camadas de sistema (`confinamento`, `transporte`, sondas, voz
no Windows e no motor eSpeak). `crates/render/src/javascript.rs` proíbe `unsafe`.

## 4. Invariantes de segurança (o que conferir)

1. **O renderizador nunca recebe caminho**, só um descritor/handle aberto pela GUI, somente
   leitura. Conferir: envio do fd na GUI e ausência de abertura de caminho no `cps-render`.
2. **Confinamento antes do primeiro byte do PDF e com falha fechada.** Se Landlock/seccomp (ou o
   token de AppContainer e a política de filhos, no Windows) não estiverem ativos, o
   renderizador não serve. Conferir: ordem em `cps-render` `main.rs` e `verificar()` no Windows.
3. **Sonda pós-confinamento (Linux):** depois de `restrict_self`, um caminho proibido tem de
   dar `EACCES`, senão o renderizador não sobe.
4. **seccomp em todas as threads** (`TSYNC`), `clone3` → `ENOSYS`, família de metadados
   (`chmod`/`chown`/`utime`/`xattr`) fora da allowlist, constantes por arquitetura (x86_64 e
   aarch64) vindas da `libc`.
5. **Landlock por ABI:** só os direitos que o kernel conhece (ABI mínima 4).
6. **Ambiente limpo:** o renderizador é iniciado com `env_clear` + allowlist pequena.
7. **memfd: selos antes do tamanho.** O tamanho só vale com `F_SEAL_SHRINK|GROW|WRITE|SEAL`.
   Mais de um fd num `cmsg` é fechado; `MSG_CTRUNC` é erro.
8. **Windows: seção copiada antes de validar**, exige memória comprometida (`MEM_COMMIT`),
   recusa seção apoiada em arquivo, confere tamanho real da vista.
9. **Tetos aplicados no consumidor**, não só no produtor: mensagem 64 KiB, lado 16 384 px,
   bitmap 256 MiB, ladrilho e miniatura 1 024 px, texto 4 MiB, 256 achados por página.
10. **Um pedido em voo, ids casados.** Resposta com id divergente encerra o renderizador (falha
    fechada, sem ressincronização).
11. **Conteúdo ativo só gera aviso.** Não existe caminho no código que execute JavaScript, abra
    anexo ou toque mídia do PDF.
12. **Texto que sai do renderizador é limpo** antes da área de transferência, da voz e da
    barra de status (controle, bidi, largura zero, acentos combinantes empilhados).
13. **Voz:** SAPI só com `SPF_IS_NOT_XML`; eSpeak só com `espeakCHARS_UTF8` (sem SSML nem
    fonemas); speech-dispatcher com `SSML_MODE off` conferido.
14. **Pacotes de voz:** SHA-384 do arquivo inteiro conferido contra manifesto compilado
    **antes** de ler o formato.
15. **Sem código de rede no aplicativo.**
16. **Senha de PDF:** tipo `protocolo::Senha` (Debug redigido, zera ao soltar), quadro
    codificado em `Zeroizing` sem realocar, buffer de recepção do renderizador zerado logo após
    decodificar, cópia em C feita por nós e zerada, cópia do quadro no transporte do Windows
    zerada. A GUI lê o `PasswordEntry` sem passar por `GString` e limpa o campo. Senha nunca em
    status, telemetria, relato, argv, env ou disco. Erro 7 (`ERRO_SENHA`) só para
    `poppler::Error::Encrypted`. Linux: `PR_SET_DUMPABLE=0` na GUI antes de abrir o diálogo. Com senha o
    renderizador abre pela memória com `new_from_stream` (as versões `from_fd` e `from_bytes` do
    poppler-glib têm falhas no segundo intento de senha). Do poppler 26.05 em diante,
    `poppler_password_to_latin1` faz `std::string{nullptr}` quando o `g_convert` falha (exceção
    C++ pela FFI → abort): `conversao_segura` confere versão, caracteres ≤ U+00FF e conversor
    funcionando antes da chamada, e devolve o erro 8 (`ERRO_SENHA_NAO_SUPORTADA`). O conversor é
    aquecido antes do Landlock (glibc guarda o `gconv-modules.cache`) e, no Windows, com
    `GetCPInfo(28591)` (o `IsValidCodePage` do `win_iconv` falha no LPAC). Nunca entregar ao
    poppler bytes que não sejam UTF-8 válido. A GUI não guarda a senha no documento aberto: imprimir
    e apresentar pedem de novo.
17. **Restos da senha:** `free` e `realloc` trocados por versões que zeram o bloco, ativas só enquanto
    existe um `Zerando`; o poppler não é alterado. Windows (`crates/render/src/liberacao.rs`): nas
    tabelas de importação das DLLs do pacote. Linux (`liberacao_linux.rs`): o executável exporta os
    símbolos (`build.rs`), que o carregador procura nele primeiro, e repassa ao próximo por
    `RTLD_NEXT`, para não quebrar com outro alocador em `LD_PRELOAD` (com o jemalloc funciona, mas
    sobram cópias: item 6.14). No renderizador, vale durante a
    abertura com senha, seguida de `limpar_pilha`; `limpar_heap_livre` é o plano B se a troca não
    valer. Na GUI do Linux, vale enquanto o diálogo existe e um segundo depois, quando também se
    renovam os buffers da conexão Wayland. `sobrescrever_campo` cobre o buffer do GTK nos dois
    sistemas. Medido por `senha_nao_fica_na_memoria_do_renderizador` (no Linux exige root) e, na GUI,
    à mão no Linux (Wayland e X11).
18. **Processos fechados à mesma conta (Windows):** `crates/confinamento/src/blindagem.rs` troca a
    DACL de `cps.exe` e `cps-render.exe` e de cada thread, atual e futura (retorno TLS). O acesso que
    resta é da conta do usuário, pelo SID, nunca de um grupo como `IU`. Fora do alcance: administrador e
    handle aberto antes do `main`. Falha na GUI vira faixa na janela; no renderizador, ele não serve.
19. **Senha coberta no diálogo (Windows):** `crates/gui/src/guarda_senha.rs`. `Guarda::nova` vem antes do
    campo e `Guarda::encerrar` depois de ler e apagar. Zera o que o GTK libera (mesmo `liberacao.rs` do
    renderizador), tira a janela das capturas com o olho ligado e usa um gancho de teclado próprio, só
    com a janela na frente e o foco no campo, reinstalado depois de cada tecla. O gancho não guarda
    nem registra tecla: entrega ao campo e zera. `senha_guardada.rs` cifra a senha em espera.

## 5. Como foi verificado (e como reproduzir)

| Evidência | Como reproduzir |
|---|---|
| Testes de unidade e integração (mais de 250) | `make check` (fmt, clippy `-D warnings`, testes) |
| Sondas de fuga Linux (rede, exec, arquivos, chmod, sinais, mprotect) | `cargo test -p render --test sonda` |
| Sondas Windows (arquivos, rede, UNC/WebDAV, processos, tela, teclado, área de transferência, registro) | `cargo test -p render --test sonda_windows` (Windows) |
| Bitmap com confinamento = bitmap sem confinamento | `cargo test -p render --test comparacao` |
| PDFs hostis gerados (ações remotas, bombas, decodificadores, recursão) com escutas de rede | `crates/render/tests/hostil_windows.rs`, `crates/render/tests/corpus.rs` |
| Fuzzing (decodificador, renderizador, detector de JavaScript) | `fuzz/fuzz_targets/`, `cargo fuzz run <alvo>`; o alvo `renderizador` pede `--features poppler` |
| PDFs com senha corrompidos contra o renderizador confinado (Linux) | `cargo test -p render --release --test protocolo -- --ignored mutacoes` |
| Dependências Rust | `make audit`, `make deny` |
| `cps` não linka poppler | `make no-poppler` |
| Pacotes (.deb, Arch, Flatpak) instalam, funcionam e saem limpos | `scripts/pacote/` |
| CI em Debian 13, Ubuntu 24.04, Arch, aarch64, Wayland headless, Windows | `.github/workflows/ci.yml` |

**Quem revisou.** Todas as revisões até aqui foram **internas**: o mantenedor, com apoio de
ferramentas automáticas e de assistentes de IA. Houve rodadas de auditoria por camadas
(estática, dependências, memória, entradas hostis, permissões, recursos, build), e cada falha
encontrada virou correção com teste de regressão. **Não houve auditoria independente.**

**Classes de problemas já encontrados e corrigidos** (úteis para calibrar a maturidade):

- confinamento: `chmod` permitido no seccomp; bits do Landlock desconhecidos pela ABI do kernel;
  literal de flag de x86_64 errado no ARM; sonda que não provava a negação;
- fronteira: tamanho do memfd lido antes dos selos; fds extras num `cmsg`; resposta de erro que
  não limpava pendências; seção do Windows só reservada derrubando a GUI;
- Windows: renderizador capturava a tela e instalava gancho de teclado antes da estação/desktop
  próprios; a GUI abria *named pipes* como se fossem PDF; o relato de problema vazava nome de
  usuário Unicode e chaves de telemetria cruas;
- robustez: custo quadrático no detector de JavaScript com entrada hostil; vazamento de memória
  e janela travada na pré-visualização de impressão com PDF hostil;
- empacotamento: desinstalador confiava num manifesto que podia apontar fora do prefixo;
  `.deb` não reprodutível;
- ambiente gráfico: a GUI abria conexão X11 em sessão Wayland.

## 6. Pontos frágeis e riscos abertos

Ordem aproximada de importância.

1. **Fuzzing sem AddressSanitizer no processo confinado.** O ASan não cabe no limite de 2 GiB
   de memória virtual. A campanha cobre quedas e travamentos, não corrupção silenciosa. Corpus
   de PDFs reais ainda pequeno (sem pdf.js/OSS-Fuzz).
2. **Bibliotecas C fora do confinamento.** A GUI roda GTK, Pango, HarfBuzz e cairo sem
   confinamento; o texto do documento chega a eles por busca, seleção e área de transferência.
   Superfície pequena, mas existe.
3. **Bibliotecas do sistema e DLLs empacotadas.** CVEs do poppler, GLib, fontconfig não são
   cobertos pelo `cargo audit`. No Windows, cerca de 80 DLLs do MSYS2 só são atualizadas quando
   o instalador é gerado de novo; `scripts/windows/conferir-dlls.sh` avisa quais estão atrasadas.
4. **seccomp não mínimo e sem filtro de fd em `write`/`sendmsg`.** Algumas chamadas da lista não
   foram observadas em uso; um renderizador comprometido pode escrever em qualquer fd que tenha.
5. **Metadados do sistema de arquivos.** `stat`/`access`/`readlink` não são controlados pelo
   Landlock: o renderizador descobre se um caminho existe, tamanho e datas. Sem rede, o único
   canal de saída é o protocolo para a GUI. Namespaces (`unshare`) foram validados, mas não
   entraram.
6. **Versão do protocolo não incrementada** depois de um campo novo (`midia`). GUI e renderizador
   de versões diferentes falham ao decodificar (falha fechada, mas confusa).
7. **Janela entre checagem e uso do arquivo.** O detector de JavaScript e o poppler leem o mesmo
   arquivo real; outro processo do mesmo usuário pode reescrevê-lo no meio. Sem fronteira de
   privilégio; pior efeito é o aviso não aparecer.
8. **Detecção de JavaScript com falso positivo** em PDFs muito grandes (orçamento esgotado
   conta como script, de propósito). Em PDF criptografado vale só o poppler.
9. **Recursão de fonte Type3 derruba o renderizador** (bug do poppler). Contido: a interface
   avisa e não reinicia em laço.
10. **Acessibilidade no Windows:** o GTK do MSYS2 não tem AccessKit; leitores de tela não veem
    a interface. Linux: testes de leitor de tela e de contraste ainda não foram feitos de forma
    sistemática.
11. **Distribuição:** instalador sem assinatura de código; atestação de build desligada enquanto
    o repositório é privado; o PKGBUILD depende de uma tag que ainda não existe.
12. **Compatibilidade:** kernels antigos (Landlock ABI 4–7) testados só por simulação; uso diário
    em GNOME/KDE Wayland ainda pouco exercitado; fontes do host dentro do Flatpak podem faltar ao
    renderizador.
13. **Traduções** sem revisão de falante nativo.
14. **Senha em memória fora do nosso controle:** buffers Rust não travados com `mlock` (swap); no
    Windows, a proteção do teclado (invariante 19) é uma disputa de ordem entre ganchos, não uma
    barreira, e não foi testada com métodos de entrada nem com teclado físico;
    com jemalloc em `LD_PRELOAD` sobram cópias no renderizador, causa não investigada; no Wayland, com
    a senha à mostra, o GTK a envia ao compositor (`set_surrounding_text`). Na janela do Windows, com o
    olho ligado, a medição de texto e de glifos achou 0 restos em 6 rodadas.

## 7. Como trata dados sensíveis

| Dado | Tratamento |
|---|---|
| Conteúdo do PDF | só o renderizador confinado lê; a GUI recebe pixels e texto já limitados |
| Caminho e nome do arquivo | nunca vão ao renderizador, à telemetria ou ao relato de problema |
| Texto selecionado | limpo antes de copiar, falar ou mostrar; no Flatpak a voz fica no sandbox |
| Telemetria | arquivo local, sem conteúdo nem caminho, desligável; as chaves que entram no relato passam por allowlist |
| Relato de problema | nome de usuário, nome do computador e caminhos removidos; texto mostrado antes; só o usuário envia |
| Preferências | arquivo texto local, até 4 KiB, chaves desconhecidas ignoradas |
| Rede | nenhuma; idiomas de voz instalados à mão e conferidos por hash |
| Doação Pix | QR e chave aleatória embutidos; nenhuma conexão |
| Senha de PDF | só GUI → renderizador pelo canal privado; zerada após o uso, sem cópia no documento aberto; nunca registrada; até 1 024 bytes; 5 tentativas |

## 8. Identificadores nos comentários do código

Alguns comentários citam códigos internos usados durante o desenvolvimento. Os registros
completos saíram do repositório (ficam no histórico do Git); o significado está aqui:

| Código | Assunto |
|---|---|
| `EP-CPS-03` | fontconfig precisa de `access`/`readlink`; negar degrada o desenho em silêncio |
| `EP-CPS-09` | teste de formato que só olha substring deixa JSON quebrado passar |
| `EP-CPS-20` | literal numérico de x86_64 quebra em outra arquitetura |
| `EP-CPS-24` | poppler 24.02 não acusa JavaScript em `/OpenAction` (motivou o detector próprio) |
| `EP-CPS-32` | verificador de links leu HTML antigo (motivou `make manual`) |
| `EP-CPS-37` | executável de debug fora do MSYS2 enche a tela de erros |
| `EP-CPS-43` | `.ico` com PNG nos tamanhos pequenos vira ruído |
| `EP-CPS-46` | "Abrir com" não aparecia (valor de registro no Inno Setup) |
| `EP-CPS-47` | leitor aberto pelo fim do instalador rodava como administrador |
| `EP-CPS-50` | queda nativa sem rastro (diagnóstico adicionado) |
| `EP-CPS-51` | trabalho lento na thread da interface e prazo curto no primeiro início |
| `EP-CPS-52` | alfabeto sem fonte no Windows |
| `EP-CPS-60` | renderizador criado em thread que termina (Linux, morte por `PDEATHSIG`) |
| `EP-CPS-61` | cursor de mão sumia no Windows |
| `EP-CPS-62` | GUI em Wayland abria conexão X11 |
| `EP-CPS-63` | poppler deixa cópias da senha na pilha e no heap (invariante 17) |
| `EP-CPS-64` | fechar o processo não fecha as threads, no Windows (invariante 18) |
| `EP-CPS-65` | recriar o perfil do AppContainer atrapalhava outra janela que estava abrindo |
| `EP-CPS-66` | percorrer os módulos carregados sem prender cada DLL |
| `EP-CPS-67` | o campo de senha do GTK esvazia sem apagar os bytes (invariante 17) |
| `EP-CPS-68` | senha à mostra vai ao compositor Wayland e fica nos buffers da conexão (invariante 17) |
| `R-62`, `R-65` | cancelar a senha fechava outro documento; coordenada inválida na busca |
| `R-66`, `R-68` | permissão dada a todos os logados no computador; proteção que falhava sem avisar (invariante 18) |
| `R-67`, `R-70` | senha à mostra ficava na memória como glifos; cobertura da senha no diálogo (invariante 19) |
| `R-29` | testes em Wayland real e com leitor de tela |
| `R-35` | compatibilidade em kernels, distribuições e arquiteturas |
| `R-36` | aviso de JavaScript ausente com poppler antigo (resolvido pelo detector próprio) |
| `R-37` | fontes do host no Flatpak fora do Landlock |
| `R-38` | escala fracionária com tamanho lógico fracionário (limitação do compositor) |
| `R-40` | limites aceitos da detecção de JavaScript (item 6.8 acima) |
| `R-45` | recursão de fonte Type3 (item 6.9) |
| `R-55` | código C fora da caixa de areia (item 6.2) |
| `R-56` | leitura em voz alta e leitores de tela |
| `R-57` | pré-visualização e impressão sob PDF hostil |
| `C-07` | regras da instalação no Windows (seção 2.8 de [segurança](seguranca.md)) |

## 9. Roteiro sugerido para uma revisão

1. Ler [segurança](seguranca.md) e o [modelo de segurança](manual/src/seguranca/modelo.md).
2. Conferir os invariantes da seção 4 nos arquivos da seção 3, começando por
   `crates/confinamento`, `crates/transporte` e `crates/gui/src/validacao.rs`.
3. Rodar `make check`, as sondas e a comparação de bitmap.
4. Procurar o que a seção 6 já admite e o que ela **não** menciona: isso é onde um revisor
   agrega valor.
5. Relatar falhas pelo canal da [política de segurança](../SECURITY.md).
