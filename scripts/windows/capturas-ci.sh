#!/usr/bin/env bash
# Abre o cps.exe no runner Windows (shell MSYS2) e captura a interface: tema claro, dica de
# região ao passar o mouse e tema escuro. Registro visual para revisão humana: não é oráculo
# de teste (a comparação de pixels fica nos testes de protocolo).
set -euo pipefail

raiz="$(cd "$(dirname "$0")/../.." && pwd)"
saida="$raiz/capturas"
mkdir -p "$saida"
(cd "$saida" && python "$raiz/scripts/capturas_pdf.py")

cps="$raiz/target/debug/cps.exe"
pdf="$(cygpath -w "$saida/exemplo.pdf")"
captura() { pwsh -NoProfile -File "$(cygpath -w "$raiz/scripts/windows/captura.ps1")" -Saida "$(cygpath -w "$saida/$1")" "${@:2}"; }

abrir() {
    "$cps" "$pdf" > "$saida/cps-$1.log" 2>&1 &
    sleep 12
}
fechar() {
    taskkill //F //IM cps.exe > /dev/null 2>&1 || true
    taskkill //F //IM cps-render.exe > /dev/null 2>&1 || true
    sleep 2
}

abrir claro
captura 1-claro.png
# Centro da tela: área da página. Movimento real + 2 s parado = cartão de dica da região.
captura 2-dica-regiao.png -CursorX 512 -CursorY 400 -Espera 2500
fechar

ADW_DEBUG_COLOR_SCHEME=prefer-dark abrir escuro
captura 3-escuro.png
fechar

ls -l "$saida"
