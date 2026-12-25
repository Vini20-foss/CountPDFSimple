# Instalação

Os requisitos completos e os sistemas testados estão em
[Requisitos e compatibilidade](../sistema/requisitos.md).

| Caminho | Para quem | Precisa de |
|---|---|---|
| [Instalador do Windows](#windows) | Windows 11, 64 bits (o Windows 10 1809 ou mais novo é aceito, mas não é mais testado) | uma conta de administrador, uma vez |
| [Pacote `.deb`](#pacote-deb) | Ubuntu 24.04+, Debian 13 | `apt` |
| [Arch Linux](#arch-linux) | Arch e derivados | `pacman` (pacote pronto) ou `makepkg` (compila na sua máquina) |
| [Flatpak](#flatpak) | qualquer distro com Flatpak | `flatpak` (arquivo `.flatpak` do Release; ainda não está no Flathub) |
| [Binário pronto (`.tar.gz`)](#binário-pronto-targz) | qualquer distro com glibc 2.39+ (Fedora 40+, Arch, openSUSE Tumbleweed…) | GTK 4, libadwaita e poppler-glib da distro |
| [Código-fonte](#a-partir-do-código-fonte) | outras arquiteturas, glibc mais antiga, quem quer compilar | Rust 1.99 e cabeçalhos de desenvolvimento |

Os binários prontos ficam na página **Releases** do repositório, para `x86_64` e `aarch64`
(arm64), sempre acompanhados de um `SHA256SUMS`. Lá também ficam os pacotes de idioma da voz
interna (`cps-voz-<código>-<versão>.cpsvoz`) e o `SHA384SUMS` deles; veja
[Ler em voz alta](selecao-e-busca.md#ler-em-voz-alta).

Todos os pacotes do Linux (`.deb`, Arch, Flatpak, `.tar.gz`) trazem a **voz interna** com
português e inglês, usada quando o sistema não tem o speech-dispatcher.

## Windows

Baixe da página **Releases** três arquivos: `CountPDFSimple-<versão>-instalador-x64.exe`,
`SHA384SUMS` e `SHA3-512SUMS`.

### 1. Conferir o instalador antes de abrir

O hash é a impressão digital do arquivo: se um único byte mudar no caminho (download
corrompido ou arquivo trocado por alguém), o hash muda por completo. No PowerShell, na pasta do
download:

```powershell
(Get-FileHash .\CountPDFSimple-0.1.1-instalador-x64.exe -Algorithm SHA384).Hash.ToLower()
Get-Content .\SHA384SUMS
```

As duas linhas têm de começar pela mesma sequência de 96 letras e números. Se forem diferentes,
**não abra** o instalador: apague-o e baixe de novo pela página oficial.

O SHA-384 é da família SHA-2, com margem de segurança grande mesmo contra computadores quânticos
(o melhor ataque quântico conhecido reduz a força à metade: continua acima de 190 bits). Quem
quiser uma segunda conferência, de outra família (SHA-3), pode usar o `SHA3-512SUMS`. Precisa do
PowerShell 7.4 ou mais novo (`pwsh`) e de um Windows com SHA-3 (Windows 11 24H2 ou mais novo):

```powershell
[Security.Cryptography.SHA3_512]::IsSupported    # tem de responder True
[Convert]::ToHexString([Security.Cryptography.SHA3_512]::HashData(
    [IO.File]::ReadAllBytes("$PWD\CountPDFSimple-0.1.1-instalador-x64.exe"))).ToLower()
Get-Content .\SHA3-512SUMS
```

Se responder `False`, o seu Windows não tem SHA-3; a conferência pelo SHA-384 já basta.

> O instalador ainda não tem assinatura digital de código. Por isso, nos primeiros downloads, o
> Windows pode mostrar "O Windows protegeu o computador". Depois de conferir o hash, clique em
> **Mais informações → Executar assim mesmo**.

### 2. Instalar

Abra o instalador e aceite o pedido de administrador. Ele instala em
`C:\Program Files\CountPDFSimple`, uma pasta que só administradores podem alterar: assim nenhum
outro programa sem permissão consegue trocar o leitor. Por isso não dá para escolher outra pasta.

Na tela **Tarefas adicionais** você escolhe:

| Opção | Já vem marcada? |
|---|---|
| Atalho no menu Iniciar | sim |
| Atalho na área de trabalho | não |
| Mostrar o CountPDFSimple em "Abrir com" para arquivos PDF | sim |

Nenhuma delas muda o seu leitor padrão de PDF. Para usar o CountPDFSimple como padrão, escolha-o em
**Configurações → Aplicativos → Aplicativos padrão**, ou clique com o botão direito num PDF →
**Abrir com → Escolher outro aplicativo** e marque "Sempre".

Para atualizar, rode o instalador da versão nova por cima: os arquivos da anterior são apagados
antes, e as suas preferências ficam.

### A primeira abertura demora alguns segundos

Logo depois de instalar ou atualizar, a primeira vez que o leitor abre e mostra um PDF pode levar
alguns segundos a mais. **É esperado, inofensivo e não se repete.** Nessa primeira vez:

- o antivírus do Windows (Microsoft Defender ou outro) verifica cada arquivo novo do leitor antes
  de deixá-lo rodar, e o renderizador carrega dezenas de bibliotecas;
- nada disso está na memória do Windows ainda, então tudo vem do disco;
- o renderizador roda isolado, num processo separado sem acesso aos seus arquivos e sem rede, e
  esse processo é preparado pela primeira vez.

Nas aberturas seguintes os arquivos já foram verificados e estão na memória, e o PDF abre na hora.

O leitor ajuda de duas formas:

- se você abre o leitor sem documento, ele já prepara o renderizador isolado em segundo plano
  enquanto você escolhe o PDF;
- se a abertura passa de 4 segundos, a barra de status avisa que é a primeira abertura depois de
  instalar e que é normal. A janela continua respondendo enquanto isso.

Não dá para pular essa espera com segurança: ela vem justamente da verificação do antivírus e do
isolamento do renderizador, e desligar qualquer um dos dois deixaria o leitor menos protegido.
O leitor espera até 60 segundos na primeira abertura. Se passar disso, ele mostra "o renderizador
não respondeu" e você pode abrir o documento de novo, que dessa vez é rápido. Se a demora se
repetir em toda abertura, use **Relatar problema**.

Abra o leitor pelo atalho, nunca com "Executar como administrador": como administrador ele não
abre documentos, por segurança.

### Idioma

O CountPDFSimple usa o idioma do Windows. Há tradução para português do Brasil, inglês, espanhol,
chinês simplificado, russo, coreano, japonês, árabe e hindi; em qualquer outro idioma ele abre em
inglês. Para escolher outro, use o botão **Aparência** (ou o menu ☰) → **Idioma**; cada idioma
aparece escrito nele mesmo. A troca vale na próxima vez que o leitor for aberto.

| Árabe (da direita para a esquerda) | Japonês, com o tema escuro |
|---|---|
| ![Interface em árabe](../imagens/windows/idioma-arabe.png) | ![Interface em japonês](../imagens/windows/idioma-japones.png) |

### 3. Desinstalar

**Configurações → Aplicativos → Aplicativos instalados → CountPDFSimple → Desinstalar.** Os
arquivos do programa, os atalhos e o "Abrir com" saem. As suas preferências e a telemetria local,
em `%LOCALAPPDATA%\CountPDFSimple`, ficam; apague essa pasta se quiser.

### Se aparecer um aviso amarelo no topo da janela

"Esta cópia do CountPDFSimple está numa pasta que outros programas podem alterar" quer dizer que o
leitor está rodando de um lugar desprotegido (uma cópia da pasta, por exemplo). Desinstale essa
cópia e use o instalador oficial. "O CountPDFSimple está aberto como administrador": feche e abra
de novo pelo atalho, sem "Executar como administrador".

## Conferir o download (Linux)

Antes de instalar, confira na pasta onde estão os arquivos baixados:

```bash
sha256sum -c SHA256SUMS --ignore-missing
```

A linha do seu arquivo tem de terminar em `OK`.

Os pacotes gerados pelo workflow de release também têm uma atestação de proveniência (Sigstore),
que prova de qual commit o arquivo saiu. Na 0.1.1 são só os de **ARM** (`arm64` e `aarch64`); nos
outros o comando abaixo responde que não achou atestação, e a conferência é pelo hash:

```bash
gh attestation verify countpdfsimple_0.1.1_arm64.deb --repo Vini20-foss/CountPDFSimple
```

## Pacote `.deb`

```bash
sudo apt install ./countpdfsimple_0.1.1_amd64.deb      # arm64: countpdfsimple_0.1.1_arm64.deb
```

O `apt` instala sozinho as dependências (GTK 4, libadwaita, poppler-glib) e, como recomendados, o
speech-dispatcher (voz do sistema) e o GStreamer que toca a voz interna
(`libgtk-4-media-gstreamer`, `gstreamer1.0-plugins-good`). Os arquivos vão para `/usr/bin/cps`,
`/usr/libexec/countpdfsimple/` (`cps-render` e `cps-voz`) e
`/usr/share/countpdfsimple/voz/`. Para remover: `sudo apt remove countpdfsimple`.

## Arch Linux

Com o pacote pronto da página **Releases** (só `x86_64`), o `pacman` instala as dependências:

```bash
sudo pacman -Syu
sudo pacman -U ./countpdfsimple-0.1.1-1-x86_64.pkg.tar.zst
```

Para compilar na sua máquina, o `PKGBUILD` fica em `empacotamento/arch/` no código-fonte. Ele baixa a versão marcada (tag) do
Git, compila e gera um pacote do pacman:

```bash
git clone https://github.com/Vini20-foss/CountPDFSimple.git
cd CountPDFSimple/empacotamento/arch
makepkg -si
```

O `-s` instala as dependências de compilação (Rust, cmake, git, librsvg) e o `-i` instala o
pacote. Os arquivos vão para `/usr/bin/cps`, `/usr/lib/countpdfsimple/` e
`/usr/share/countpdfsimple/voz/`. A voz interna já vem no pacote e `gst-plugins-good` é
dependência obrigatória (instalada automaticamente). Opcionais, só para a voz do sistema:
`speech-dispatcher` e `espeak-ng`:

```bash
sudo pacman -S --needed --asdeps speech-dispatcher espeak-ng
```

Se antes você instalou pelo `.tar.gz` com `./install.sh --usuario`
ou com `make install` (padrão `~/.local`), remova essa instalação primeiro
(`./install.sh --usuario --remover` ou `make uninstall`): o `~/.local/bin/cps` viria antes do
`/usr/bin/cps` no `PATH`.

Para remover: `sudo pacman -Rns countpdfsimple`.

## Flatpak

Enquanto o leitor não está no Flathub, baixe da página **Releases** o arquivo
`countpdfsimple-<versão>-x86_64.flatpak` (ou `-aarch64`), confira-o pelo `SHA256SUMS` e instale.
O Flatpak baixa sozinho o GNOME 51 do Flathub (cerca de 1 GB, uma vez, compartilhado com outros
aplicativos GNOME):

```bash
flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
```

```bash
flatpak install --user ./countpdfsimple-0.1.1-x86_64.flatpak
```

```bash
flatpak run org.countpdfsimple.CPS
```

Para compilar você mesmo, o manifesto está em `empacotamento/flatpak/` (veja
[Empacotamento](../sistema/empacotamento.md#flatpak)).

O Flatpak roda sem rede e sem acesso às suas pastas: os PDFs chegam pelo seletor de arquivos e
pelo "Abrir com" do gerenciador de arquivos. A leitura em voz alta usa **só a voz interna**
(o sandbox não fala com o speech-dispatcher). Os idiomas extras entram por
**Leitura em voz alta → Instalar idioma…**. Para remover: `flatpak uninstall --user org.countpdfsimple.CPS`. O arquivo `.flatpak` não é
atualizado sozinho: para a versão nova, baixe e instale o arquivo novo.

## Binário pronto (`.tar.gz`)

```bash
tar xzf countpdfsimple-0.1.1-linux-x86_64.tar.gz
cd countpdfsimple-0.1.1-linux-x86_64
./install.sh --verificar          # confere se as bibliotecas do sistema estão presentes
```

Depois escolha uma forma:

```bash
./bin/cps documento.pdf           # experimentar sem instalar nada
./install.sh --usuario            # só para você, em ~/.local (sem sudo)
sudo ./install.sh                 # para todos, em /usr/local
```

Para remover, use `./install.sh --usuario --remover` ou `sudo ./install.sh --remover`. O
`install.sh` copia e apaga só os arquivos listados em `MANIFESTO`. Para tocar a voz interna,
instale também o GStreamer da distro (Debian/Ubuntu: `libgtk-4-media-gstreamer` e
`gstreamer1.0-plugins-good`; Fedora: `gstreamer1-plugins-good`; Arch: `gst-plugins-good`).

Se o `--verificar` acusar bibliotecas ausentes, instale-as pela distro:

| Distro | Comando |
|---|---|
| Fedora | `sudo dnf install gtk4 libadwaita poppler-glib` |
| Arch | `sudo pacman -S gtk4 libadwaita poppler-glib` |
| openSUSE | `sudo zypper install libgtk-4-1 libadwaita-1-0 libpoppler-glib8` |
| Debian/Ubuntu | `sudo apt install libgtk-4-1 libadwaita-1-0 libpoppler-glib8t64` |

O pacote é **realocável**: dá para extraí-lo em `/opt/countpdfsimple` e criar um link
`/usr/local/bin/cps`. O `cps` acha o renderizador em `../libexec/countpdfsimple/` relativo ao
executável real, mesmo chamado por um link simbólico.

> Por que não um binário estático único, como em alguns servidores? Um aplicativo gráfico precisa
> usar o GTK, as fontes e os temas do seu sistema. Embutir tudo daria um arquivo enorme que
> ignoraria o tema e as correções de segurança da distro. Por isso os binários são compilados no
> Ubuntu 24.04, a base mais antiga suportada, e usam as bibliotecas da sua distro.

## A partir do código-fonte

### 1. Dependências

**Debian 13 / Ubuntu 24.04 ou mais novo**

```bash
sudo apt install build-essential pkg-config libgtk-4-dev libadwaita-1-dev \
    libpoppler-glib-dev libcairo2-dev librsvg2-bin desktop-file-utils
```

**Arch Linux**

```bash
sudo pacman -S --needed base-devel gtk4 libadwaita poppler-glib cairo librsvg rustup
```

**Rust ≥ 1.99** (edition 2024). O `rustc` empacotado no Debian 13 é o 1.85, antigo demais; use o
do `trixie-backports` ou o [rustup](https://rustup.rs):

```bash
rustup toolchain install 1.99
```

### 2. Instalar para o seu usuário (sem root)

```bash
git clone https://github.com/Vini20-foss/CountPDFSimple.git
cd CountPDFSimple
make install
```

Isso compila em modo release e instala:

| Arquivo | Destino |
|---|---|
| interface | `~/.local/bin/cps` |
| renderizador | `~/.local/libexec/countpdfsimple/cps-render` |
| atalho do menu | `~/.local/share/applications/org.countpdfsimple.CPS.desktop` |
| ícones | `~/.local/share/icons/hicolor/{16x16…512x512,scalable}/apps/` |

### Com a voz interna

A voz interna (motor eSpeak NG confinado, português e inglês) precisa de `git` e `cmake` para
compilar o motor:

```bash
make voz
make install VOZ=1
```

O `make voz` compila o motor uma vez e gera a base e os pacotes de idioma em
`target/voz-pacotes/`; os `.cpsvoz` de lá são os mesmos, byte a byte, que os publicados no
Release.

### 3. Rodar sem instalar

```bash
cargo build --release
./target/release/cps documento.pdf
```

O `cps` acha o `cps-render` ao lado dele em `target/release/`.

### Desinstalar

```bash
make uninstall
```

> `~/.local/bin` pode não estar no `PATH` do terminal. Abra pelo menu de aplicativos ou chame
> `~/.local/bin/cps`.

## Tornar o leitor padrão para PDF (opcional)

```bash
xdg-mime default org.countpdfsimple.CPS.desktop application/pdf
```

Para voltar ao leitor anterior, repita o comando com o `.desktop` dele (por exemplo,
`org.gnome.Evince.desktop`).
