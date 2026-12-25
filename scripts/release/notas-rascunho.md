Binários para Linux (x86_64 e aarch64). Instalação: veja o capítulo "Instalação" do manual.

| Arquivo | Para |
|---|---|
| `countpdfsimple-*-linux-x86_64.tar.gz` / `-aarch64.tar.gz` | qualquer distro com glibc 2.39+ (Ubuntu 24.04+, Debian 13, Fedora 40+, Arch): `sudo ./install.sh` ou `./install.sh --usuario` |
| `countpdfsimple_*_amd64.deb` / `_arm64.deb` | Ubuntu 24.04+ e Debian 13: `sudo apt install ./countpdfsimple_*.deb` |
| `countpdfsimple-*-x86_64.flatpak` / `-aarch64.flatpak` | qualquer distro com Flatpak: `flatpak install --user ./countpdfsimple-*.flatpak` (baixa o GNOME 51 do Flathub) |
| `cps-voz-<idioma>-<versão>.cpsvoz` | idiomas extras da voz interna (es, ru, zh, ar, hi, ko, ja), para qualquer arquitetura: Leitura em voz alta → Instalar idioma… |

Arch Linux: `empacotamento/arch/PKGBUILD` com `makepkg -si` (capítulo "Instalação" do manual).

Conferir antes de instalar:
```
sha256sum -c SHA256SUMS --ignore-missing
sha384sum -c SHA384SUMS --ignore-missing
gh attestation verify <arquivo> --repo Vini20-foss/CountPDFSimple
```
