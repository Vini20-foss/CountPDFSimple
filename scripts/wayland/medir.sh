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

abrir_cps() {
    if [ "$rend" = padrao ]; then
        "$bin/cps" "$pdf" >"$saida/cps-$rend-$1.log" 2>&1 &
    else
        GSK_RENDERER="$rend" "$bin/cps" "$pdf" >"$saida/cps-$rend-$1.log" 2>&1 &
    fi
    cps_pid=$!
    sway_esperar_janela "$app_id"
}

fechar_cps() {
    kill "$cps_pid"
    # Encerrado por nós: 143 (SIGTERM) é o esperado; qualquer outro código é falha real.
    wait "$cps_pid" || [ $? -eq 143 ]
}

medir() {
    local cenario="$1" s="$2" linha nome="$rend-$1-$2"
    sleep 2 # tiles chegam de forma assíncrona
    grim "$saida/tela-$nome.png"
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
