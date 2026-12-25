#!/usr/bin/env bash
# Baixa UM arquivo do release publicado mais novo para publicado/ e confere o SHA256SUMS.
# Escreve `arquivo=<caminho>` em $GITHUB_OUTPUT. Falha se nenhum arquivo, ou mais de um, casa com o
# padrão. Com --opcional (os pacotes ARM podem ser anexados depois), a ausência só vira um aviso.
#
# Uso: scripts/pacote/baixar-publicado.sh [--opcional] 'countpdfsimple_*_amd64.deb'   (precisa do gh)
set -euo pipefail

opcional=0
if [ "${1:-}" = --opcional ]; then opcional=1; shift; fi
padrao="${1:?uso: baixar-publicado.sh [--opcional] PADRÃO}"
repo="${GITHUB_REPOSITORY:-Vini20-foss/CountPDFSimple}"

# A tag sai uma vez só: um release publicado no meio do caminho não mistura as duas consultas.
tag="$(gh api "repos/$repo/releases/latest" --jq .tag_name)"
lista="$(gh api "repos/$repo/releases/tags/$tag" --jq '.assets[].name')"
nomes=()
while IFS= read -r n; do
    # shellcheck disable=SC2053 # o padrão é um glob de propósito
    if [[ "$n" == $padrao ]]; then nomes+=("$n"); fi
done <<<"$lista"
case "${#nomes[@]}" in
    1) nome="${nomes[0]}" ;;
    0)
        if [ "$opcional" = 1 ]; then
            echo "::warning::o release $tag não tem $padrao: nada a testar"
            exit 0
        fi
        echo "::error::o release $tag não tem $padrao"
        exit 1
        ;;
    *)
        echo "::error::o release $tag tem mais de um $padrao: ${nomes[*]}"
        exit 1
        ;;
esac
mkdir -p publicado
gh release download "$tag" --repo "$repo" --dir publicado --clobber --pattern "$nome" --pattern SHA256SUMS
linha="$(grep -F "  $nome" publicado/SHA256SUMS)" || { echo "$nome não está no SHA256SUMS" >&2; exit 1; }
(cd publicado && printf '%s\n' "$linha" | sha256sum -c -)
echo "arquivo=publicado/$nome" >>"${GITHUB_OUTPUT:-/dev/stdout}"
