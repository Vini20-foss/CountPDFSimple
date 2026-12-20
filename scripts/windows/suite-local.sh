#!/usr/bin/env bash
# Suíte do job `windows` do CI (.github/workflows/ci.yml) na bancada local, no shell UCRT64.
# Log completo em target/suite-local.log. Uso, a partir do PowerShell:
#   $env:MSYSTEM='UCRT64'; $env:CHERE_INVOKING='1'
#   & C:\msys64\usr\bin\bash.exe -l scripts/windows/suite-local.sh
# Pré-requisitos: docs/manual/src/desenvolvimento/bancada-windows.md (ASLR e leitura do AppContainer).
set -u
raiz="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$raiz" || exit 1
mkdir -p target
log="$raiz/target/suite-local.log"

{
  echo "=== ambiente"
  date
  cmd.exe //c ver 2>/dev/null | tr -d '\r' | grep -v '^$'
  rustc --version
  pkgconf --modversion poppler-glib cairo gtk4 libadwaita-1

  echo "=== diagnóstico da sandbox (informativo)"
  # --bins: `cargo test -p gui` não recompila o cps.exe, e um cps.exe velho com renderizador
  # novo (ou o contrário) engana quem abre o leitor depois da suíte.
  cargo build --locked -p gui -p render --bins --example diagnostico_sandbox 2>&1 | tail -1
  ./target/debug/examples/diagnostico_sandbox.exe "$(cygpath -w "$PWD/target/debug/cps-render.exe")" 2>&1

  echo "=== portáveis, transporte e confinamento"
  cargo test --locked -p protocolo -p telemetria -p transporte -p confinamento 2>&1
  echo "rc1=$?"

  echo "=== renderizador confinado, sondas e GUI"
  cargo test --locked --no-fail-fast -p render -p gui 2>&1
  echo "rc2=$?"
} > "$log" 2>&1

grep -E "^=== |^test result|FAILED|^rc[12]=|: 0x|: ok" "$log"
echo "log completo: $log"
