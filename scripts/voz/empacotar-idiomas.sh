#!/usr/bin/env bash
# Gera a base da voz interna e os pacotes de idioma (.cpsvoz) a partir do motor compilado por
# scripts/voz/construir-espeak.sh. Plano: docs/opencode/plano-voz-camada2.md (seção 4).
#
# Uso: scripts/voz/empacotar-idiomas.sh [espeak-ng-data] [saída]
#   padrão: target/espeak-ng/espeak-ng-data → target/voz-pacotes
# Saída: <saída>/base/espeak-ng-data (núcleo + pt + en, vai com o leitor),
#        <saída>/cps-voz-<código>-<versão>.cpsvoz (um por idioma, para o Release),
#        <saída>/SHA384SUMS.
# Imprime a tabela de hashes de crates/voz/src/manifesto.rs e confere contra a compilada: se
# o motor mudou, cole a tabela nova no manifesto e rode de novo. Só Linux.
# CPS_VOZ_CONFERIR=0: só avisa se algum pacote divergir (builds de distro, que instalam a base).
set -euo pipefail

raiz="$(cd "$(dirname "$0")/../.." && pwd)"
dados="$(realpath "${1:-$raiz/target/espeak-ng/espeak-ng-data}")"
saida="$(realpath -m "${2:-$raiz/target/voz-pacotes}")"

cd "$raiz"
cargo build -q -p voz --features gerador --bin cps-voz-pacote
bin="$raiz/target/debug/cps-voz-pacote"
mkdir -p "$saida"
echo "Tabela para crates/voz/src/manifesto.rs:"
"$bin" gerar "$dados" "$saida"
if [ "${CPS_VOZ_CONFERIR:-1}" = 0 ]; then
    # Builds de distro (PKGBUILD, Flatpak) instalam só a base; os pacotes que valem são os do
    # Release, conferidos no CI. Aqui a divergência só é relatada, sem falhar o build.
    "$bin" conferir "$saida" || echo "aviso: pacotes deste build diferem do manifesto (CPS_VOZ_CONFERIR=0)" >&2
else
    "$bin" conferir "$saida"
fi
echo "base: $(du -sh "$saida/base/espeak-ng-data" | cut -f1) em $saida/base/espeak-ng-data"
