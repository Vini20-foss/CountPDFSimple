# Importação da 0.1.0 Windows e o que ela significa para o Linux

Análise de 19/12/2026 sobre o pacote `CountPDFSimple-0.1.0-windows-github.zip` (commit local
`9610114`, gerado em 18/12). Tudo o que está marcado como **medido** foi executado num Ubuntu
24.04 (kernel 6.18, GTK 4.14.5, libadwaita 1.5, poppler 24.02, Rust 1.99.1), com o renderizador
confinado de verdade (Landlock + seccomp), a GUI num X virtual (Xvfb) e num sway sem tela.

## 1. O que o pacote é

- `codigo/` é o repositório inteiro no commit `9610114`. A base mais recente dele que estava no
  GitHub é `b7a011d` (branch `claude-vini/wonderful-volta-vq374a`); os commits entre os dois não
  vieram no pacote, por isso a importação entra como **um** commit sobre `b7a011d`.
- `instalador/` (instalador x64 de 22 MB e somas SHA-384/SHA3-512) **não** foi para o
  repositório, como o próprio LEIA-ME pede: ele vai como anexo de um Release.
- Tamanho: 120 arquivos, +16 167 / −400 linhas, 17 módulos novos ou reescritos na GUI.

Problemas do próprio pacote, corrigidos na importação:

| Problema | Efeito se importado como veio | Tratamento |
|---|---|---|
| Zip gerado no Windows tirou o bit de execução de 16 scripts | O CI chama `scripts/wayland/funcional.sh`, `scripts/empacotar.sh` etc. diretamente: falhariam com "Permission denied" | Bits restaurados |
| `.gitignore` com fim de linha CRLF na linha nova | `__pycache__/\r` não casa com nada | CRLF removido |
| Arquivo `COMMIT` solto na raiz | Ruído | Não incluído |

## 2. Funcionalidades novas, uma a uma, no Linux

| Função | Onde vive | No Linux | Evidência |
|---|---|---|---|
| Interface em 9 idiomas (inclui árabe RTL e hindi) | `idioma.rs`, `traducoes/` | **Funciona.** Idioma vem de `LANGUAGE`/`LC_ALL`/`LC_MESSAGES`/`LANG`; as fontes vêm do fontconfig, sem a lista manual que o Windows precisou (EP-CPS-52) | medido, `analise-linux-0.1.0/idiomas.png` |
| Temas: automático, claro, escuro, leitura, neon | `tema.rs`, `neon.css` | **Funciona.** Claro/escuro são os da libadwaita; o Fluent é só Windows (prévia com `CPS_TEMA=fluent`) | medido, `temas.png` |
| Ajuste de visão (daltonismo, alto contraste, cinza) | `cores.rs` | **Funciona** (código puro sobre o bitmap já validado) | medido, `temas.png` |
| Imprimir (Ctrl+P) com pré-visualização | `impressao.rs` | **Funciona.** Segundo renderizador confinado; diálogo do GTK/CUPS | medido, `impressao.png` |
| Modo apresentação (F5) | `apresentacao.rs` | **Funciona.** Inibe o descanso de tela por `GtkApplication::inhibit` (portal/sessão no Linux) | medido (diálogo e tela cheia) |
| Aviso de anexos e vídeo/áudio | `render/src/javascript.rs`, `conteudo_ativo.rs` | **Funciona.** O detector é do renderizador, igual nos dois sistemas; protocolo ganhou o campo `midia`, coberto pelos testes de propriedade | testes |
| Relatar problema | `relato.rs` | **Funciona.** Abre o navegador pelo `GtkUriLauncher` (portal no Flatpak) | compilado e testado em unidade |
| Registro de falha da interface | `falha.rs` | **Parcial.** Pânico do Rust e a marca de sessão aberta funcionam (grava em `$XDG_CONFIG_HOME/CountPDFSimple`); o filtro de exceção nativa é do Windows. Queda em C no Linux é detectada pela marca, sem o código do sinal | código |
| Preferências guardadas | `preferencias.rs` | **Funciona** (`$XDG_CONFIG_HOME/CountPDFSimple/preferencias.txt`) | medido |
| **Ler em voz alta** (Ctrl+Shift+U) | `voz.rs` | **Não funciona.** O item aparece no menu, mas a resposta é "a voz do Windows não está disponível": a implementação é SAPI 5 | código |
| Instalador, ícone no `.exe`, proteção de DLL, limpeza de variáveis, aviso de pasta gravável | `instalacao.rs`, `confinamento/instalacao.rs`, `scripts/windows/` | **Não se aplica.** No Linux a instalação é do gerenciador de pacotes (.deb, Flatpak) e a busca de bibliotecas é a do sistema | — |
| Sandbox LPAC, desktop próprio, correções de segurança do transporte Windows | `confinamento/windows.rs`, `transporte/windows.rs` | **Não se aplica.** O confinamento Linux (Landlock + seccomp + rlimits) é **idêntico** ao anterior, só mudou de arquivo (`lib.rs` → `linux.rs`) | diff + sondas de fuga |
| Teste ofensivo com 36 PDFs hostis | `render/tests/hostil_windows.rs` | **Só Windows hoje.** O gerador é portável; só o lançamento do processo é do Windows | código |

## 3. O que a meta-análise achou de errado para o Linux

### 3.1 Página em branco ao abrir qualquer PDF (regressão, corrigida)

**Medido.** Com o código do pacote, todo documento abria (telemetria registrava 3 páginas) e
a página ficava em branco com "renderizador encerrou (enviar: Broken pipe)". A versão anterior
do repositório, no mesmo ambiente, renderizava normalmente. A pré-visualização de impressão do
pacote funcionava, o que isolou a causa:

- Para não congelar a janela no Windows (EP-CPS-51), a abertura passou a subir o renderizador
  numa thread que terminava logo depois de abrir.
- No Linux o renderizador pede `prctl(PR_SET_PDEATHSIG, SIGKILL)`, e o kernel considera "pai"
  a **thread** que fez o fork, não o processo (`prctl(2)`). O `strace` mostrou o renderizador
  morrendo com SIGKILL logo depois que essa thread saiu.
- A impressão escapava porque a thread dela vive a sessão inteira.

Correção (`Trabalho::servir`, em `crates/gui/src/main.rs`): a mesma thread que cria o
renderizador passa a atender os pedidos do documento. O renderizador vive exatamente enquanto o
documento está aberto e continua morrendo junto se a interface cair (conferido com `kill -9` na
GUI). O Windows não muda: a abertura continua fora da thread da interface. Registrado como
EP-CPS-60. Antes e depois: `analise-linux-0.1.0/antes-depois.png`.

Por que nenhum teste pegou: os testes de unidade não abrem documento pela GUI, e o CI Windows
não tem `PR_SET_PDEATHSIG`. O teste Wayland do CI (`scripts/wayland/funcional.sh`) abre pela GUI
real; com a correção ele passa aqui (8/8).

### 3.2 CI Linux quebraria no `clippy` (corrigido)

**Medido.** `make clippy` (`-D warnings`) dava 11 erros: código só do Windows (conferência da
instalação, fontes por alfabeto, texto do SAPI) aparecia como morto. E um teste com caminhos
`\` falhava no Linux. Marcados com `cfg_attr(not(windows), allow(dead_code))`, o padrão que o
projeto já usa, e o teste passou a rodar só no Windows.

## 4. Estado depois da importação (medido)

| Passo do job Linux do CI | Resultado |
|---|---|
| `cargo fmt --check` | ok |
| `make clippy` (`-D warnings`) | ok |
| `cargo test --workspace` | 213 passaram, 0 falharam |
| Sondas de fuga (Landlock/seccomp) | 5/5 |
| `make no-poppler` | ok |
| `make install` + `desktop-file-validate` | ok |
| `scripts/empacotar.sh` (.tar.gz e .deb) | ok |
| `scripts/wayland/funcional.sh` (sway sem tela, com e sem D-Bus) | 8/8 |

Não rodado aqui: a matriz Debian/Arch, o job Flatpak e o `medir.sh` (nitidez em várias
escalas). Ficam para o CI do GitHub.

## 5. O que se perde no Linux e como recuperar

Em ordem de valor para o usuário:

1. **Ler em voz alta.** É a única função nova que o usuário de Linux enxerga e não consegue usar.
   Caminho recomendado: o **speech-dispatcher**, o serviço de voz padrão do desktop Linux (o
   mesmo do leitor de tela Orca), local e sem rede, como o SAPI no Windows.
   - Falar com ele pelo protocolo SSIP no socket do usuário, sem dependência nova, no lugar do
     `sapi` de `voz.rs` para fora do Windows. Equivalências: `SPEAK` ≈ `Speak`, `CANCEL self`
     ≈ `SPF_PURGEBEFORESPEAK`, notificação `END` ≈ fim da leitura.
   - **Não** usar `spd-say -C`/`-S`: cancelam a fala de todos os clientes, inclusive do leitor de
     tela de quem depende dele. Cancelar só `self`.
   - Manter a regra de segurança do SAPI (`SPF_IS_NOT_XML`): SSML desligado, e linha que começa
     com `.` escapada (`..`), que é o terminador do SSIP.
   - Flatpak (quando houver manifesto; hoje o repositório só tem o script de exploração do CI):
     o socket fica em `$XDG_RUNTIME_DIR/speech-dispatcher/` e precisará ser liberado no sandbox.
     Conferir no runtime GNOME antes de prometer.
   - Sem speech-dispatcher instalado, a mensagem tem de deixar de citar "a voz do Windows"
     (hoje aparece assim no Linux). Isso exige uma frase nova nos 9 catálogos.
2. **Fontes dos idiomas no pacote .deb.** Funcionou aqui porque havia fontes de devanágari e CJK
   instaladas. Num sistema mínimo o hindi e o chinês podem sair em quadradinhos — o mesmo
   sintoma do EP-CPS-52 no Windows. O `.deb` não declara fontes; sugerir `Recommends:
   fonts-noto-core, fonts-noto-cjk` e conferir com uma captura em hindi numa máquina limpa.
3. **Teste ofensivo no Linux.** Trazer os 36 PDFs hostis para o Linux: mover o gerador para um
   módulo comum e trocar só o lançamento (o Linux já tem `corpus.rs` com 8 casos). A sonda de
   rede (escuta em 127.0.0.1) funciona igual; no Linux o `socket()` já mata o processo.
4. **Código do sinal na falha nativa.** No Linux, um `sigaction` para SIGSEGV/SIGABRT que grave
   só o número do sinal (função segura para sinal) daria ao relato o mesmo detalhe do Windows.
5. **Dicas de uso ligadas por padrão.** Continuam só no Windows; no Linux com `CPS_DICAS=1`
   (já era assim antes do pacote).

Nada do modelo de segurança do Linux se perde: o confinamento é o mesmo, as funções novas que
leem o PDF (impressão, apresentação) usam outro renderizador confinado, e as que mexem só na
cópia validada do bitmap (temas, ajuste de visão) não alcançam o renderizador.
