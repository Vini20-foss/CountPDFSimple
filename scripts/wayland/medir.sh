#!/usr/bin/env bash
# Mede a nitidez da página no Wayland (sway headless) em várias escalas de monitor.
#
# Para cada escala S, captura a tela com `grim` (pixels físicos) com o PDF de exemplo aberto no
# `cps` (zoom 100%) e compara com `cps-render --escala S` usando nitidez.py. Cenários:
#   inicio   — o cps é aberto já na escala S;
#   dinamico — um único cps aberto enquanto a escala do monitor muda (janela levada para outro
#              monitor): os tiles devem ser refeitos na nova densidade, não esticados;
#   rolado   — depois de rolar com a seta (90 px lógicos = 112,5 px físicos em 1,25): a página
#              deve continuar alinhada à grade de pixels físicos.
# Repete para cada renderizador do GSK em GSK_RENDERERS. Falha se alguma medição ficar abaixo do
# limite de PSNR.
#
# A saída tem sempre 1280x800 px *lógicos* (resolução = 1280·S x 800·S): com tamanho lógico
# fracionário (ex.: 1920 px a 1,75 = 1097,14) o próprio compositor reamostra a janela inteira,
# para qualquer aplicativo — limitação do protocolo, não do leitor (ver radar R-38).
#
# Uso: scripts/wayland/medir.sh [escala...]        (padrão: 1 1.25 1.5 1.75 2)
# Variáveis: CPS_BIN_DIR (padrão target/debug), SAIDA (padrão target/wayland), PYTHON (numpy +
#            PIL), PYTHON_PDF (gi + cairo, para gerar o PDF; padrão /usr/bin/python3),
#            LIMITE_PSNR (padrão 40), APP_ID (padrão o do .desktop), GSK_RENDERERS (lista;
#            padrão "padrao", isto é, o que o GTK escolher; ex.: "cairo ngl gl").
set -euo pipefail

raiz="$(cd "$(dirname "$0")/../.." && pwd)"
bin="${CPS_BIN_DIR:-$raiz/target/debug}"
saida="${SAIDA:-$raiz/target/wayland}"
python="${PYTHON:-python3}"
python_pdf="${PYTHON_PDF:-/usr/bin/python3}"
limite="${LIMITE_PSNR:-40}"
app_id="${APP_ID:-org.countpdfsimple.CPS}"
read -r -a renderizadores <<<"${GSK_RENDERERS:-padrao}"
escalas=("$@")
[ ${#escalas[@]} -gt 0 ] || escalas=(1 1.25 1.5 1.75 2)

mkdir -p "$saida"
pdf="$saida/exemplo.pdf"
(cd "$saida" && "$python_pdf" "$raiz/scripts/capturas_pdf.py")

# shellcheck source=scripts/wayland/sway-headless.sh
source "$raiz/scripts/wayland/sway-headless.sh"
sway_iniciar "$saida"
trap sway_parar EXIT

falhas=0
resumo="$saida/resumo.md"
printf '| renderizador | cenário | escala | resultado |\n|---|---|---|---|\n' >"$resumo"

escala_saida() {
    local s="$1" res
    res="$(awk -v s="$s" 'BEGIN { printf "%dx%d", 1280 * s + 0.5, 800 * s + 0.5 }')"
    swaymsg -q output HEADLESS-1 resolution "$res" scale "$s"
}

# Telemetria local do próprio app: a medição espera os tiles pelos eventos `tile_chegou`, não por
# um tempo fixo (um `sleep 2` capturou meia página no primeiro uso do ngl num runner lento).
estado="$saida/estado"
telemetria="$estado/CountPDFSimple/telemetria.jsonl"
mkdir -p "$estado"

linhas_telemetria() { if [ -f "$telemetria" ]; then wc -l <"$telemetria"; else echo 0; fi; }

abrir_cps() {
    marca=$(linhas_telemetria)
    if [ "$rend" = padrao ]; then
        XDG_STATE_HOME="$estado" CPS_SEM_DOACAO=1 "$bin/cps" "$pdf" >"$saida/cps-$rend-$1.log" 2>&1 &
    else
        XDG_STATE_HOME="$estado" CPS_SEM_DOACAO=1 GSK_RENDERER="$rend" "$bin/cps" "$pdf" >"$saida/cps-$rend-$1.log" 2>&1 &
    fi
    cps_pid=$!
    sway_esperar_janela "$app_id"
}

fechar_cps() {
    kill "$cps_pid"
    # Encerrado por nós: 143 (SIGTERM) é o esperado; qualquer outro código é falha real.
    wait "$cps_pid" || [ $? -eq 143 ]
}

# Espera ao menos um `tile_chegou` desde a abertura e a telemetria parada por 1 s (todos os tiles
# visíveis chegaram), depois meio segundo para o quadro ser apresentado. Teto de 30 s.
esperar_tiles() {
    local _ antes agora
    for _ in $(seq 300); do
        if tail -n +"$((marca + 1))" "$telemetria" 2>/dev/null | grep -q '"tile_chegou"'; then
            break
        fi
        sleep 0.1
    done
    tail -n +"$((marca + 1))" "$telemetria" 2>/dev/null | grep -q '"tile_chegou"' || return 1
    antes=$(linhas_telemetria)
    for _ in $(seq 30); do
        sleep 1
        agora=$(linhas_telemetria)
        [ "$agora" = "$antes" ] && { sleep 0.5; return 0; }
        antes=$agora
    done
    return 1
}

# Tile chegado não é tile na tela: com o ngl em llvmpipe o primeiro quadro (e o ajuste de tamanho
# da janela) demora, e a captura pegava meia página (12,6 dB em ngl-inicio-1.25, run 48998240072).
# Captura até duas seguidas, com 0,5 s entre elas, saírem idênticas. Teto de 20 s.
capturar_estavel() {
    local destino="$1" _ anterior="$saida/estavel-a.png" atual="$saida/estavel-b.png"
    grim "$anterior"
    for _ in $(seq 40); do
        sleep 0.5
        grim "$atual"
        if cmp -s "$anterior" "$atual"; then
            mv "$atual" "$destino"
            return 0
        fi
        mv "$atual" "$anterior"
    done
    return 1
}

medir() {
    local cenario="$1" s="$2" linha nome="$rend-$1-$2"
    esperar_tiles || { echo "$nome: tiles não chegaram em 30 s"; falhas=$((falhas + 1)); return; }
    capturar_estavel "$saida/tela-$nome.png" ||
        { echo "$nome: tela não estabilizou em 20 s"; falhas=$((falhas + 1)); return; }
    [ -f "$saida/ref-$s.png" ] ||
        "$bin/cps-render" --png 0 --escala "$s" --saida "$saida/ref-$s.png" "$pdf" >/dev/null
    if linha="$("$python" "$raiz/scripts/wayland/nitidez.py" --limite-psnr "$limite" \
        "$saida/tela-$nome.png" "$saida/ref-$s.png")"; then
        printf '| %s | %s | %s | %s |\n' "$rend" "$cenario" "$s" "${linha//$'\n'/ }" >>"$resumo"
    else
        printf '| %s | %s | %s | **%s** |\n' "$rend" "$cenario" "$s" "${linha//$'\n'/ }" >>"$resumo"
        falhas=$((falhas + 1))
    fi
    echo "$nome: $linha"
}

for rend in "${renderizadores[@]}"; do
    for s in "${escalas[@]}"; do
        escala_saida "$s"
        abrir_cps "inicio-$s"
        medir inicio "$s"
        fechar_cps
    done

    escala_saida "${escalas[0]}"
    abrir_cps dinamico
    for s in "${escalas[@]}"; do
        escala_saida "$s"
        medir dinamico "$s"
        # -s: o teclado virtual do wtype nasce a cada chamada; sem pausa o GTK perde a tecla.
        wtype -s 300 -k Down -s 300
        medir rolado "$s"
        wtype -s 300 -k Up -s 300
    done
    fechar_cps
done

cat "$resumo"
if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
    { echo "### Nitidez no Wayland"; cat "$resumo"; } >>"$GITHUB_STEP_SUMMARY"
fi
exit $((falhas > 0))
