#!/usr/bin/env bash
# Confere um CountPDFSimple instalado por pacote (.deb, PKGBUILD do Arch, tarball):
#   1. os arquivos estão onde o cps procura (renderizador, cps-voz, base da voz);
#   2. .desktop e metainfo válidos (desktop-file-validate, appstreamcli se houver);
#   3. a voz interna instalada fala pt e en (scripts/voz/fumaca.py, com o confinamento real);
#   4. com FUNCIONAL=1: scripts/wayland/funcional.sh contra o cps instalado (sway headless).
#
# Uso: scripts/pacote/conferir-instalado.sh PREFIXO LIBEXECDIR
#   Debian:  conferir-instalado.sh /usr /usr/libexec/countpdfsimple
#   Arch:    conferir-instalado.sh /usr /usr/lib/countpdfsimple
#   tarball: conferir-instalado.sh /usr/local /usr/local/libexec/countpdfsimple
set -euo pipefail

raiz="$(cd "$(dirname "$0")/../.." && pwd)"
prefixo="${1:?uso: conferir-instalado.sh PREFIXO LIBEXECDIR}"
libexec="${2:?uso: conferir-instalado.sh PREFIXO LIBEXECDIR}"
id=org.countpdfsimple.CPS
falhas=0
ok() { echo "ok    $*"; }
falha() { echo "FALHA $*"; falhas=$((falhas + 1)); }
existe() { if [ -e "$1" ]; then ok "$1"; else falha "ausente: $1"; fi; }

existe "$prefixo/bin/cps"
existe "$libexec/cps-render"
existe "$libexec/cps-voz"
dados="$prefixo/share/countpdfsimple/voz/espeak-ng-data"
for f in phontab phondata phonindex intonations pt_dict en_dict; do existe "$dados/$f"; done
existe "$prefixo/share/countpdfsimple/voz/CREDITOS.txt"
existe "$prefixo/share/icons/hicolor/scalable/apps/$id.svg"
existe "$prefixo/share/icons/hicolor/48x48/apps/$id.png"

# O cps de pacote tem de procurar o renderizador no LIBEXECDIR do pacote.
if grep -qa "$libexec" "$prefixo/bin/cps"; then ok "cps procura em $libexec"; else falha "cps não traz $libexec"; fi

desktop="$prefixo/share/applications/$id.desktop"
if desktop-file-validate "$desktop"; then ok "desktop-file-validate"; else falha "desktop-file-validate"; fi
if grep -q "^Exec=$prefixo/bin/cps " "$desktop"; then ok "Exec aponta para $prefixo/bin/cps"; else falha "Exec: $(grep ^Exec= "$desktop")"; fi
metainfo="$prefixo/share/metainfo/$id.metainfo.xml"
if command -v appstreamcli >/dev/null; then
    if appstreamcli validate --no-net "$metainfo"; then ok "appstreamcli validate"; else falha "appstreamcli validate"; fi
else
    existe "$metainfo"
fi

# Sem cache de ícones nem de MIME dentro do pacote: quem gera é o gerenciador de pacotes.
if command -v dpkg >/dev/null && dpkg -S "$prefixo/bin/cps" >/dev/null 2>&1; then
    if dpkg -L countpdfsimple | grep -qE 'icon-theme.cache|mimeinfo.cache|intent.cache'; then falha "cache no pacote"; else ok "sem caches no pacote"; fi
elif command -v pacman >/dev/null && pacman -Qo "$prefixo/bin/cps" >/dev/null 2>&1; then
    if pacman -Ql countpdfsimple | grep -qE 'icon-theme.cache|mimeinfo.cache|intent.cache'; then falha "cache no pacote"; else ok "sem caches no pacote"; fi
fi

if python3 -I "$raiz/scripts/voz/fumaca.py" "$libexec/cps-voz" "$dados" pt en; then
    ok "voz interna instalada fala pt e en"
else
    falha "voz interna instalada"
fi

if [ "${FUNCIONAL:-0}" = 1 ]; then
    if CPS_BIN_DIR="$prefixo/bin" "$raiz/scripts/wayland/funcional.sh"; then
        ok "funcional.sh"
    else
        falha "funcional.sh"
    fi
fi

echo "falhas: $falhas"
exit $((falhas > 0))
