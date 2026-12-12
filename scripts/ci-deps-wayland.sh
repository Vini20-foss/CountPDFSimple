#!/bin/sh
# Compositor (sway, headless), captura (grim), teclado virtual (wtype), D-Bus de sessão e
# Python com numpy/PIL (nitidez.py) e gi/cairo (gera o PDF de exemplo) para os testes em
# scripts/wayland/. Uso: scripts/ci-deps-wayland.sh <ubuntu|arch>
set -eu

distro=${1:?uso: ci-deps-wayland.sh <ubuntu|arch>}

sudo_se_preciso() {
    if [ "$(id -u)" -eq 0 ]; then "$@"; else sudo "$@"; fi
}

case "$distro" in
    ubuntu | debian)
        export DEBIAN_FRONTEND=noninteractive
        sudo_se_preciso apt-get install -y -q --no-install-recommends \
            sway grim wtype jq dbus dbus-bin libgl1-mesa-dri libegl-mesa0 \
            python3-numpy python3-pil python3-gi python3-gi-cairo python3-cairo \
            gir1.2-pango-1.0
        ;;
    arch)
        pacman -S --noconfirm --needed \
            sway grim wtype jq dbus mesa libcap \
            python-numpy python-pillow python-gobject python-cairo pango
        # O pacote do sway traz a file capability cap_sys_nice (prioridade de tempo real). Ela
        # fica fora do conjunto-limite do Docker, e o execve falha com EPERM ("Operation not
        # permitted"). Só neste container de teste: o compositor não precisa dela. Não toca no
        # confinamento do leitor.
        sway_bin=$(command -v sway)
        if getcap "$sway_bin" | grep -q .; then
            setcap -r "$sway_bin"
        fi
        ;;
    *)
        echo "distro desconhecida: $distro" >&2
        exit 2
        ;;
esac
