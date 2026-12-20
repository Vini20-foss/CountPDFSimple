#!/bin/sh
# Registra o ambiente de execução do CI (docs/manual/src/desenvolvimento/ci.md): kernel, LSMs, ABI do Landlock,
# estado do seccomp, versões de GTK/libadwaita/poppler e do Rust. Só informa: o que decide
# aprovação são os testes (o confinamento falha fechado se o kernel não servir).
# Escreve no stdout e, no GitHub Actions, também no resumo do job.
set -eu

dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT

# ABI do Landlock: landlock_create_ruleset(NULL, 0, LANDLOCK_CREATE_RULESET_VERSION).
# O número da syscall (444) é o mesmo em x86_64 e aarch64 (tabela genérica).
cat > "$dir/abi.c" <<'EOF'
#include <errno.h>
#include <stdio.h>
#include <string.h>
#include <sys/syscall.h>
#include <unistd.h>
#ifndef SYS_landlock_create_ruleset
#define SYS_landlock_create_ruleset 444
#endif
int main(void) {
    long abi = syscall(SYS_landlock_create_ruleset, NULL, 0, 1U);
    if (abi < 0) {
        printf("indisponível (%s)\n", strerror(errno));
        return 0;
    }
    printf("%ld\n", abi);
    return 0;
}
EOF
cc -O0 -o "$dir/abi" "$dir/abi.c"

versao() {
    pkg-config --modversion "$1" 2>/dev/null || echo "ausente"
}

lsm=$(cat /sys/kernel/security/lsm 2>/dev/null || echo "indisponível (securityfs não montado)")
seccomp=$(grep '^Seccomp:' /proc/self/status | awk '{print $2}')
case "$seccomp" in
    0) seccomp_txt="0 (sem filtro externo)" ;;
    2) seccomp_txt="2 (já há filtro externo: container/sandbox)" ;;
    *) seccomp_txt="$seccomp" ;;
esac
nnp=$(grep '^NoNewPrivs:' /proc/self/status | awk '{print $2}')
userns=$(cat /proc/sys/kernel/apparmor_restrict_unprivileged_userns 2>/dev/null || echo "n/d")
distro=$(. /etc/os-release && echo "$PRETTY_NAME")

relatorio=$(cat <<EOF
| Item | Valor |
|---|---|
| Job | ${CPS_JOB:-local} |
| Distribuição | $distro |
| Arquitetura | $(uname -m) |
| Kernel | $(uname -r) |
| LSMs | $lsm |
| Landlock ABI | $("$dir/abi") |
| Seccomp do processo de teste | $seccomp_txt |
| NoNewPrivs herdado | $nnp |
| apparmor_restrict_unprivileged_userns | $userns |
| GTK 4 | $(versao gtk4) |
| libadwaita | $(versao libadwaita-1) |
| poppler-glib | $(versao poppler-glib) |
| cairo | $(versao cairo) |
| fontconfig | $(versao fontconfig) |
| rustc | $(rustc --version 2>/dev/null || echo ausente) |
EOF
)

echo "$relatorio"
if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
    {
        echo "### Ambiente: ${CPS_JOB:-local}"
        echo
        echo "$relatorio"
        echo
    } >> "$GITHUB_STEP_SUMMARY"
fi
