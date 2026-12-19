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
# Windows PowerShell 5.1 vem em todo Windows; o pwsh 7 não está no PATH do MSYS2.
powershell="$(cygpath -u "$SYSTEMROOT")/System32/WindowsPowerShell/v1.0/powershell.exe"
captura() { "$powershell" -NoProfile -ExecutionPolicy Bypass -File "$(cygpath -w "$raiz/scripts/windows/captura.ps1")" -Saida "$(cygpath -w "$saida/$1")" "${@:2}"; }

abrir() {
    CPS_DEPURAR_DICAS=1 CPS_SEM_DOACAO=1 "$cps" "$pdf" > "$saida/cps-$1.log" 2>&1 &
    sleep 12
}
fechar() {
    taskkill //F //IM cps.exe > /dev/null 2>&1 || true
    taskkill //F //IM cps-render.exe > /dev/null 2>&1 || true
    sleep 2
}

abrir claro
captura 1-claro.png
# Botão de zoom + no cabeçalho: parado 2,5 s = cartão de dica do controle.
captura 2-dica-zoom.png -CursorX 797 -CursorY 52 -Espera 2500
# Centro da tela, área da página: movimento real + 2,5 s parado = cartão da região.
captura 3-dica-regiao.png -CursorX 512 -CursorY 420 -Espera 2500
fechar

ADW_DEBUG_COLOR_SCHEME=prefer-dark abrir escuro
captura 4-escuro.png
captura 5-escuro-dica-zoom.png -CursorX 797 -CursorY 52 -Espera 2500
fechar

ls -l "$saida"
for log in "$saida"/cps-*.log; do
    echo "::group::$(basename "$log")"
    cat "$log"
    echo "::endgroup::"
done

# O artefato fica no armazenamento do GitHub; a cópia em base64 no log deixa as imagens
# legíveis por quem só tem acesso à API de logs.
for png in "$saida"/*.png; do
    echo "::group::base64 $(basename "$png")"
    echo "=== INICIO $(basename "$png") ==="
    base64 -w 0 "$png"
    echo
    echo "=== FIM $(basename "$png") ==="
    echo "::endgroup::"
done
