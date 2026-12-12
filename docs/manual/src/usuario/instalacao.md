# Instalação

Ainda não há pacotes prontos (`.deb`, Arch, Flatpak): a instalação é a partir do código-fonte.
Os requisitos completos e as distribuições testadas estão em
[Requisitos e compatibilidade](../sistema/requisitos.md).

## 1. Dependências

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

## 2. Instalar para o seu usuário (sem root)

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

## 3. Tornar o leitor padrão para PDF (opcional)

```bash
xdg-mime default org.countpdfsimple.CPS.desktop application/pdf
```

Para voltar ao leitor anterior, repita o comando com o `.desktop` dele (por exemplo,
`org.gnome.Evince.desktop`).

## 4. Rodar sem instalar

```bash
cargo build --release
./target/release/cps documento.pdf
```

O `cps` acha o `cps-render` ao lado dele em `target/release/`.

## Desinstalar

```bash
make uninstall
```

> `~/.local/bin` pode não estar no `PATH` do terminal. Abra pelo menu de aplicativos ou chame
> `~/.local/bin/cps`.
