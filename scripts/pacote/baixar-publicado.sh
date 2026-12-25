#!/usr/bin/env bash
# Baixa UM arquivo do release publicado mais novo para publicado/ e confere o SHA256SUMS.
# Escreve `arquivo=<caminho>` em $GITHUB_OUTPUT. Se o release ainda não tem o arquivo (os pacotes
# ARM podem ser anexados depois), avisa e sai com 0 sem escrever nada.
#
# Uso: scripts/pacote/baixar-publicado.sh 'countpdfsimple_*_amd64.deb'   (precisa do gh)
set -euo pipefail

padrao="${1:?uso: baixar-publicado.sh PADRÃO}"
repo="${GITHUB_REPOSITORY:-Vini20-foss/CountPDFSimple}"
nomes="$(gh release view --repo "$repo" --json assets --jq '.assets[].name')"
nome=
while IFS= read -r n; do
    # shellcheck disable=SC2053 # o padrão é um glob de propósito
    if [[ "$n" == $padrao ]]; then nome="$n"; fi
done <<<"$nomes"
if [ -z "$nome" ]; then
    echo "::warning::o release mais novo não tem $padrao: nada a testar"
    exit 0
fi
mkdir -p publicado
gh release download --repo "$repo" --dir publicado --clobber --pattern "$nome" --pattern SHA256SUMS
linha="$(grep -F "  $nome" publicado/SHA256SUMS)" || { echo "$nome não está no SHA256SUMS" >&2; exit 1; }
(cd publicado && printf '%s\n' "$linha" | sha256sum -c -)
echo "arquivo=publicado/$nome" >>"${GITHUB_OUTPUT:-/dev/stdout}"
