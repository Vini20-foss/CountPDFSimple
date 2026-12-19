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

No Linux a leitura usa o **speech-dispatcher**, o serviço de voz do desktop. Muitas instalações
de desktop já o trazem (o Ubuntu traz, junto com o leitor de tela Orca); outras não. Se o rodapé
mostrar **nenhuma voz do sistema encontrada (instale o speech-dispatcher)**, instale o serviço e
uma voz:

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
