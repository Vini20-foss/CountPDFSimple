# Selecionar, copiar e buscar

## Selecionar texto

Com o **modo mão desligado** (o padrão), arraste com o botão esquerdo sobre o texto. Um retângulo
azul acompanha o gesto. Ao soltar, o renderizador extrai o texto da área, a interface o valida e o
rodapé mostra um resumo.

`Esc` ou um clique simples limpam a seleção.

## Copiar

Use `Ctrl+C`, o botão de copiar no topo ou **botão direito → Copiar**. Se você copiar antes de o
texto chegar, a cópia acontece assim que ele chegar.

Antes de ir para a área de transferência, o texto é **higienizado**: caracteres de controle e
marcas de direção bidirecional (usadas para disfarçar texto) são removidos.

Se a área não tiver texto (página escaneada ou só desenho), o rodapé diz **nenhum texto na área
selecionada**. O rodapé mostra só o começo da seleção, sem caracteres invisíveis.

## Ler em voz alta

Para quem tem baixa visão ou prefere ouvir: selecione o texto e use **botão direito → Ler em voz
alta** ou `Ctrl+Shift+U`. O texto é lido pela voz do próprio sistema, sem internet: no Windows,
a mesma do Narrador, sem programa extra; no Linux, o **speech-dispatcher**, a mesma do leitor de
tela Orca (veja [No Linux](#no-linux), logo abaixo).

![Botão direito sobre a seleção: Copiar, Ler em voz alta, Limpar seleção](../imagens/windows/ler-em-voz-alta.png)

- `Ctrl+Shift+U` de novo ou `Esc` param a leitura; uma seleção nova também para.
- O rodapé mostra **lendo em voz alta**, depois **leitura concluída**.

  ![Rodapé durante a leitura em voz alta](../imagens/windows/lendo-em-voz-alta.png)

- O texto passa pela mesma higienização da cópia e vai à voz **sempre como texto puro**: marcações
  de fala (SSML), que poderiam mandar a voz tocar um arquivo ou endereço, nunca são interpretadas.
  Seleções muito longas são lidas até 20 000 caracteres.
- A voz, a velocidade e o volume são os escolhidos em **Configurações do Windows → Hora e idioma
  → Fala**. Se nenhuma voz estiver instalada, o rodapé diz **a voz do Windows não está
  disponível**.

A janela do leitor em si ainda não é lida pelo Narrador ou por outros leitores de tela: o GTK no
Windows não expõe a interface para eles (R-56).

### No Linux

A leitura em voz alta no Linux tem **duas camadas**: primeiro a **voz do sistema**, pelo
**speech-dispatcher** (o serviço de voz do desktop, o mesmo do leitor de tela Orca); se ele não
estiver disponível ou falhar, o leitor usa a **voz interna do aplicativo** (`cps-voz`, confinada).
Muitas instalações de desktop já trazem o speech-dispatcher (o Ubuntu traz, junto com o Orca);
outras não. Se a voz do sistema não estiver disponível, o leitor tenta a voz interna. Se nenhuma
das duas puder ler, o rodapé mostra **nenhuma voz do sistema encontrada (instale o
speech-dispatcher)**; instale o serviço e uma voz:

| Distribuição | Comando |
|---|---|
| Ubuntu, Debian, Mint | `sudo apt install speech-dispatcher speech-dispatcher-espeak-ng` |
| Fedora | `sudo dnf install speech-dispatcher speech-dispatcher-espeak-ng` |
| Arch, Manjaro | `sudo pacman -S speech-dispatcher espeak-ng` |

Depois, confira fora do leitor, num terminal:

```bash
spd-say "teste de voz"
```

Se ouvir a frase, o leitor também vai ler. Não precisa reiniciar o computador nem o leitor; se o
serviço não estiver rodando, o leitor o inicia na primeira leitura.

- **Voz, idioma, velocidade e volume** são os do speech-dispatcher, para todos os programas. Para
  mudar: `spd-conf` (no Ubuntu e Debian vem no pacote `python3-speechd`) ou o arquivo
  `~/.config/speech-dispatcher/speechd.conf`. O espeak-ng já traz vozes de dezenas de idiomas,
  português incluído; vozes mais naturais existem como outros módulos do speech-dispatcher, nos
  pacotes da sua distribuição.
- O leitor **só conversa com o serviço do próprio usuário**, por um arquivo de comunicação local
  (socket em `$XDG_RUNTIME_DIR/speech-dispatcher/`). Um serviço configurado para rede
  (`SPEECHD_ADDRESS=inet_socket:…`) é recusado: o texto do documento não sai da máquina.
- Parar (`Esc`, `Ctrl+Shift+U` ou fechar o leitor) cala **só a leitura do CountPDFSimple**: a fala
  do leitor de tela, se você usa um, continua.

#### Voz interna (sem speech-dispatcher)

Sem o speech-dispatcher, o leitor usa a **voz interna**, se ela estiver instalada: o motor
espeak-ng roda num processo separado, sem rede e sem acesso aos seus arquivos, e o som sai pelo
GTK (precisa de `libgtk-4-media-gstreamer` e `gstreamer1.0-plugins-good` no Ubuntu e Debian).

A voz interna é a **segunda camada** da leitura: entra quando o speech-dispatcher não está
disponível ou quando **Usar sempre a voz interna** está ligado. Ela vem em todos os pacotes do
Linux (`.deb`, Arch, Flatpak e `.tar.gz`; veja [Instalação](instalacao.md)), sempre com
**português e inglês** por padrão. Os pacotes de idioma extras ficam na página **Releases** do
repositório, junto do `SHA384SUMS`: espanhol, russo, chinês, árabe, hindi, coreano e japonês são
**pacotes à parte**, um arquivo por idioma: `cps-voz-<código>-<versão>.cpsvoz`, por exemplo
`cps-voz-ru-1.52.0.cpsvoz`, instalados manualmente pelo menu ou copiados para a pasta de pacotes.

No menu (☰) → **Leitura em voz alta**:

- **Usar sempre a voz interna**: não tenta o speech-dispatcher. Desligado por padrão. No
  Flatpak a camada do sistema não é acessível (o sandbox não expõe o speech-dispatcher), então a
  voz interna é usada diretamente e a opção não aparece.
- **Idioma da voz interna**: **Automático** escolhe por frase pela escrita do texto (cirílico →
  russo, árabe, devanágari → hindi, hangul → coreano, kana → japonês, ideogramas → chinês). A
  escrita latina não separa português, inglês e espanhol: vale o idioma da interface (ou
  português). Para ler um texto em inglês com a interface em português, escolha **English**.

- **Instalar idioma…**: escolha o `.cpsvoz` baixado. O leitor confere o arquivo antes de
  abrir (veja abaixo) e o guarda na pasta de pacotes; a próxima leitura já usa o idioma.
- **Vozes…**: mostra a voz em uso, os idiomas que a voz interna tem e os que faltam, os pacotes
  recusados com o motivo, a pasta dos pacotes e onde baixar.

Também dá para instalar pelo terminal, copiando o arquivo para a pasta de pacotes:

```bash
mkdir -p ~/.local/share/CountPDFSimple/vozes
```

```bash
cp ~/Downloads/cps-voz-ru-1.52.0.cpsvoz ~/.local/share/CountPDFSimple/vozes/
```

No Flatpak o sandbox não expõe o speech-dispatcher: a primeira camada (voz do sistema) não é
acessível e o app usa diretamente a voz interna, que já traz português e inglês. Os demais
idiomas continuam como pacotes `.cpsvoz` manuais em **Leitura em voz alta → Instalar idioma…**
(seletor do sistema via portal); a pasta é
`~/.var/app/org.countpdfsimple.CPS/data/CountPDFSimple/vozes`.

**Como o pacote é conferido.** Cada versão do leitor traz embutido o SHA-384 de cada pacote da
versão da voz que ele usa. O arquivo inteiro é conferido **antes** de qualquer parte dele ser
lida; se não bater, é recusado, e nada dele chega ao motor. Isso protege contra download errado,
corrompido ou alterado no caminho. Não protege contra um programa que já roda com a sua conta:
esse já pode mais do que a voz confinada. O nome do arquivo não decide nada; ele só serve para
dizer que um pacote recusado é de outra versão. Para conferir à mão, compare com o `SHA384SUMS`
publicado junto dos pacotes:

```bash
sha384sum cps-voz-ru-1.52.0.cpsvoz
```

Os pacotes são presos à versão da voz: quando uma versão nova do leitor trocar a versão da voz,
os pacotes antigos aparecem como recusados em **Vozes…** e é preciso baixar os novos. Ao ler, o
leitor junta a voz instalada com os pacotes válidos numa pasta própria em
`~/.cache/CountPDFSimple/vozes/`, só de leitura; apagar essa pasta é seguro (ela é refeita).

O leitor procura a pasta da voz (`espeak-ng-data`, a que tem o arquivo `phontab`), nesta ordem:

1. `<prefixo>/share/countpdfsimple/voz/espeak-ng-data`, ao lado de onde o leitor está instalado
   (`/usr` nos pacotes `.deb` e Arch, `/app` no Flatpak);
2. `~/.local/share/countpdfsimple/voz/espeak-ng-data`;
3. `/usr/local/share/countpdfsimple/voz/espeak-ng-data`.

| Mensagem no rodapé | O que fazer |
|---|---|
| a voz interna não está instalada | instale o speech-dispatcher (acima) ou a voz interna |
| falta o idioma … para a voz interna — trecho pulado | instale o pacote desse idioma (**Instalar idioma…**); o resto do texto é lido |
| não é um pacote de idioma da versão … | o arquivo está corrompido, foi alterado ou não é um pacote nosso: baixe de novo |
| o pacote … é da versão … da voz; este leitor usa a … | baixe o pacote da versão que a mensagem diz |
| arquivo grande demais para um pacote de idioma | não é um pacote de idioma (o maior, o russo, tem 8,1 MiB) |
| não foi possível tocar o áudio | instale `libgtk-4-media-gstreamer` e `gstreamer1.0-plugins-good` |
| a voz interna parou | o processo da voz terminou; peça a leitura de novo |

## Mover a página com a seleção ativa

O botão esquerdo seleciona; para mover o documento:

- segure `Shift` e arraste; **ou**
- arraste com o botão do meio; **ou**
- ative o **modo mão** (ícone de mouse no topo). Desative para voltar a selecionar.

## Buscar

![Busca com páginas e ocorrências destacadas](../imagens/windows/busca.png)

1. Abra o painel lateral e o campo de busca com `Ctrl+F` (ou `Ctrl+B`/`F9` e clique no campo).
2. Digite o termo. A busca começa após uma pausa de 250 ms ou com `Enter`; o ✕ limpa.
3. As páginas com ocorrências ficam com **destaque âmbar** no painel, e o rótulo da miniatura
   mostra `pág. N • X achado(s)`.
4. Clique numa página destacada para ir até ela. As ocorrências aparecem com um retângulo âmbar
   sobre o texto.

A busca ignora acentos e diacríticos, vai uma página por pedido e é cancelada quando você digita
um termo novo. Termos acima de 256 bytes são recusados. O termo **nunca** é gravado em disco,
nem na telemetria.
