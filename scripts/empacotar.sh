#!/usr/bin/env bash
# Gera os pacotes binários de uma versão em dist/:
#   countpdfsimple-<versão>-linux-<arq>.tar.gz  — prefixo realocável + install.sh (como os
#                                                tarballs de AdGuardHome, Syncthing etc.)
#   countpdfsimple_<versão>_<arq-deb>.deb       — só em Debian/Ubuntu (dpkg-deb presente)
# Uso: scripts/empacotar.sh [versão]   (padrão: versão do Cargo.toml do gui)
#
# O binário é dinâmico (GTK 4, libadwaita, poppler-glib, glibc do sistema de compilação): compile
# na distro mais antiga que deve ser suportada. Não inclui icon-theme.cache (CI-HANDOFF).
set -euo pipefail

raiz="$(cd "$(dirname "$0")/.." && pwd)"
cd "$raiz"
versao="${1:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}"
[ -n "$versao" ] || { echo "versão não encontrada" >&2; exit 1; }
arq="$(uname -m)"
nome="countpdfsimple-$versao-linux-$arq"
dist="$raiz/dist"
# Datas fixas (reproducible-builds.org): a do último commit, para que o mesmo código gere os
# mesmos bytes de pacote. O dpkg-deb também lê SOURCE_DATE_EPOCH.
SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct 2>/dev/null || echo 0)}"
export SOURCE_DATE_EPOCH
trabalho="$(mktemp -d)"
trap 'rm -rf "$trabalho"' EXIT
mkdir -p "$dist"

# --- tarball realocável -------------------------------------------------------------------
# Compilado para /usr/local; o cps acha o renderizador também em <prefixo>/libexec relativo ao
# executável, então funciona extraído em qualquer pasta, em /opt ou em ~/.local.
make install DESTDIR="$trabalho/tar" PREFIX=/usr/local >/dev/null
raiz_tar="$trabalho/$nome"
mv "$trabalho/tar/usr/local" "$raiz_tar"
find "$raiz_tar" -name icon-theme.cache -delete
rm -f "$raiz_tar/share/applications/mimeinfo.cache"
# O .desktop do tarball usa Exec=cps; o install.sh grava o caminho do prefixo escolhido.
sed -i -e 's|^Exec=.*/bin/cps|Exec=cps|' -e 's|^TryExec=.*/bin/cps|TryExec=cps|' \
    "$raiz_tar/share/applications/org.countpdfsimple.CPS.desktop"
install -m755 scripts/pacote/install.sh "$raiz_tar/install.sh"
install -m644 LICENSE "$raiz_tar/LICENSE"
install -m644 scripts/pacote/LEIA-ME.txt "$raiz_tar/LEIA-ME.txt"
# Lista do que o install.sh copia e o --remover apaga (só arquivos do pacote, nada mais).
(cd "$raiz_tar" && find bin libexec share -type f | sort) >"$raiz_tar/MANIFESTO"
tar -C "$trabalho" --owner=0 --group=0 --numeric-owner --sort=name \
    --mtime="@$SOURCE_DATE_EPOCH" -czf "$dist/$nome.tar.gz" "$nome"
echo "$dist/$nome.tar.gz"

# --- .deb ----------------------------------------------------------------------------------
if command -v dpkg-deb >/dev/null && command -v dpkg-shlibdeps >/dev/null; then
    arq_deb="$(dpkg --print-architecture)"
    deb="$trabalho/deb"
    make install DESTDIR="$deb" PREFIX=/usr LIBEXECDIR=/usr/libexec/countpdfsimple >/dev/null
    find "$deb" -name icon-theme.cache -delete
    rm -f "$deb/usr/share/applications/mimeinfo.cache"
    install -Dm644 LICENSE "$deb/usr/share/doc/countpdfsimple/copyright"
    # Dependências pelas bibliotecas realmente ligadas (não uma lista escrita à mão).
    mkdir -p "$trabalho/shlib/debian"
    printf 'Source: countpdfsimple\n\nPackage: countpdfsimple\nArchitecture: any\n' \
        >"$trabalho/shlib/debian/control"
    depende="$(cd "$trabalho/shlib" && dpkg-shlibdeps -O \
        "$deb/usr/bin/cps" "$deb/usr/libexec/countpdfsimple/cps-render" 2>/dev/null |
        sed -n 's/^shlibs:Depends=//p')"
    mkdir -p "$deb/DEBIAN"
    cat >"$deb/DEBIAN/control" <<EOF
Package: countpdfsimple
Version: $versao
Architecture: $arq_deb
Maintainer: CountPDFSimple <https://github.com/Vini20-foss/CountPDFSimple>
Depends: $depende
Recommends: fonts-dejavu-core, speech-dispatcher, speech-dispatcher-espeak-ng
Section: graphics
Priority: optional
Homepage: https://github.com/Vini20-foss/CountPDFSimple
Description: leitor de PDF com renderizador isolado
 Leitor de PDF em GTK 4 em que o poppler roda num processo separado,
 confinado por Landlock e seccomp, sem rede e sem acesso aos arquivos do usuário.
EOF
    # Sem postinst: os triggers de desktop-file-utils e hicolor-icon-theme já atualizam os caches.
    dpkg-deb --root-owner-group -Zxz --build "$deb" "$dist/countpdfsimple_${versao}_${arq_deb}.deb" >/dev/null
    echo "$dist/countpdfsimple_${versao}_${arq_deb}.deb"
fi
