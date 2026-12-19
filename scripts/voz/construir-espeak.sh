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

cmake -S "$fonte" -B "$obra" -DCMAKE_BUILD_TYPE=Release \
    -DBUILD_SHARED_LIBS=OFF \
    -DUSE_ASYNC=OFF -DUSE_LIBPCAUDIO=OFF -DUSE_MBROLA=OFF \
    -DUSE_KLATT=OFF -DUSE_SPEECHPLAYER=OFF -DUSE_LIBSONIC=OFF >/dev/null
cmake --build "$obra" -j"$(nproc)" >/dev/null

# confere as opções: nada de áudio nem thread no que vai para o processo confinado
grep -q '^USE_ASYNC:BOOL=OFF' "$obra/CMakeCache.txt"
grep -q '^USE_LIBPCAUDIO:BOOL=OFF' "$obra/CMakeCache.txt"

mkdir -p "$saida/lib" "$saida/include"
cp "$obra/src/libespeak-ng/libespeak-ng.a" "$obra/src/ucd-tools/libucd.a" \
   "$obra/src/speechPlayer/libspeechPlayer.a" "$saida/lib/"
cp -r "$fonte/src/include/espeak-ng" "$saida/include/"
rm -rf "$saida/espeak-ng-data"
cp -r "$obra/espeak-ng-data" "$saida/"
echo "espeak-ng $TAG ($COMMIT) em $saida"
