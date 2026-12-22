#!/usr/bin/env bash
# Avisa quais pacotes do MSYS2 que vão no instalador têm versão mais nova no repositório: são as
# DLLs que leem o PDF (poppler, FreeType, libjpeg...), e correção de segurança chega por elas.
#
# Só consulta: usa uma cópia do banco do pacman numa pasta temporária, sem instalar nada e sem
# mexer no banco do sistema (um `pacman -Sy` solto deixaria a instalação em atualização parcial).
#
# Uso (bash do MSYS2 UCRT64): scripts/windows/conferir-dlls.sh LISTA
#   LISTA   arquivo com um pacote por linha (share/licenses/PACOTES-MSYS2.txt)
# Saída: 0 = em dia; 1 = há atraso; 2 = não deu para conferir (sem rede, por exemplo).
set -uo pipefail

lista="${1:?uso: conferir-dlls.sh LISTA}"
[ -r "$lista" ] || { echo "não li $lista" >&2; exit 2; }

banco="$(mktemp -d)" || exit 2
trap 'rm -rf "$banco"' EXIT
mkdir "$banco/sync"
cp -r /var/lib/pacman/local "$banco/" || exit 2
if ! LC_ALL=C pacman -Sy --dbpath "$banco" --logfile /dev/null >/dev/null 2>&1; then
    echo "não deu para consultar os repositórios do MSYS2: versões das DLLs não conferidas" >&2
    exit 2
fi

atrasados="$(LC_ALL=C pacman -Qu --dbpath "$banco" 2>/dev/null | tr -d '\r' |
    awk 'NR == FNR { sub(/\r$/, ""); vai[$1]; next } $1 in vai' "$lista" -)"
if [ -z "$atrasados" ]; then
    echo "DLLs em dia com os repositórios do MSYS2"
    exit 0
fi
echo "AVISO: DLLs do pacote com versão mais nova (atualize com pacman -Syu e gere de novo):" >&2
printf '%s\n' "$atrasados" | sed 's/^/  /' >&2
exit 1
