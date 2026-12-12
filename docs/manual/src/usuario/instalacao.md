# Instalação

Há três caminhos. Os requisitos completos e as distribuições testadas estão em
[Requisitos e compatibilidade](../sistema/requisitos.md).

| Caminho | Para quem | Precisa de |
|---|---|---|
| [Pacote `.deb`](#pacote-deb) | Ubuntu 24.04+, Debian 13 | `apt` |
| [Binário pronto (`.tar.gz`)](#binário-pronto-targz) | qualquer distro com glibc 2.39+ (Fedora 40+, Arch, openSUSE Tumbleweed…) | GTK 4, libadwaita e poppler-glib da distro |
| [Código-fonte](#a-partir-do-código-fonte) | outras arquiteturas, glibc mais antiga, quem quer compilar | Rust 1.99 e cabeçalhos de desenvolvimento |

Os binários prontos ficam na página **Releases** do repositório, para `x86_64` e `aarch64`
(arm64), sempre acompanhados de um `SHA256SUMS`.

## Conferir o download

Antes de instalar, confira na pasta onde estão os arquivos baixados:

```bash
sha256sum -c SHA256SUMS --ignore-missing
```

A linha do seu arquivo tem de terminar em `OK`. Quando o repositório for público, cada release
também traz uma atestação de proveniência (Sigstore), que prova que o arquivo foi gerado pelo
workflow de release do projeto a partir de um commit específico:

```bash
gh attestation verify countpdfsimple-0.1.0-linux-x86_64.tar.gz --repo Vini20-foss/CountPDFSimple
```

## Pacote `.deb`

```bash
sudo apt install ./countpdfsimple_0.1.0_amd64.deb      # arm64: countpdfsimple_0.1.0_arm64.deb
```

O `apt` instala sozinho as dependências (GTK 4, libadwaita, poppler-glib). Os arquivos vão para
`/usr/bin/cps` e `/usr/libexec/countpdfsimple/cps-render`. Para remover:
`sudo apt remove countpdfsimple`.

## Binário pronto (`.tar.gz`)

```bash
tar xzf countpdfsimple-0.1.0-linux-x86_64.tar.gz
cd countpdfsimple-0.1.0-linux-x86_64
./install.sh --verificar          # confere se as bibliotecas do sistema estão presentes
```

Depois escolha uma forma:

```bash
./bin/cps documento.pdf           # experimentar sem instalar nada
./install.sh --usuario            # só para você, em ~/.local (sem sudo)
sudo ./install.sh                 # para todos, em /usr/local
```

Para remover, use `./install.sh --usuario --remover` ou `sudo ./install.sh --remover`. O
`install.sh` copia e apaga só os arquivos listados em `MANIFESTO`.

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
