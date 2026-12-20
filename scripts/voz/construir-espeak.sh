#!/usr/bin/env bash
# Compila o motor espeak-ng da voz própria do Linux (camada 2): estático, sem fila assíncrona
# (thread), sem saída de áudio (libpcaudio/PulseAudio), sem MBROLA/Klatt/speech-player/sonic.
# Plano e medições: docs/opencode/plano-voz-camada2.md.
#
# Uso: scripts/voz/construir-espeak.sh [pasta-de-saída]   (padrão: target/espeak-ng)
# Saída: <pasta>/lib/{libespeak-ng.a,libucd.a,libspeechPlayer.a}, <pasta>/include,
#        <pasta>/espeak-ng-data (núcleo + os 114 dicionários).
# Precisa de git, cmake, make e um compilador C/C++. Só Linux; não é usado no Windows.
set -euo pipefail

TAG=1.52.0
# Commit da tag conferido em 2026-12-19. Tag movida = falha, não compila outra coisa.
COMMIT=4870adfa25b1a32b4361592f1be8a40337c58d6c
REPO=https://github.com/espeak-ng/espeak-ng.git

raiz="$(cd "$(dirname "$0")/../.." && pwd)"
saida="$(realpath -m "${1:-$raiz/target/espeak-ng}")"
fonte="$saida/fonte"
obra="$saida/obra"

if [ ! -d "$fonte/.git" ]; then
    rm -rf "$fonte"
    git clone -q --depth 1 --branch "$TAG" "$REPO" "$fonte"
fi
atual="$(git -C "$fonte" rev-parse HEAD)"
if [ "$atual" != "$COMMIT" ]; then
    echo "espeak-ng $TAG aponta para $atual, esperado $COMMIT — recusado" >&2
    exit 1
fi
# Correção nossa (espeak-ng-ordem-estavel.patch): o compilador de dicionários desempatava
# grupos de regras de mesmo nome pelo endereço no heap, e o ja_dict saía em ordem diferente
# conforme a distro (glibc/alocador). Com ela os pacotes de idioma são reprodutíveis em qualquer
# Linux. A árvore volta ao commit fixado antes, para o patch entrar sempre sobre o original.
git -C "$fonte" reset -q --hard "$COMMIT"
git -C "$fonte" apply "$raiz/scripts/voz/espeak-ng-ordem-estavel.patch"

# SONIC_LIB/SONIC_INC preenchidos: sem eles o cmake/deps.cmake do 1.52.0 baixa o sonic do GitHub
# na configuração, mesmo com USE_LIBSONIC=OFF (só é usado com ele ligado). Assim o build do
# motor roda sem rede (makepkg em chroot, Flatpak). Um _deps de configuração antiga sai antes.
rm -rf "$obra/_deps"
cmake -S "$fonte" -B "$obra" -DCMAKE_BUILD_TYPE=Release \
    -DBUILD_SHARED_LIBS=OFF \
    -DUSE_ASYNC=OFF -DUSE_LIBPCAUDIO=OFF -DUSE_MBROLA=OFF \
    -DUSE_KLATT=OFF -DUSE_SPEECHPLAYER=OFF -DUSE_LIBSONIC=OFF \
    -DSONIC_LIB=nao-usado -DSONIC_INC=nao-usado >/dev/null
cmake --build "$obra" -j"$(nproc)" >/dev/null

# confere as opções: nada de áudio nem thread no que vai para o processo confinado
grep -q '^USE_ASYNC:BOOL=OFF' "$obra/CMakeCache.txt"
grep -q '^USE_LIBPCAUDIO:BOOL=OFF' "$obra/CMakeCache.txt"
# e nada baixado durante a configuração
if [ -d "$obra/_deps" ]; then echo "o cmake baixou dependências ($obra/_deps)" >&2; exit 1; fi

mkdir -p "$saida/lib" "$saida/include"
cp "$obra/src/libespeak-ng/libespeak-ng.a" "$obra/src/ucd-tools/libucd.a" \
   "$obra/src/speechPlayer/libspeechPlayer.a" "$saida/lib/"
cp -r "$fonte/src/include/espeak-ng" "$saida/include/"
rm -rf "$saida/espeak-ng-data"
cp -r "$obra/espeak-ng-data" "$saida/"
echo "espeak-ng $TAG ($COMMIT) em $saida"
