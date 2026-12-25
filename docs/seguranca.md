# Segurança do CountPDFSimple

Este documento explica como o CountPDFSimple protege quem usa, o que foi verificado e o que
ainda é limitação. A linguagem é direta, mas os detalhes técnicos estão aqui para quem quiser
conferir.

> **Aviso honesto.** Segurança foi uma das prioridades desde o primeiro dia, mas **nenhum teste
> prova que um programa é seguro**. O que se pode dizer é: o leitor foi desenhado para que uma
> falha cause o menor dano possível, e cada barreira foi testada. Não tratamos isso como
> garantia.

## 1. A ideia em uma frase

O PDF é aberto por um **processo separado e trancado**, sem acesso aos seus arquivos, à
internet ou ao resto do sistema. A janela que você vê nunca interpreta o PDF: ela só recebe
imagens prontas e confere cada uma antes de mostrar.

### Por que isso importa

Um PDF não é só texto e imagem. Ele pode trazer fontes, imagens compactadas, scripts e anexos,
e o programa que o interpreta (aqui, o **poppler**) é grande e escrito em C++. Falhas nesse tipo
de código já foram usadas para invadir computadores por um PDF malicioso.

Na maioria dos leitores, o interpretador roda **no mesmo processo** da janela, com todos os
acessos dela: seus arquivos, a área de transferência, a rede. No CountPDFSimple, uma falha no
interpretador fica presa num processo que não consegue fazer quase nada.

```text
  Você                Janela (cps)                    Renderizador (cps-render)
   │                      │                                    │
   │  abre um PDF ──────▶ │  entrega só o arquivo já aberto ─▶ │  interpreta o PDF
   │                      │  (nunca o caminho)                 │  sem rede, sem arquivos,
   │                      │                                    │  sem executar programas
   │  ◀── página ──────── │  ◀── imagem em memória lacrada ─── │
   │                      │  confere tamanho e formato         │
```

## 2. As barreiras, uma a uma

### 2.1 Separação em processos

| Processo | O que faz | O que não pode |
|---|---|---|
| `cps` (janela) | abre o arquivo, mostra as páginas, confere tudo que recebe | nunca lê os bytes do PDF |
| `cps-render` (renderizador) | interpreta o PDF e desenha as páginas | abrir arquivos, usar a rede, executar programas, escrever em disco |
| `cps-voz` (voz interna, só Linux) | transforma texto em fala | o mesmo que o renderizador |

O renderizador recebe **o arquivo já aberto, só para leitura**, e nunca o caminho dele. Assim
não há como "pedir outro arquivo" ao sistema.

### 2.2 Trancas do sistema operacional

**No Linux**, o renderizador tranca a si mesmo **antes** de ler o primeiro byte do documento:

- **Landlock** (recurso do kernel): só pode ler as fontes do sistema e os dados do poppler;
  não escreve em lugar nenhum e não abre rede.
- **seccomp** (filtro de chamadas ao kernel): uma lista do que é permitido. Tentar executar um
  programa, criar conexão de rede ou depurar outro processo **mata o renderizador na hora**.
- **Higiene**: ambiente limpo (sem herdar variáveis da sessão), diretório `/`, sem privilégios
  novos, sem gerar *core dump*, limites de memória (2 GiB), CPU (300 s) e arquivos.

**No Windows**, a janela já cria o renderizador **preso**:

- **AppContainer menos privilegiado (LPAC)**, sem nenhuma permissão extra: não lê seus
  arquivos, não acessa a rede, não lê o registro.
- **Estação de janelas e desktop próprios**: não vê a sua tela, o teclado nem a área de
  transferência.
- **Job object**: um processo só, 2 GiB de memória, 300 s de CPU, proibido criar processos
  filhos.
- Mitigações do Windows ligadas (ASLR forçado, sem código gerado em tempo de execução, DLLs só
  de pastas confiáveis).

**Falha fechada:** se alguma tranca não puder ser aplicada, o renderizador **se recusa a abrir
o documento**. Ele não "tenta mesmo assim".

### 2.3 A volta: a janela desconfia do renderizador

O desenho assume o pior: e se o renderizador já tiver sido tomado por um PDF malicioso? Por isso
a janela trata tudo que vem dele como suspeito:

- as imagens chegam numa memória **lacrada** (no Linux, `memfd` com selos; no Windows, uma
  seção de memória que a janela **copia** antes de usar), para que o renderizador não troque o
  conteúdo depois da conferência;
- tamanho, largura, altura e formato são conferidos contra limites fixos antes de desenhar;
- cada mensagem tem tamanho máximo (64 KiB) e número de pedido; resposta fora do esperado
  encerra o renderizador;
- texto copiado passa por limpeza (sem caracteres de controle ou marcas invisíveis que enganem
  a leitura).

### 2.4 Conteúdo ativo nunca é executado

JavaScript, anexos, vídeo, áudio e 3D embutidos no PDF **não são executados nem abertos**. O
leitor só **avisa** que existem. A detecção combina o poppler com um detector próprio, que erra
de propósito para o lado do aviso: um PDF enorme e legítimo pode receber o aviso sem ter script.

### 2.5 Sem rede

O aplicativo não tem código de rede. Ele não baixa nada, não envia nada e não tem atualização
automática. Os idiomas extras da voz interna são instalados à mão pelo usuário e conferidos por
**SHA-384** contra uma lista embutida no programa: arquivo adulterado é recusado antes de ser
lido.

### 2.6 Privacidade

- A **telemetria é só local** (um arquivo na sua pasta de usuário), sem nome, caminho ou
  conteúdo de documento, e pode ser desligada.
- **Relatar problema** monta um texto para uma issue do GitHub, mostra o texto inteiro antes, e
  só abre o navegador se você clicar. Caminhos, nomes de usuário e conteúdo são removidos.
- A **doação Pix** é uma imagem e uma chave embutidas no programa; nenhuma conexão é feita.

### 2.7 Leitura em voz alta

- **Windows:** usa as vozes do próprio sistema (SAPI 5), sempre como texto puro: marcação no
  texto do PDF não vira comando para a voz.
- **Linux:** primeiro o `speech-dispatcher` do sistema (em modo texto puro); se não houver, a
  voz interna `cps-voz` (eSpeak NG), confinada como o renderizador. No Flatpak só a voz interna é
  usada, para o texto do PDF não sair do sandbox.

### 2.8 Instalação no Windows

O Windows do usuário pode ter malware. O leitor não consegue se defender de malware com
administrador (ninguém consegue), mas não facilita a vida do que não tem:

- instala em `C:\Program Files`, onde só administradores escrevem;
- ao iniciar, confere se a própria pasta ficou gravável pelo usuário e avisa se ficou;
- carrega DLLs só da própria pasta e do System32, nunca do diretório atual ou do `PATH`;
- apaga variáveis de ambiente que fariam o GTK carregar módulos de fora;
- o instalador vem com `SHA384SUMS` e `SHA3-512SUMS` para conferir o download. Ainda **não
  há assinatura de código**, então o Windows mostra o aviso do SmartScreen.

O poppler e as outras bibliotecas vão **dentro do instalador**. Uma versão nova do poppler não entra
sozinha no leitor instalado, então não pode quebrá-lo; pelo mesmo motivo, uma correção de segurança
só chega com um instalador novo. Ao montar o pacote, `conferir-dlls.sh` avisa quais bibliotecas estão
atrasadas. No Linux depende do pacote: `.deb`, `.tar.gz` e Arch usam o poppler do sistema, que a
distribuição atualiza; o Flatpak leva o próprio.

### 2.9 Linux gráfico (Wayland e X11)

Numa sessão Wayland, o leitor se desliga do X11 (o protocolo gráfico antigo, que permite um
programa espiar outros). Se o usuário precisar do X11, `CPS_PERMITIR_X11=1` desfaz isso. No
Flatpak, sem rede e sem acesso a pastas: os PDFs chegam pelo seletor de arquivos do sistema.

### 2.10 Senha de PDF

Quando o PDF exige senha, a janela a pede num campo de senha do GTK (que guarda o texto em memória
protegida) e a envia **só** ao renderizador, pelo mesmo canal privado do documento (no Linux, um
par de sockets sem nome; no Windows, um pipe anônimo herdado só pelo renderizador). Cuidados:

- nunca vai para disco, linha de comando, variável de ambiente, telemetria, barra de status nem
  **Relatar problema**; nem as mensagens de depuração mostram a senha;
- cada cópia que o leitor faz (campo, mensagem, buffers de envio e recepção) é **apagada com
  zeros** assim que deixa de ser usada. A janela não guarda a senha enquanto o documento está
  aberto: **Imprimir** e **Apresentação** pedem de novo;
- o poppler deixa as próprias cópias para trás. No Windows e no Linux, enquanto a senha é usada, todo
  bloco de memória que ele libera é zerado na hora, e a pilha é limpa no fim. O poppler não é
  alterado;
- o campo de senha do GTK esvazia o texto sem apagar os bytes. O leitor o sobrescreve inteiro antes de
  fechar o diálogo, e também zera o que o GTK libera enquanto o diálogo existe, inclusive com a senha
  à mostra pelo olho;
- senha errada derruba o renderizador e a próxima tentativa sobe um novo, limpo; depois de cinco
  erros o leitor desiste;
- no Linux, antes de o diálogo aparecer, a interface se marca como não depurável: outros programas do
  usuário deixam de poder ler a memória dela (e o sistema não grava `core dump` dela);
- no Windows, a janela e o renderizador ficam fechados aos outros programas da mesma conta desde o
  início: eles não leem nem alteram a memória, não injetam código e não controlam as threads. Outra
  pessoa logada no mesmo computador não consegue nem encerrar o leitor;
- no Windows, enquanto o olho mostra a senha, a janela não aparece em captura, gravação nem
  compartilhamento de tela;
- no Windows, com o cursor no campo da senha, o leitor recebe a tecla antes dos programas que registram
  o teclado e não a repassa. Fora do campo, tudo segue normal, e a proteção não é ligada com as Teclas
  de Aderência ou de Filtro, que precisam ver cada tecla;
- no Windows, a senha que espera a impressão ou a apresentação fica cifrada na memória, com uma chave
  do próprio Windows, e só é aberta no instante do uso;
- se uma dessas proteções não puder ser ligada, o leitor avisa na janela;
- a conversão da senha para o formato dos PDFs antigos (Latin-1) é preparada **antes** do
  confinamento (Linux) ou logo antes de abrir (Windows), sem abrir exceções nas trancas;
- a partir do poppler 26.05, uma senha que não pode ser convertida derruba o poppler; o leitor
  confere isso antes e recusa a senha com uma mensagem própria, em vez de deixar o processo cair.

O que fica de fora está em [Limites conhecidos](#4-limites-conhecidos).

## 3. Como foi verificado

Em resumo, sem números que mudam a cada versão:

- **Sondas de fuga.** O próprio renderizador, já trancado, tenta ler `/etc/passwd`, listar
  pastas, criar arquivo, mudar permissão, executar programa, abrir rede, mandar sinal ao pai e
  marcar memória como executável. No Windows também tenta ler o registro, capturar a tela,
  instalar gancho de teclado, ler a área de transferência e acessar caminhos de rede. **Todas
  precisam falhar** para o teste passar.
- **Teste do lado oposto.** A mesma página é desenhada com e sem as trancas e o resultado tem
  de ser idêntico, para provar que a tranca não está escondendo um problema (fonte faltando, por
  exemplo).
- **PDFs hostis.** Dezenas de PDFs maliciosos ou corrompidos feitos para o projeto (bombas de
  compressão, recursão, links para servidores de rede, imagens com cabeçalho falso) são abertos
  pelo renderizador real; o teste exige que nenhuma conexão aconteça e que nada passe dos
  limites. No Windows, milhares de variações corrompidas deles também passam pelo renderizador
  trancado.
- **Fuzzing.** Milhões de entradas aleatórias contra o decodificador de mensagens, o
  renderizador e o detector de JavaScript, sem travamento.
- **Revisões e auditorias** por camadas (estática, dependências, memória, entradas hostis,
  permissões, esgotamento de recursos, build). As falhas achadas foram corrigidas com teste de
  regressão.
- **Ferramentas de rotina:** `clippy` sem avisos, `cargo audit` e `cargo deny` sem
  vulnerabilidades conhecidas nas dependências Rust, pacotes `.deb` e `.tar.gz` reprodutíveis.
- **Testes de pacote** em Debian, Arch e Flatpak limpos: instalar, abrir, ler em voz alta e
  remover sem deixar resto.

## 4. Limites conhecidos

O que **não** está resolvido, dito sem rodeios:

| Limite | O que significa na prática |
|---|---|
| Fuzzing sem AddressSanitizer dentro do poppler | o sanitizer cobre o código Rust e as chamadas dele ao poppler, que vem compilado pela distribuição; uma corrupção de memória silenciosa dentro do poppler pode passar |
| Bibliotecas do sistema (poppler, GLib, fontconfig) | falhas nelas são corrigidas pela distribuição ou por uma nova versão do instalador; o isolamento reduz o dano, não o elimina |
| A janela usa GTK, Pango e HarfBuzz sem isolamento | o texto do documento chega a eles (busca, seleção, área de transferência); é pouco, mas existe |
| O renderizador ainda vê metadados de arquivos | um renderizador tomado descobre se um caminho existe e seu tamanho, mas não lê o conteúdo e não tem rede para enviar |
| Leitores de tela no Windows | o GTK do Windows não expõe a interface ao Narrador/NVDA; o botão "Ler em voz alta" cobre o texto do documento |
| Instalador do Windows sem assinatura de código | só o hash prova que o arquivo não foi trocado, e só se você o pegar da página oficial |
| Traduções sem revisão de falante nativo | podem ter termos estranhos |
| Ainda não abre links nem sumário | recursos futuros; links serão classificados antes de qualquer ação |
| Senha à mostra (ícone de olho) no Linux | no Wayland, o GTK envia o texto visível ao compositor, para o teclado virtual ou método de entrada; a memória desses programas está fora do alcance do leitor |
| Linux com outro alocador de memória (`LD_PRELOAD`) | o leitor funciona, mas a limpeza pode não ser completa: com o jemalloc, sobraram cópias de uma senha longa no renderizador |
| Senha durante a impressão | fica na memória da janela (cifrada no Windows) enquanto a pré-visualização ou a impressão estiver aberta, para religar o renderizador se ele cair; some ao fechar |
| Senha e memória de troca (swap) | as cópias do leitor são apagadas depois do uso, mas não são travadas na RAM; o sistema pode ter levado alguma ao swap antes disso |
| Windows: captura do teclado | a proteção vale só no campo da senha e não segura administrador, driver nem teclado adulterado; um programa que dispute a vez com o leitor durante a digitação ainda pode pegar alguma tecla |
| Windows: digitação em chinês, japonês e coreano | a proteção do teclado não foi testada com os métodos de entrada desses idiomas |
| Windows: captura da tela | sair das capturas é um pedido ao Windows, que a Microsoft não apresenta como garantia; não impede uma foto do monitor |
| Windows: copiar a senha à mostra | Ctrl+C com o olho ligado leva a senha à área de transferência, onde outros programas e o histórico do Windows a veem |
| Windows: instante inicial | um programa que abra o processo nas primeiras frações de segundo, antes de a proteção entrar, mantém o acesso que conseguiu; o mesmo vale para cada thread nova, no instante entre ela nascer e receber a proteção |
| Senhas fora do alfabeto latino | com poppler 26.05 ou mais novo (Windows, Flatpak, Arch) senhas com caracteres acima de U+00FF não são aceitas, por uma falha do poppler; com versões anteriores (Debian, Ubuntu) funcionam |
| Restrições do dono (imprimir, copiar) | como em outros leitores livres, não são impostas; elas não são proteção real, porque o arquivo abre sem senha |

## 5. Encontrou um problema?

Siga a [política de segurança](../SECURITY.md) e **não abra uma issue pública** para falhas de
segurança.

## 6. Para aprofundar

- [Modelo de segurança](manual/src/seguranca/modelo.md) e
  [Vetores de ataque em PDF](manual/src/seguranca/vetores.md), no manual.
- [Arquitetura](manual/src/desenvolvimento/arquitetura.md): protocolo, memória lacrada e
  confinamento em detalhe.
- [Guia de revisão para IA](revisao-por-ia.md): o mapa completo para quem quer auditar o código.
