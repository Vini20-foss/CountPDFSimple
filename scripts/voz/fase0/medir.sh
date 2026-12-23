#!/usr/bin/env bash
# Fase 0 da voz própria: compila o motor mínimo e mostra o que ele faz no sistema.
# Esperado: nenhum socket/connect/clone/clone3/memfd_create em toda a execução, e os 9 idiomas
# da interface gerando amostras. Uso: scripts/voz/fase0/medir.sh   (precisa de strace)
set -euo pipefail
raiz="$(cd "$(dirname "$0")/../../.." && pwd)"
esp="$raiz/target/espeak-ng"
"$raiz/scripts/voz/construir-espeak.sh" "$esp"
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
cc -O2 -I"$esp/include" -o "$tmp/sintese" "$raiz/scripts/voz/fase0/sintese.c" \
    "$esp/lib/libespeak-ng.a" "$esp/lib/libucd.a" "$esp/lib/libspeechPlayer.a" -lm -lstdc++
echo "== dependências dinâmicas:"; ldd "$tmp/sintese" | awk '{print "   " $1}'
echo "== idiomas:"
for v in pt en es ru cmn ar hi ko ja; do
    printf '   %-4s ' "$v"; "$tmp/sintese" "$esp" "$v" "Тест مرحبا 你好 नमस्ते テスト 안녕 hello hola olá" 2>&1
done
echo "== syscalls de rede/thread/exec (deve vir vazio, só o execve inicial):"
strace -f -qq -e trace=socket,connect,clone,clone3,memfd_create,execve \
    "$tmp/sintese" "$esp" pt "teste" 2>&1 | grep -v '^amostras' | sed 's/^/   /'
echo "== vetores dos CVE-2023-49990..49994 (do próprio espeak-ng; rc=0 = não travou):"
for c in "$esp"/fonte/tests/crash_vectors/cve-*.txt; do
    rc=0; ESPEAK_DATA_PATH="$esp" "$esp/obra/src/espeak-ng" -f "$c" -w /dev/null >/dev/null 2>&1 || rc=$?
    echo "   $(basename "$c" .txt) rc=$rc"
done
