#!/usr/bin/env bash
# Gera os pacotes binários de uma versão em dist/:
#   countpdfsimple-<versão>-linux-<arq>.tar.gz  — prefixo realocável + install.sh (como os
#                                                tarballs de AdGuardHome, Syncthing etc.)
#   countpdfsimple_<versão>_<arq-deb>.deb       — só em Debian/Ubuntu (dpkg-deb presente)
# Uso: scripts/empacotar.sh [versão]   (padrão: versão do Cargo.toml do gui)
#
# O binário é dinâmico (GTK 4, libadwaita, poppler-glib, glibc do sistema de compilação): compile
# na distro mais antiga que deve ser suportada. Não inclui icon-theme.cache (CI-HANDOFF).
#
# Os dois levam a voz interna (cps-voz + base com pt e en; plano-voz-camada2.md, seção 4.4):
# o motor é compilado se ainda não estiver em target/espeak-ng (precisa de git e cmake) e a base
# é refeita e conferida contra o manifesto. Os pacotes dos outros idiomas (.cpsvoz) e o
# SHA384SUMS ficam em target/voz-pacotes, para o Release. CPS_SEM_VOZ=1 gera pacotes sem a
# voz interna (só a do sistema), como antes da camada 2.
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

voz=1
if [ "${CPS_SEM_VOZ:-0}" = 1 ]; then
    voz=0
    echo "CPS_SEM_VOZ=1: pacotes sem a voz interna" >&2
else
    make -s voz >/dev/null
fi

# --- tarball realocável -------------------------------------------------------------------
# Compilado para /usr/local; o cps acha o renderizador também em <prefixo>/libexec relativo ao
# executável, então funciona extraído em qualquer pasta, em /opt ou em ~/.local.
make install VOZ="$voz" DESTDIR="$trabalho/tar" PREFIX=/usr/local >/dev/null
raiz_tar="$trabalho/$nome"
mv "$trabalho/tar/usr/local" "$raiz_tar"
find "$raiz_tar" \( -name icon-theme.cache -o -name mimeinfo.cache -o -name intent.cache \) -delete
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
    make install VOZ="$voz" DESTDIR="$deb" PREFIX=/usr LIBEXECDIR=/usr/libexec/countpdfsimple >/dev/null
    find "$deb" \( -name icon-theme.cache -o -name mimeinfo.cache -o -name intent.cache \) -delete
    install -d "$deb/usr/share/doc/countpdfsimple"
    {
        cat LICENSE
        if [ "$voz" = 1 ]; then printf '\n\n'; cat dados/voz/CREDITOS.txt; fi
    } >"$deb/usr/share/doc/countpdfsimple/copyright"
    chmod 644 "$deb/usr/share/doc/countpdfsimple/copyright"
    descricao_voz=""
    if [ "$voz" = 1 ]; then
        descricao_voz=' .
 Leitura em voz alta pela voz do sistema (speech-dispatcher) ou por uma voz
 interna (eSpeak NG, também confinada) com português e inglês; outros idiomas
 são pacotes .cpsvoz baixados à parte, no Release do projeto.'
    fi
    # Dependências pelas bibliotecas realmente ligadas (não uma lista escrita à mão).
    mkdir -p "$trabalho/shlib/debian"
    printf 'Source: countpdfsimple\n\nPackage: countpdfsimple\nArchitecture: any\n' \
        >"$trabalho/shlib/debian/control"
    binarios=("$deb/usr/bin/cps" "$deb/usr/libexec/countpdfsimple/cps-render")
    [ "$voz" = 1 ] && binarios+=("$deb/usr/libexec/countpdfsimple/cps-voz")
    depende="$(cd "$trabalho/shlib" && dpkg-shlibdeps -O "${binarios[@]}" 2>/dev/null |
        sed -n 's/^shlibs:Depends=//p')"
    mkdir -p "$deb/DEBIAN"
    cat >"$deb/DEBIAN/control" <<EOF
Package: countpdfsimple
Version: $versao
Architecture: $arq_deb
Maintainer: CountPDFSimple <https://github.com/Vini20-foss/CountPDFSimple>
Depends: $depende
Recommends: fonts-dejavu-core, speech-dispatcher, speech-dispatcher-espeak-ng, libgtk-4-media-gstreamer, gstreamer1.0-plugins-good
Section: graphics
Priority: optional
Homepage: https://github.com/Vini20-foss/CountPDFSimple
Description: leitor de PDF com renderizador isolado
 Leitor de PDF em GTK 4 em que o poppler roda num processo separado,
 confinado por Landlock e seccomp, sem rede e sem acesso aos arquivos do usuário.
${descricao_voz}
EOF
    # Sem a voz, a linha de descrição extra fica vazia: tirar para o control continuar válido.
    sed -i '/^$/d' "$deb/DEBIAN/control"
    # Sem postinst: os triggers de desktop-file-utils e hicolor-icon-theme já atualizam os caches.
    dpkg-deb --root-owner-group -Zxz --build "$deb" "$dist/countpdfsimple_${versao}_${arq_deb}.deb" >/dev/null
    echo "$dist/countpdfsimple_${versao}_${arq_deb}.deb"
fi
