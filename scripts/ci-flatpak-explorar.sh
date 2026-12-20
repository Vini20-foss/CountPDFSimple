#!/bin/sh
# Job exploratório (docs/manual/src/desenvolvimento/ci.md): o Landlock + seccomp do renderizador
# funcionam DENTRO do sandbox do Flatpak (bwrap + seccomp do próprio Flatpak)?
#
# Não empacota nada ainda: compila e roda os testes de confinamento dentro de `flatpak run`
# do GNOME SDK, que aplica o mesmo sandbox de um app (namespaces do bwrap, filtro seccomp do
# Flatpak, NoNewPrivs). A rede e a home ficam abertas para o cargo baixar crates e para os
# testes acharem o código; isso só amplia o sandbox EXTERNO. O renderizador continua tendo de
# negar a home sozinho (sonda `home`), que é justamente o caso de um app Flatpak com
# --filesystem=home.
#
# Nada aqui afrouxa o confinamento do renderizador. Se algo falhar, é achado: registrar.
set -eu

versoes_candidatas=${CPS_GNOME_VERSOES:-"51 50 49 48"}
poppler_versao=${CPS_POPPLER_VERSAO:-26.11.0}
prefixo="$PWD/flatpak-prefixo"
extra_env=""

echo "== flatpak e bwrap do executor"
flatpak --version
bwrap --version 2>/dev/null || echo "bwrap fora do PATH (o flatpak usa o embutido)"
echo "apparmor_restrict_unprivileged_userns=$(cat /proc/sys/kernel/apparmor_restrict_unprivileged_userns 2>/dev/null || echo n/d)"

flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo

versao=""
for v in $versoes_candidatas; do
    if flatpak remote-info --user flathub "org.gnome.Sdk//$v" >/dev/null 2>&1; then
        versao=$v
        break
    fi
done
if [ -z "$versao" ]; then
    echo "nenhum org.gnome.Sdk entre: $versoes_candidatas" >&2
    exit 1
fi
echo "== GNOME SDK escolhido: $versao"
flatpak install --user -y --noninteractive flathub "org.gnome.Sdk//$versao" "org.gnome.Platform//$versao"

sdk="org.gnome.Sdk//$versao"
dentro() {
    # Sandbox de app: sem --devel (que relaxa o seccomp do Flatpak para ptrace/perf).
    flatpak run --user --share=network --filesystem=home \
        --env=RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-1.99}" \
        --env=CARGO_HOME="$HOME/.cargo" --env=RUSTUP_HOME="$HOME/.rustup" \
        --env=PATH="$HOME/.cargo/bin:/app/bin:/usr/bin" \
        --env=CARGO_TARGET_DIR="$PWD/target-flatpak" \
        --env=CPS_JOB="flatpak (GNOME $versao)" \
        --env=GITHUB_STEP_SUMMARY="${GITHUB_STEP_SUMMARY:-}" \
        $extra_env \
        --command=sh "$sdk" -c "cd '$PWD' && $1"
}

echo "== bibliotecas no SDK"
dentro "pkg-config --modversion gtk4 libadwaita-1 cairo fontconfig"
if dentro "pkg-config --exists poppler-glib"; then
    dentro "pkg-config --modversion poppler-glib"
else
    # Achado do 1º run (GNOME SDK 51): sem poppler-glib. O manifesto terá de compilar o poppler;
    # aqui ele é compilado DENTRO do SDK, como faria o flatpak-builder, num prefixo próprio.
    # Exploratório: o tarball vem por HTTPS e a soma é registrada no log (para fixar depois
    # no manifesto); não é artefato distribuído.
    echo "ACHADO: o GNOME SDK $versao não traz poppler-glib; compilando poppler $poppler_versao"
    curl --proto '=https' --tlsv1.2 -sSfL -o poppler.tar.xz \
        "https://poppler.freedesktop.org/poppler-$poppler_versao.tar.xz"
    sha256sum poppler.tar.xz
    rm -rf poppler-src && mkdir poppler-src
    tar -xJf poppler.tar.xz -C poppler-src --strip-components=1
    dentro "cmake -S poppler-src -B poppler-build -G Ninja \
        -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX='$prefixo' -DCMAKE_INSTALL_LIBDIR=lib \
        -DENABLE_GLIB=ON -DENABLE_UTILS=OFF -DENABLE_CPP=OFF -DENABLE_QT5=OFF -DENABLE_QT6=OFF \
        -DENABLE_BOOST=OFF -DENABLE_NSS3=OFF -DENABLE_GPGME=OFF -DENABLE_LIBCURL=OFF \
        -DENABLE_LIBOPENJPEG=none -DENABLE_LIBTIFF=OFF -DENABLE_GOBJECT_INTROSPECTION=OFF \
        -DBUILD_GTK_TESTS=OFF -DBUILD_QT5_TESTS=OFF -DBUILD_QT6_TESTS=OFF -DBUILD_CPP_TESTS=OFF \
        -DBUILD_MANUAL_TESTS=OFF -DENABLE_GTK_DOC=OFF \
        && ninja -C poppler-build install"
    extra_env="--env=PKG_CONFIG_PATH=$prefixo/lib/pkgconfig --env=LD_LIBRARY_PATH=$prefixo/lib"
    dentro "pkg-config --modversion poppler-glib"
fi

echo "== ambiente dentro do sandbox"
dentro "sh scripts/ci-ambiente.sh"
dentro "fc-match Helvetica; fc-match Times; fc-list : file | sed 's|/[^/]*$||' | sort -u"

echo "== testes dentro do sandbox do Flatpak"
dentro "cargo test --locked -p confinamento -p transporte -p render --no-fail-fast -- --nocapture"
