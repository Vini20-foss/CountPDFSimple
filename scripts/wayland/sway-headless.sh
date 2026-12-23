# shellcheck shell=bash
# Funções para subir um compositor Wayland real (sway) sem GPU nem monitor.
# Uso: source este arquivo; sway_iniciar DIR; ...; sway_parar.
# Exporta WAYLAND_DISPLAY, XDG_RUNTIME_DIR e SWAYSOCK, e remove DISPLAY para que o GTK
# não caia silenciosamente no X11.

sway_iniciar() {
    local dir="$1"
    # Pasta curta, fora de $dir: o caminho de um socket Unix tem no máximo 107 bytes, e o
    # Flatpak ainda acrescenta /.dbus-proxy/session-bus-proxy-XXXXXX.
    SWAY_RUNTIME="$(mktemp -d /tmp/cps-sway.XXXXXX)" # já nasce 0700
    export XDG_RUNTIME_DIR="$SWAY_RUNTIME"
    cat >"$dir/sway.conf" <<'EOF'
output HEADLESS-1 resolution 1920x1200 scale 1
default_border none
seat seat0 hide_cursor 1
EOF
    unset DISPLAY WAYLAND_DISPLAY SWAYSOCK
    WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman \
        sway -c "$dir/sway.conf" >"$dir/sway.log" 2>&1 &
    SWAY_PID=$!
    local _
    for _ in $(seq 100); do
        SWAYSOCK="$(find "$XDG_RUNTIME_DIR" -maxdepth 1 -name 'sway-ipc.*.sock' | head -1)"
        if [ -n "$SWAYSOCK" ] && swaymsg -s "$SWAYSOCK" -t get_version >/dev/null 2>&1; then
            break
        fi
        sleep 0.1
    done
    [ -n "$SWAYSOCK" ] || { echo "sway não subiu:"; cat "$dir/sway.log"; return 1; }
    export SWAYSOCK
    WAYLAND_DISPLAY="$(find "$XDG_RUNTIME_DIR" -maxdepth 1 -name 'wayland-*' ! -name '*.lock' -printf '%f\n' | head -1)"
    export WAYLAND_DISPLAY
    export GDK_BACKEND=wayland
}

sway_parar() {
    [ -n "${SWAY_PID:-}" ] && kill "$SWAY_PID" 2>/dev/null
    SWAY_PID=""
    # O Flatpak monta aqui o portal de documentos (FUSE), que mostra arquivos de verdade:
    # --one-file-system impede que a limpeza entre nele. Se sobrar a pasta montada, fica.
    if [ -n "${SWAY_RUNTIME:-}" ]; then
        rm -rf --one-file-system -- "$SWAY_RUNTIME" 2>/dev/null || true
    fi
    SWAY_RUNTIME=""
}

# Espera uma janela com o app_id dado aparecer e ficar focada.
sway_esperar_janela() {
    local app_id="$1" _
    for _ in $(seq 150); do
        if swaymsg -t get_tree | jq -e --arg a "$app_id" \
            '.. | objects | select(.app_id? == $a and .focused == true)' >/dev/null; then
            return 0
        fi
        sleep 0.1
    done
    echo "janela $app_id não apareceu"
    swaymsg -t get_tree | jq -c '.. | objects | select(.app_id?) | {app_id, shell, focused}'
    return 1
}
