#!/usr/bin/env bash
# Testa o PKGBUILD (empacotamento/arch) num Arch limpo: makepkg como usuário comum, namcap,
# instalação, scripts/pacote/conferir-instalado.sh (com o teste funcional no sway) e remoção.
# Também confere que empacotamento/arch/.SRCINFO corresponde ao PKGBUILD (para o AUR).
#
# Roda DENTRO de um container archlinux:latest, como root, com o repositório montado:
#   docker run --rm -v "$PWD:/src:ro" archlinux:latest /src/scripts/pacote/testar-arch.sh /src
# Compila o commit atual (HEAD) do repositório indicado. Com FONTE=tag, usa o PKGBUILD como está,
# que baixa a tag do GitHub: é o que o `makepkg -si` do manual faz.
set -euo pipefail

repo="$(realpath "${1:?uso: testar-arch.sh /caminho/do/repo}")"
pacman -Syu --noconfirm --needed base-devel git namcap sudo >/dev/null
git config --system --add safe.directory '*'
commit="$(git -C "$repo" rev-parse HEAD)"
id builder >/dev/null 2>&1 || useradd -m builder
# makepkg -s instala as dependências com sudo; o proxy (se houver) tem de passar junto.
printf '%s\n' 'builder ALL=(ALL) NOPASSWD: ALL' \
    'Defaults env_keep += "https_proxy HTTPS_PROXY http_proxy HTTP_PROXY no_proxy NO_PROXY"' \
    >/etc/sudoers.d/builder

obra=/home/builder/obra
rm -rf "$obra" && mkdir -p "$obra"
original="$repo/empacotamento/arch/PKGBUILD"
if [ "${FONTE:-commit}" = tag ]; then
    cp "$original" "$obra/PKGBUILD"
    fonte_usada="tag da versão, do GitHub"
else
    sed "s|\"\$pkgname::git+\$url.git#tag=v\$pkgver\"|\"\$pkgname::git+file://$repo#commit=$commit\"|" \
        "$original" >"$obra/PKGBUILD"
    grep -q "git+file://$repo#commit=$commit" "$obra/PKGBUILD" || { echo "fonte não trocada" >&2; exit 1; }
    fonte_usada="commit $commit"
fi
chown -R builder: "$obra"

echo "== .SRCINFO"
cp "$original" /tmp/PKGBUILD-original && chown builder /tmp/PKGBUILD-original
su builder -c "cd /tmp && makepkg --printsrcinfo -p PKGBUILD-original" >/tmp/SRCINFO
if diff -u "$repo/empacotamento/arch/.SRCINFO" /tmp/SRCINFO; then
    echo "ok    .SRCINFO em dia"
else
    echo "FALHA .SRCINFO desatualizado: makepkg --printsrcinfo > .SRCINFO" >&2
    exit 1
fi

echo "== makepkg ($fonte_usada)"
su builder -c "cd '$obra' && makepkg -s --noconfirm"
# O makepkg do Arch também gera countpdfsimple-debug-*; o pacote é o que começa pela versão.
pacote="$(ls "$obra"/countpdfsimple-[0-9]*.pkg.tar.zst)"

echo "== pacotes de idioma deste build x manifesto (reprodutibilidade entre distros)"
fonte="$obra/src/countpdfsimple"
su builder -c "'$fonte/target/debug/cps-voz-pacote' conferir '$fonte/target/voz-pacotes'"

echo "== namcap"
namcap "$original"
namcap "$pacote"

echo "== instalar e conferir"
pacman -U --noconfirm "$pacote" >/dev/null
pacman -S --noconfirm --needed --asdeps gst-plugins-good python desktop-file-utils appstream \
    ttf-dejavu >/dev/null
# sway, wtype etc. para o funcional.sh (e a capability do sway que o Docker não deixa usar).
sh "$repo/scripts/ci-deps-wayland.sh" arch >/dev/null
FUNCIONAL=1 SAIDA=/tmp/funcional "$repo/scripts/pacote/conferir-instalado.sh" /usr /usr/lib/countpdfsimple

echo "== remover"
pacman -Rns --noconfirm countpdfsimple >/dev/null
for d in /usr/lib/countpdfsimple /usr/share/countpdfsimple /usr/bin/cps; do
    if [ -e "$d" ]; then echo "FALHA sobrou $d" >&2; exit 1; fi
done
echo "ok    removido sem restos"
