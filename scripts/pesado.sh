#!/usr/bin/bash
# @v 1.0 · 2026-12-11 (adaptado do pesado.sh 1.7 do wifi-lab)
# @C 1.7 · 2026-12-02: TMPDIR padrão no SSD separado (Backup/Experimentos,
#                      nvme0n1p3 btrfs); o teto de E/S continua só no SSD do sistema (sda/dm-0) e
#                      o SSD separado roda solto. O `io.max` do dm-0 é escrito dentro do scope:
#                      o systemd resolve caminho de dm para 8:0 e não aceita `254:0`.
# @C 1.6 · 2026-12-02: teto em DOIS dispositivos: a fonte do btrfs (dm-0, 254:0) e o disco
#                      físico (sda, 8:0). O io.stat do cgroup cobra os dois; só 8:0 deixava a
#                      fila do dm-0 sem teto e o PSI ainda subia (57–82% com 12 MB/s).
# @C 1.5 · 2026-12-02: teto padrão 12 MB/s (escrita e leitura), a pedido. O `io` está delegado
#                      ao user@.service (drop-in 90-delegar-io.conf), então `--user` aplica
#                      io.max sem Polkit; medido no scope: rbps/wbps=12000000.
# @C 1.4 · 2026-12-02: volta ao scope `--user` (sem Polkit): o controlador `io` agora é delegado ao
#                      user@.service (drop-in 90-delegar-io.conf, claude/claude_execs/delegar-io).
#                      Medido 02/12: io.max no scope --user; 200 MB aleatórios a ~18 MB/s com teto
#                      de 20 MB (writeback via btrfs+dm-crypt incluído). A guarda exit 78 continua.
# @C 1.3 · 2026-12-01: + teto de E/S (io.max) no scope de SISTEMA, não `--user`: o user.slice
#                      não tem o controlador `io` delegado e o teto era aceito e ignorado (medido:
#                      scope sem io.max). BPS é o knob confiável para escrita bufferizada (btrfs
#                      tem cgroup writeback); IOPS é apenas uma guarda grossa. O processo
#                      continua uid 1000, só o cgroup muda. Defaults p/ SSD SATA comum:
#                      escrita 20 MB/s, leitura 60 MB/s, IOPS 800/2500. O script FALHA se o
#                      io.max não estiver no cgroup (nunca mais no-op silencioso).
# @C 1.2 · 2026-11-29: + teto POR PROCESSO (ulimit -v) dentro do de grupo: um mutante com laço de alocação
#                      chegou a 6 GB e o OOM do grupo matou a rodada inteira (19:51)
# @C 1.1 · 2026-11-29: TMPDIR fora da árvore do projeto (o cargo mutants copiava a cópia: ENAMETOOLONG)
# @C 1.0 · 2026-11-29: teto de GRUPO para comandos pesados (compilação, testes, mutações) — o
#                      ulimit -v por processo não limitava a soma; o host engasgou (29/11)
#
# Uso (como usuário, nunca root):  scripts/pesado.sh cargo test --offline --workspace
#
# - Teto real e somado (scope `--user`; medido 29/11: MemoryMax mata ao passar do teto,
#   CPUQuota=50% entrega exatamente 50%): memória, swap 0, CPU, número de processos, E/S.
# - Um comando pesado por vez (flock): compilação e mutações nunca concorrem.
# - Temporários no disco e FORA da árvore do projeto (~/.cache/countpdfsimple-tmp), não no /tmp
#   (tmpfs = RAM): o cargo mutants copia o projeto inteiro para o TMPDIR — dentro do projeto,
#   ele copiaria a própria cópia (medido 29/11: ENAMETOOLONG).
# - Disco: io.max no scope `--user` (exige `io` delegado ao user@.service — drop-in
#   /etc/systemd/system/user@.service.d/90-delegar-io.conf). O teto evita a disputa que
#   travava o host (PSI io full ~78% em 01/12) e é conferido no cgroup antes de rodar.
#   Teste com dados compressíveis engana: o btrfs (zstd) quase não grava zeros.
# - Teto por processo (ulimit -v, CPS_PROC_MEM_KB) DENTRO do de grupo: um processo que
#   dispara (ex.: mutante com laço de alocação) falha sozinho em vez de levar o grupo todo.
# Ajustes: CPS_MEM (6G), CPS_CPU (400%), CPS_JOBS (4), CPS_LIVRE_GB (10),
#          CPS_PROC_MEM_KB (4194304 = 4 GiB), CPS_IO_WRITE_MB (12),
#          CPS_IO_READ_MB (12), CPS_IO_WRITE_IOPS (800), CPS_IO_READ_IOPS (2500),
#          CPS_IO_DEV (um dispositivo; padrão = fonte do btrfs + disco físico),
#          CPS_TMPDIR (padrão /run/media/error/Backup/Experimentos/countpdfsimple-tmp;
#          0 desliga cada teto.
set -u -e -o pipefail

[ "$(id -u)" != 0 ] || { echo "pesado.sh: não rode como root" >&2; exit 64; }
[ "$#" -gt 0 ] || { echo "uso: scripts/pesado.sh COMANDO [ARGS...]" >&2; exit 64; }

RAIZ=$(cd -- "$(dirname -- "$(readlink -f -- "$0")")/.." && pwd)
MEM=${CPS_MEM:-6G}
CPU=${CPS_CPU:-400%}
JOBS=${CPS_JOBS:-4}
LIVRE_GB=${CPS_LIVRE_GB:-10}
PROC_MEM_KB=${CPS_PROC_MEM_KB:-4194304}
IO_WRITE_MB=${CPS_IO_WRITE_MB:-12}
IO_READ_MB=${CPS_IO_READ_MB:-12}
IO_WRITE_IOPS=${CPS_IO_WRITE_IOPS:-800}
IO_READ_IOPS=${CPS_IO_READ_IOPS:-2500}
IO_DEV=${CPS_IO_DEV:-}
IO_DEVS=()
if [ -z "$IO_DEV" ]; then
    src=$(findmnt -no SOURCE -T "$RAIZ" 2>/dev/null || true)
    src=${src%%\[*}                       # btrfs devolve /dev/x[/subvol]
    # Dois níveis: o dispositivo que o btrfs usa (ex.: /dev/mapper/luks-… = 254:0) e o
    # disco físico por baixo (ex.: /dev/sda = 8:0). O teto no dm-0 segura a fila que o
    # workload enxerga; o do disco segura a escrita física.
    [ -n "$src" ] && IO_DEVS+=("$src")
    [ -n "$src" ] && base=$(lsblk -no NAME -s "$src" 2>/dev/null | tail -1 | sed 's/^[^A-Za-z0-9]*//')
    [ -n "${base:-}" ] && IO_DEVS+=("/dev/$base")
else
    IO_DEVS=("$IO_DEV")
fi
UNIQ=()
for d in "${IO_DEVS[@]}"; do
    case " ${UNIQ[*]:-} " in *" $d "*) ;; *) UNIQ+=("$d") ;; esac
done
IO_DEVS=("${UNIQ[@]}")
[ "${#IO_DEVS[@]}" -gt 0 ] || IO_DEVS=(/dev/sda)  # último recurso; a guarda confirma no io.max

TEMP=${CPS_TMPDIR:-/run/media/error/Backup/Experimentos/countpdfsimple-tmp}
case "$TEMP" in "$RAIZ"/*) echo "pesado.sh: TMPDIR dentro do projeto ($TEMP) — recusado" >&2; exit 64 ;; esac
mkdir -p -m 0700 "$TEMP" "$RAIZ/trabalho"
case "$(findmnt -no OPTIONS -T "$TEMP" 2>/dev/null || true)" in
    *noexec*) echo "pesado.sh: TMPDIR em filesystem noexec ($TEMP) — recusado" >&2; exit 64 ;;
esac
livre=$(df --output=avail -BG "$RAIZ" | tail -1 | tr -dc '0-9')
if [ "$livre" -lt "$LIVRE_GB" ]; then
    echo "pesado.sh: só ${livre} GiB livres em $RAIZ (mínimo ${LIVRE_GB}) — recusado" >&2
    exit 69
fi
livre_temp=$(df --output=avail -BG "$TEMP" | tail -1 | tr -dc '0-9')
if [ "$livre_temp" -lt "$LIVRE_GB" ]; then
    echo "pesado.sh: só ${livre_temp} GiB livres em $TEMP (mínimo ${LIVRE_GB}) — recusado" >&2
    exit 69
fi
# Se o TMPDIR foi apontado para outro SSD, ele PRECISA estar realmente em outro dispositivo;
# se o Backup estiver desmontado, `mkdir` cairia no root (o mesmo SSD do sistema).
dev_raiz=$(findmnt -no SOURCE -T "$RAIZ" 2>/dev/null | sed 's/\[.*//')
dev_temp=$(findmnt -no SOURCE -T "$TEMP" 2>/dev/null | sed 's/\[.*//')
if [ -z "$dev_temp" ] || [ "$dev_temp" = "$dev_raiz" ]; then
    echo "pesado.sh: TMPDIR no mesmo dispositivo do projeto ($dev_temp) — recusado" >&2
    echo "pesado.sh: monte o disco separado ou aponte CPS_TMPDIR para ele" >&2
    exit 64
fi

OFFLINE=true
if [ -n "${CPS_NET:-}" ]; then OFFLINE=false; fi

exec 9>"$RAIZ/trabalho/.pesado.lock"
if ! flock -n 9; then
    echo "pesado.sh: outro comando pesado está rodando — esperando a vez" >&2
    flock 9
fi

echo "pesado.sh: teto memória=$MEM (swap 0) por-processo=$((PROC_MEM_KB / 1024))M cpu=$CPU tarefas=512 jobs=$JOBS | E/S ${IO_DEVS[*]} escrita=${IO_WRITE_MB}MB/s leitura=${IO_READ_MB}MB/s iops=${IO_WRITE_IOPS}/${IO_READ_IOPS} | TMPDIR=$TEMP" >&2
ulimit -f 4194304          # 4 GiB por arquivo
if [ "$PROC_MEM_KB" -gt 0 ]; then
    ulimit -v "$PROC_MEM_KB"   # endereçamento por processo (o de grupo continua valendo)
fi
# CPS_PROC_MEM_KB=0 desliga só o ulimit -v: o ASan reserva ~15 TB de shadow VIRTUAL e
# falharia com o limite; o MemoryMax do cgroup continua valendo para a memória residente.

# `io.max` só existe se o controlador `io` estiver no cgroup. Sem a delegação ao user@.service
# o `--user` aceitaria o teto sem aplicá-lo; a guarda abaixo escreve e confere, abortando se
# não conseguir. O systemd resolve caminho de dm para o disco físico (8:0), então o teto do
# dm-0 (254:0) é escrito no io.max diretamente, pelo próprio scope.
IO_SPECS=()
for d in "${IO_DEVS[@]}"; do
    mm=$(lsblk -no MAJ:MIN -d "$d" 2>/dev/null | tr -d '[:space:]')
    [ -n "$mm" ] && IO_SPECS+=("$mm")
done
UNIQ_MM=()
for mm in "${IO_SPECS[@]}"; do
    case " ${UNIQ_MM[*]:-} " in *" $mm "*) ;; *) UNIQ_MM+=("$mm") ;; esac
done
IO_SPECS=("${UNIQ_MM[@]}")
[ "${#IO_SPECS[@]}" -gt 0 ] || IO_SPECS=(8:0)

IO_LINES=()
for mm in "${IO_SPECS[@]}"; do
    line="$mm"
    [ "$IO_WRITE_MB" -gt 0 ] && line="$line wbps=$((IO_WRITE_MB * 1000000))"
    [ "$IO_READ_MB" -gt 0 ] && line="$line rbps=$((IO_READ_MB * 1000000))"
    [ "$IO_WRITE_IOPS" -gt 0 ] && line="$line wiops=$IO_WRITE_IOPS"
    [ "$IO_READ_IOPS" -gt 0 ] && line="$line riops=$IO_READ_IOPS"
    IO_LINES+=("$line")
done
# O `-p` do systemd cria o io.max e o chowna para o usuário; sem ele o arquivo fica root e a
# escrita direta do dm-0 falha (medido 02/12). Os caminhos resolvem para o disco físico (8:0).
IO_ARGS=()
for d in "${IO_DEVS[@]}"; do
    if [ "$IO_WRITE_MB" -gt 0 ]; then IO_ARGS+=(-p "IOWriteBandwidthMax=$d ${IO_WRITE_MB}M"); fi
    if [ "$IO_READ_MB" -gt 0 ]; then IO_ARGS+=(-p "IOReadBandwidthMax=$d ${IO_READ_MB}M"); fi
    if [ "$IO_WRITE_IOPS" -gt 0 ]; then IO_ARGS+=(-p "IOWriteIOPSMax=$d $IO_WRITE_IOPS"); fi
    if [ "$IO_READ_IOPS" -gt 0 ]; then IO_ARGS+=(-p "IOReadIOPSMax=$d $IO_READ_IOPS"); fi
done
PESADO_IO_N=${#IO_LINES[@]}
PESADO_IO_LINES=$(printf '%s\n' "${IO_LINES[@]}")
PESADO_IO_CHECK=0
PESADO_IO_PAT=
if [ "$IO_WRITE_MB" -gt 0 ]; then
    PESADO_IO_PAT="wbps=$((IO_WRITE_MB * 1000000))"
elif [ "$IO_READ_MB" -gt 0 ]; then
    PESADO_IO_PAT="rbps=$((IO_READ_MB * 1000000))"
elif [ "$IO_WRITE_IOPS" -gt 0 ]; then
    PESADO_IO_PAT="wiops=$IO_WRITE_IOPS"
elif [ "$IO_READ_IOPS" -gt 0 ]; then
    PESADO_IO_PAT="riops=$IO_READ_IOPS"
fi
if [ -n "$PESADO_IO_PAT" ]; then export PESADO_IO_CHECK=1 PESADO_IO_LINES PESADO_IO_PAT PESADO_IO_N; fi

UNIDADE="pesado-$$-$RANDOM"
set +e
systemd-run --user --scope --quiet --collect --unit="$UNIDADE" \
    -p MemoryMax="$MEM" -p MemorySwapMax=0 -p CPUQuota="$CPU" -p TasksMax=512 \
    "${IO_ARGS[@]}" \
    -- sh -c '
        if [ "${PESADO_IO_CHECK:-0}" = 1 ]; then
            cg=$(sed -n "s/^0:://p" /proc/self/cgroup)
            f="/sys/fs/cgroup$cg/io.max"
            if ! printf "%s" "${PESADO_IO_LINES}" > "$f" 2>/dev/null; then
                echo "pesado.sh: não consegui escrever o teto em $f" >&2
                echo "pesado.sh: sem io.max o host volta a travar; abortando (exit 78)" >&2
                exit 78
            fi
            n=$(grep -c "${PESADO_IO_PAT}" "$f" 2>/dev/null || true)
            if [ "${n:-0}" -lt "${PESADO_IO_N:-1}" ]; then
                echo "pesado.sh: teto de E/S NÃO aplicado em todos os dispositivos (${n:-0}/${PESADO_IO_N:-1} com ${PESADO_IO_PAT} em $f)" >&2
                echo "pesado.sh: sem io.max o host volta a travar; abortando (exit 78)" >&2
                exit 78
            fi
        fi
        exec "$@"
    ' _ env TMPDIR="$TEMP" CARGO_BUILD_JOBS="$JOBS" CARGO_NET_OFFLINE="$OFFLINE" \
    nice -n 10 ionice -c3 "$@"
rc=$?
set -e
# Um mutante com timeout pode deixar filho vivo (`__papel captura`) dentro do scope; sem isto
# ele sobrevive, segura o fd do flock e trava a fila (visto 01/12 e 02/12).
systemctl --user stop "$UNIDADE.scope" >/dev/null 2>&1 || true
exit "$rc"
