#!/usr/bin/env bash
# Teste funcional no Wayland real (sway headless), sem Xwayland:
#   1. a janela é xdg_shell nativa e o app_id casa com o .desktop (ícone/agrupamento na dock),
#      com e sem barramento D-Bus de sessão;
#   2. o teclado chega pelo protocolo Wayland: Ctrl+= aproxima e Page_Down rola a vista,
#      conferidos pela telemetria local (eventos `zoom` e `tile_chegou`), não por pixels.
# Não coberto aqui (registrado no radar R-29): seleção por arrasto + área de transferência e
# gesto de pinça — o sway headless não tem ponteiro, e o ponteiro virtual do wlroots
# (wlrctl) não segura botão entre comandos.
#
# Uso: scripts/wayland/funcional.sh   (CPS_BIN_DIR, SAIDA, PYTHON_PDF como em medir.sh)
set -euo pipefail

raiz="$(cd "$(dirname "$0")/../.." && pwd)"
bin="${CPS_BIN_DIR:-$raiz/target/debug}"
saida="${SAIDA:-$raiz/target/wayland-funcional}"
python_pdf="${PYTHON_PDF:-/usr/bin/python3}"
app_id=org.countpdfsimple.CPS

mkdir -p "$saida"
pdf="$saida/exemplo.pdf"
(cd "$saida" && "$python_pdf" "$raiz/scripts/capturas_pdf.py")

# shellcheck source=scripts/wayland/sway-headless.sh
source "$raiz/scripts/wayland/sway-headless.sh"
sway_iniciar "$saida"
trap sway_parar EXIT
swaymsg -q output HEADLESS-1 resolution 1280x800 scale 1

falhas=0
ok() { echo "ok   - $*"; }
falha() { echo "FALHA - $*"; falhas=$((falhas + 1)); }

estado="$saida/estado"
telemetria="$estado/CountPDFSimple/telemetria.jsonl"

rodada() {
    local rotulo="$1"
    shift
    rm -rf "$estado"
    XDG_STATE_HOME="$estado" CPS_SEM_DOACAO=1 "$@" "$bin/cps" "$pdf" >"$saida/cps-$rotulo.log" 2>&1 &
    cps_pid=$!
    if ! sway_esperar_janela "$app_id"; then
        falha "$rotulo: janela com app_id $app_id não apareceu"
        # O programa pode já ter saído sozinho: o código e o log dizem por quê.
        kill "$cps_pid" 2>/dev/null || true
        local codigo=0
        wait "$cps_pid" || codigo=$?
        echo "saída do cps: código $codigo (143 = encerrado por este teste)"
        tail -n 40 "$saida/cps-$rotulo.log"
        return
    fi
    local shell
    shell="$(swaymsg -t get_tree | jq -r --arg a "$app_id" '.. | objects | select(.app_id? == $a) | .shell')"
    if [ "$shell" = xdg_shell ]; then ok "$rotulo: janela xdg_shell nativa"; else falha "$rotulo: shell '$shell'"; fi
    ok "$rotulo: app_id $app_id"
    sleep 1

    wtype -s 300 -M ctrl -k equal -m ctrl -s 300
    wtype -s 300 -k Page_Down -s 500
    sleep 1
    if jq -e 'select(.evento == "zoom" and .de == 1 and .para > 1)' "$telemetria" >/dev/null; then
        ok "$rotulo: Ctrl+= aproximou (evento zoom)"
    else
        falha "$rotulo: Ctrl+= não gerou evento de zoom"
    fi
    # Na abertura (1280x800, 100%) só a página 1 é visível; tiles da página 2 só chegam se a
    # vista rolou.
    if jq -e 'select(.evento == "tile_chegou" and .pagina >= 1)' "$telemetria" >/dev/null; then
        ok "$rotulo: Page_Down rolou até a página seguinte"
    else
        falha "$rotulo: Page_Down não rolou a vista"
    fi
    kill "$cps_pid"
    # Encerrado por nós: 143 (SIGTERM) é o esperado; qualquer outro código é falha real.
    wait "$cps_pid" || [ $? -eq 143 ]
}

rodada sem-dbus env
if command -v dbus-run-session >/dev/null; then
    rodada com-dbus dbus-run-session --
else
    falha "dbus-run-session ausente: cenário com barramento não testado"
fi

exit $((falhas > 0))
