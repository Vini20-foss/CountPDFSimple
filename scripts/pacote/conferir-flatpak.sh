#!/usr/bin/env bash
# Confere o Flatpak instalado (flatpak-builder --user --install … empacotamento/flatpak/…):
#   1. permissões: sem rede, sem --filesystem, sem speech-dispatcher; pulseaudio, wayland, dri;
#   2. arquivos em /app (renderizador, cps-voz, base da voz, metainfo, poppler-glib);
#   3. a voz interna fala pt e en DENTRO do sandbox (scripts/voz/fumaca.py, confinamento real
#      do cps-voz aninhado no do Flatpak);
#   4. com FUNCIONAL=1: scripts/wayland/funcional.sh contra o app no sandbox (sway headless).
# Precisa de barramento de sessão (rode com dbus-run-session) e de XDG_RUNTIME_DIR.
set -euo pipefail

raiz="$(cd "$(dirname "$0")/../.." && pwd)"
id=org.countpdfsimple.CPS
falhas=0
ok() { echo "ok    $*"; }
falha() { echo "FALHA $*"; falhas=$((falhas + 1)); }
dentro() { flatpak run --user --command=sh "$id" -c "$1" 2>/dev/null; }

meta="$(flatpak info --user --show-metadata "$id")"
contexto="$(printf '%s\n' "$meta" | sed -n '/^\[Context\]/,/^\[/p')"
echo "$contexto"
if printf '%s\n' "$contexto" | grep -qE '^shared=.*network'; then falha "pede rede"; else ok "sem rede"; fi
if printf '%s\n' "$contexto" | grep -q '^filesystems='; then falha "pede pastas"; else ok "sem --filesystem"; fi
if printf '%s\n' "$meta" | grep -qi 'speech'; then falha "fala com o speech-dispatcher"; else ok "sem speech-dispatcher"; fi
for s in wayland pulseaudio; do
    if printf '%s\n' "$contexto" | grep -qE "^sockets=.*\b$s\b"; then ok "socket $s"; else falha "falta socket $s"; fi
done

for f in /app/bin/cps /app/libexec/countpdfsimple/cps-render /app/libexec/countpdfsimple/cps-voz \
    /app/share/countpdfsimple/voz/espeak-ng-data/phontab /app/share/countpdfsimple/voz/CREDITOS.txt \
    /app/share/metainfo/$id.metainfo.xml /app/share/applications/$id.desktop; do
    if dentro "test -e '$f'"; then ok "$f"; else falha "ausente: $f"; fi
done
if dentro 'ls /app/lib/libpoppler-glib.so.*' >/dev/null; then ok "poppler-glib do manifesto"; else falha "sem poppler-glib"; fi
if dentro 'ls /app/include /app/lib/pkgconfig' >/dev/null; then falha "cabeçalhos no app (cleanup)"; else ok "sem cabeçalhos"; fi

if flatpak run --user --filesystem="$raiz/scripts:ro" --command=python3 "$id" \
    "$raiz/scripts/voz/fumaca.py" /app/libexec/countpdfsimple/cps-voz \
    /app/share/countpdfsimple/voz/espeak-ng-data pt en; then
    ok "voz interna fala pt e en no sandbox"
else
    falha "voz interna no sandbox"
fi

if [ "${FUNCIONAL:-0}" = 1 ]; then
    # cps de fachada: o Flatpak impõe o próprio XDG_STATE_HOME, então a pasta de telemetria que o
    # funcional.sh lê vira um link para a do app; o PDF de teste entra só leitura.
    fachada="$(mktemp -d)"
    cat >"$fachada/cps" <<'FACHADA'
#!/bin/sh
real="$HOME/.var/app/org.countpdfsimple.CPS/.local/state/CountPDFSimple"
rm -rf "$real"; mkdir -p "$real" "$XDG_STATE_HOME"
ln -sfn "$real" "$XDG_STATE_HOME/CountPDFSimple"
exec flatpak run --user --env=CPS_SEM_DOACAO=1 --filesystem="$(dirname "$1")":ro \
    org.countpdfsimple.CPS "$@"
FACHADA
    chmod +x "$fachada/cps"
    if CPS_BIN_DIR="$fachada" "$raiz/scripts/wayland/funcional.sh"; then ok "funcional.sh no sandbox"; else falha "funcional.sh no sandbox"; fi
fi

echo "falhas: $falhas"
exit $((falhas > 0))
