#!/usr/bin/env bash
# Instala um pacote PRONTO (o arquivo publicado no release) numa distro limpa, confere e remove:
#   1. o gerenciador de pacotes instala só com as dependências que o pacote declara, e nenhuma
#      biblioteca falta (conferido antes de instalar as ferramentas do teste);
#   2. scripts/pacote/conferir-instalado.sh com o teste funcional (janela real no sway);
#   3. a remoção não deixa restos.
#
# Roda DENTRO de um container descartável, como root, com o repositório montado:
#   docker run --rm -v "$PWD:/src:ro" debian:13 /src/scripts/pacote/testar-publicado.sh /src/<arquivo>.deb
#   docker run --rm -v "$PWD:/src:ro" archlinux:latest /src/scripts/pacote/testar-publicado.sh /src/<arquivo>.pkg.tar.zst
set -euo pipefail

raiz="$(cd "$(dirname "$0")/../.." && pwd)"
pacote="$(realpath "${1:?uso: testar-publicado.sh ARQUIVO.deb|ARQUIVO.pkg.tar.zst}")"

# shellcheck source=/dev/null
echo "== $(. /etc/os-release && echo "$PRETTY_NAME"): $(basename "$pacote")"
case "$pacote" in
    *.deb)
        export DEBIAN_FRONTEND=noninteractive
        libexec=/usr/libexec/countpdfsimple
        apt-get update -q >/dev/null
        apt-get install -y -q "$pacote" >/dev/null
        ferramentas() {
            apt-get install -y -q --no-install-recommends python3 desktop-file-utils appstream >/dev/null
            sh "$raiz/scripts/ci-deps-wayland.sh" debian >/dev/null
        }
        remover() { apt-get remove -y -q countpdfsimple >/dev/null; }
        ;;
    *.pkg.tar.zst)
        libexec=/usr/lib/countpdfsimple
        pacman -Syu --noconfirm >/dev/null
        pacman -U --noconfirm "$pacote" >/dev/null
        ferramentas() {
            pacman -S --noconfirm --needed python desktop-file-utils appstream ttf-dejavu >/dev/null
            sh "$raiz/scripts/ci-deps-wayland.sh" arch >/dev/null
        }
        remover() { pacman -Rns --noconfirm countpdfsimple >/dev/null; }
        ;;
    *) echo "formato desconhecido: $pacote" >&2; exit 2 ;;
esac
echo "ok    instalado"

for f in /usr/bin/cps "$libexec/cps-render" "$libexec/cps-voz"; do
    faltas="$(ldd "$f" 2>&1 | grep 'not found' || true)"
    if [ -n "$faltas" ]; then echo "FALHA $f: $faltas" >&2; exit 1; fi
done
echo "ok    nenhuma biblioteca falta"

ferramentas
FUNCIONAL=1 SAIDA=/tmp/funcional "$raiz/scripts/pacote/conferir-instalado.sh" /usr "$libexec"

remover
for d in "$libexec" /usr/share/countpdfsimple /usr/bin/cps; do
    if [ -e "$d" ]; then echo "FALHA sobrou $d" >&2; exit 1; fi
done
echo "ok    removido sem restos"
