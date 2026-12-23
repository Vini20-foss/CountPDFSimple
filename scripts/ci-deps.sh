#!/bin/sh
# Instala as dependências de compilação e teste no CI (docs/manual/src/desenvolvimento/ci.md).
# Uso: scripts/ci-deps.sh <ubuntu|debian|arch>
# Fontes: além da DejaVu, as URW base35 (substitutas métricas de Helvetica/Times, as que um
# desktop com poppler costuma ter). O teste de comparação precisa de texto visível, e fontes
# reais de distro exercitam os caminhos (e links simbólicos) que o Landlock tem de liberar.
set -eu

distro=${1:?uso: ci-deps.sh <ubuntu|debian|arch>}
toolchain=${RUSTUP_TOOLCHAIN:-1.99}

sudo_se_preciso() {
    if [ "$(id -u)" -eq 0 ]; then "$@"; else sudo "$@"; fi
}

case "$distro" in
    ubuntu | debian)
        export DEBIAN_FRONTEND=noninteractive
        sudo_se_preciso apt-get update -q
        sudo_se_preciso apt-get install -y -q --no-install-recommends \
            build-essential pkg-config ca-certificates curl git file cmake \
            libgtk-4-dev libadwaita-1-dev libpoppler-glib-dev libcairo2-dev \
            librsvg2-bin desktop-file-utils appstream python3 \
            fontconfig fonts-dejavu-core fonts-urw-base35
        ;;
    arch)
        pacman -Syu --noconfirm --needed \
            base-devel git curl file cmake \
            gtk4 libadwaita poppler-glib cairo librsvg desktop-file-utils appstream python \
            fontconfig ttf-dejavu gsfonts \
            rustup
        ;;
    *)
        echo "distro desconhecida: $distro" >&2
        exit 2
        ;;
esac

# Rust >= 1.99 (o rustc do Debian 13 é 1.85). O executor Ubuntu já traz rustup; nos
# containers Debian vem do instalador oficial com soma conferida; no Arch, do pacote rustup.
if ! command -v rustup >/dev/null 2>&1; then
    arq=$(uname -m)-unknown-linux-gnu
    base=https://static.rust-lang.org/rustup/dist/$arq
    tmp=$(mktemp -d)
    curl --proto '=https' --tlsv1.2 -sSf -o "$tmp/rustup-init" "$base/rustup-init"
    curl --proto '=https' --tlsv1.2 -sSf -o "$tmp/rustup-init.sha256" "$base/rustup-init.sha256"
    esperado=$(cut -d' ' -f1 "$tmp/rustup-init.sha256")
    echo "$esperado  $tmp/rustup-init" | sha256sum -c -
    chmod +x "$tmp/rustup-init"
    "$tmp/rustup-init" -y --no-modify-path --profile minimal --default-toolchain none
    rm -rf "$tmp"
    if [ -n "${GITHUB_PATH:-}" ]; then echo "$HOME/.cargo/bin" >> "$GITHUB_PATH"; fi
    PATH="$HOME/.cargo/bin:$PATH"
fi
rustup toolchain install "$toolchain" --profile minimal -c clippy,rustfmt
rustc --version
fc-match Helvetica
fc-match Times
