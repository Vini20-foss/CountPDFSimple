#!/usr/bin/env bash
# Parte MSYS2 do verificar-vm.ps1: roda os mesmos passos do job "windows" do CI e grava cada
# saída em relatorio-vm/, com o código de saída de cada passo em resumo.txt. Não para no
# primeiro erro: numa VM o objetivo é colher tudo de uma vez. Nada é afrouxado: os testes
# rodam com a sandbox completa, e o diagnóstico só informa.
set -uo pipefail

raiz="$(cd "$(dirname "$0")/../.." && pwd)"
saida="$raiz/relatorio-vm"
rm -rf "$saida"
mkdir -p "$saida"
resumo="$saida/resumo.txt"
cd "$raiz"

passo() {
    local nome="$1"
    shift
    echo "== $nome"
    "$@" > "$saida/$nome.log" 2>&1
    local codigo=$?
    printf '%-28s saída %s\n' "$nome" "$codigo" | tee -a "$resumo"
}

{
    echo "Windows: ${CPS_WINDOWS:-desconhecido}"
    echo "Commit: $(cat COMMIT 2>/dev/null || git rev-parse --short HEAD 2>/dev/null || echo '?')"
    rustc --version
    pkgconf --modversion poppler-glib cairo gtk4 libadwaita-1 | paste -sd' '
    echo
} > "$resumo"

passo 1-build cargo build --locked -p render -p gui --bins --example diagnostico_sandbox
passo 2-diagnostico ./target/debug/examples/diagnostico_sandbox.exe "$(cygpath -w "$PWD/target/debug/cps-render.exe")"
passo 3-testes-base cargo test --locked -p protocolo -p telemetria -p transporte -p confinamento
passo 4-testes-render-gui cargo test --locked --no-fail-fast -p render -p gui
if [ "${1:-}" != "--sem-capturas" ]; then
    # As coordenadas das dicas supõem a tela do runner (1024x768); noutra resolução as
    # capturas 1 e 4 continuam valendo.
    passo 5-capturas bash scripts/windows/capturas-ci.sh
    [ -d capturas ] && cp capturas/*.png capturas/*.log "$saida/" 2>/dev/null
fi

# Tira do relatório o que identifica a pessoa ou a máquina.
usuario="${USERNAME:-}"
maquina="${COMPUTERNAME:-}"
for arquivo in "$saida"/*.log "$resumo"; do
    [ -n "$usuario" ] && sed -i "s/$usuario/<usuario>/gI" "$arquivo"
    [ -n "$maquina" ] && sed -i "s/$maquina/<maquina>/gI" "$arquivo"
done

echo
cat "$resumo"
