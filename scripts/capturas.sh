#!/bin/sh
# Regera as capturas de tela da documentação (docs/manual/src/imagens/) com o leitor real, num X virtual.
# O renderizador roda confinado como sempre: a captura também serve de teste de fumaça da GUI.
#
# Requer: Xvfb, xdotool, imagemagick (import), dbus-run-session, python3-gi + pango/cairo.
# Uso: scripts/capturas.sh            (compila em release se preciso)
#      PYTHON=/usr/bin/python3.12 scripts/capturas.sh   (outro interpretador)
set -eu

raiz=$(cd "$(dirname "$0")/.." && pwd)
python=${PYTHON:-python3}   # precisa enxergar python3-gi (o Python do sistema)
trabalho=$(mktemp -d)
xvfb=""
trap '[ -n "$xvfb" ] && kill "$xvfb" 2>/dev/null; rm -rf "$trabalho"' EXIT

cargo build --release --manifest-path "$raiz/Cargo.toml"
(cd "$trabalho" && "$python" "$raiz/scripts/capturas_pdf.py")

Xvfb :97 -screen 0 1600x1000x24 >/dev/null 2>&1 &
xvfb=$!
sleep 1
# Numa sessão Wayland o cps tira o DISPLAY e abriria na tela de quem roda o script (EP-CPS-62).
unset WAYLAND_DISPLAY
export DISPLAY=:97 GDK_BACKEND=x11 GSK_RENDERER=cairo GTK_A11Y=none NO_AT_BRIDGE=1 CPS_TELEMETRIA=0 CPS_SEM_DOACAO=1

capturar() { # $1 = arquivo de saída; $2 = busca (vazio = nenhuma)
    dbus-run-session -- sh -c '
        "$1/target/release/cps" "$2/exemplo.pdf" >/dev/null 2>&1 & app=$!
        sleep 5
        janela=$(xdotool search --onlyvisible --class cps | head -1)
        xdotool windowsize "$janela" 1280 820 windowmove "$janela" 0 0 windowactivate "$janela"
        sleep 1
        if [ -n "$4" ]; then
            xdotool key --window "$janela" ctrl+f
            sleep 1
            xdotool type --delay 60 "$4"
            sleep 3
        fi
        import -window root -crop 1280x820+0+0 "$3"
        kill "$app"
    ' sh "$raiz" "$trabalho" "$1" "$2"
}

capturar "$raiz/docs/manual/src/imagens/leitor.png" ""
capturar "$raiz/docs/manual/src/imagens/busca.png" "sondas"
echo "capturas em $raiz/docs/manual/src/imagens/"
