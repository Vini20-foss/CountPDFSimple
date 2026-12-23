#!/usr/bin/env bash
# Roda um comando demorado (fuzz, mutação, compilação) sem travar o computador: limita a memória, a
# CPU e o número de processos do conjunto, e roda um por vez.
#
# Uso: scripts/pesado.sh COMANDO [ARGUMENTOS...]
#   Ex.: scripts/pesado.sh cargo +nightly fuzz run -s none decodificador -- -max_total_time=600
#
# Precisa de um Linux com systemd e sessão de usuário aberta. Não precisa de root.
#
# Ajustes, por variável de ambiente:
#   CPS_MEM        memória máxima do conjunto, em % da RAM ou valor (padrão 50%; ex.: 6G)
#   CPS_JOBS       núcleos usados (padrão: todos menos um)
#   CPS_TMPDIR     pasta temporária, fora do projeto (padrão ~/.cache/countpdfsimple)
#   CPS_LIVRE_GB   espaço livre exigido na pasta temporária (padrão 10)
set -euo pipefail

erro() { echo "pesado.sh: $1" >&2; exit "${2:-64}"; }

[ "$#" -gt 0 ] || erro "uso: scripts/pesado.sh COMANDO [ARGUMENTOS...]"
[ "$(id -u)" != 0 ] || erro "rode como usuário comum, não como root"
command -v systemd-run >/dev/null || erro "precisa do systemd (systemd-run)" 69

raiz="$(cd "$(dirname "$0")/.." && pwd)"
nucleos="$(nproc)"
jobs="${CPS_JOBS:-$((nucleos > 1 ? nucleos - 1 : 1))}"
mem="${CPS_MEM:-50%}"
livre_min="${CPS_LIVRE_GB:-10}"

# Fora do projeto: o cargo-mutants copia o projeto inteiro para cá, e copiaria a própria cópia. No
# disco, e não em /tmp, que em muitas distribuições fica na memória.
temp="$(realpath -m "${CPS_TMPDIR:-${XDG_CACHE_HOME:-$HOME/.cache}/countpdfsimple}")"
case "$temp/" in "$raiz"/*) erro "a pasta temporária não pode ficar dentro do projeto: $temp" ;; esac
mkdir -p -m 0700 "$temp"
livre="$(df --output=avail -BG "$temp" | tail -1 | tr -dc '0-9')"
[ "$livre" -ge "$livre_min" ] || erro "só $livre GiB livres em $temp (mínimo $livre_min)" 69

exec 9>"$temp/.vez"
flock -n 9 || { echo "pesado.sh: esperando outro comando terminar" >&2; flock 9; }

echo "pesado.sh: memória=$mem, núcleos=$jobs, temporários em $temp" >&2
unidade="cps-pesado-$$"
rc=0
# O `9>&-` impede que um processo esquecido segure a vez.
systemd-run --user --scope --quiet --collect --unit="$unidade" \
    -p MemoryMax="$mem" -p MemorySwapMax=0 -p CPUQuota="$((jobs * 100))%" -p TasksMax=512 \
    env TMPDIR="$temp" CARGO_BUILD_JOBS="$jobs" nice -n 10 "$@" 9>&- || rc=$?
# Um teste interrompido pode deixar processos para trás: encerra o que sobrou.
systemctl --user stop "$unidade.scope" >/dev/null 2>&1 || true
exit "$rc"
