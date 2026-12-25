#!/usr/bin/env bash
# Monta a pasta do programa para o instalador do Windows (docs/seguranca.md, seção 2.8),
# a partir do MSYS2 UCRT64:
#
#   target/pacote/CountPDFSimple/
#     bin/      cps.exe, cps-render.exe e só as DLLs que eles (e os módulos abaixo) importam
#     lib/      módulo PNG do GdkPixbuf, com loaders.cache
#     share/    esquemas do GTK, ícones Adwaita (sem icon-theme.cache), ícone do
#               app, dados do poppler (CJK), traduções do GTK, licenças
#     etc/      fonts.conf do fontconfig
#   target/pacote/arquivos.sha384   hash de cada arquivo da pasta
#
# Cada biblioteca acha seus arquivos ao lado das próprias DLLs (prefixo bin/lib/share/etc), sem
# variável de ambiente nenhuma: o cps.exe apaga as que mudariam isso (contracts C-07).
#
# Ao fim confere, sem executar nada, que toda DLL importada por todo .exe/.dll da pasta está em
# bin/ ou no System32 (menos o vulkan-1.dll, que só vale em bin/). Uma DLL faltando faria o Windows abrir uma caixa de erro na tela do
# usuário (error_patterns EP-CPS-37).
#
# Uso (bash do MSYS2 UCRT64): scripts/windows/montar-pacote.sh [--sem-compilar]
set -euo pipefail

raiz="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$raiz"
pre="${MINGW_PREFIX:-/ucrt64}"
saida="$raiz/target/pacote"
destino="$saida/CountPDFSimple"

[ -d "$pre/bin" ] || { echo "rode no bash do MSYS2 UCRT64 ($pre não existe)" >&2; exit 1; }
# O Rust grava nas mensagens de pânico o caminho de cada dependência, que fica na pasta do usuário de
# quem compila. Aqui ele vira "cargo\..." (a última regra que casa vence). A variável codificada
# aceita espaço no caminho e tem prioridade sobre um RUSTFLAGS do ambiente.
perfil="$(cygpath -w "$USERPROFILE")"
cargo_home="$(cygpath -w "${CARGO_HOME:-$USERPROFILE/.cargo}")"
if [ "${1:-}" != "--sem-compilar" ]; then
    CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$perfil=usuario"$'\x1f'"--remap-path-prefix=$cargo_home=cargo" \
        cargo build --release --locked -p gui -p render
fi

rm -rf "$saida"
mkdir -p "$destino"/{bin,etc,share}
install -m755 target/release/cps.exe target/release/cps-render.exe "$destino/bin/"
# Sem símbolos de depuração: 15 MB a menos e nada que ajude a mapear o binário instalado.
strip --strip-all "$destino/bin/cps.exe" "$destino/bin/cps-render.exe"

# --- módulos do GdkPixbuf: só PNG -----------------------------------------------------------
# O GTK 4.24 desenha os ícones simbólicos (SVG) sozinho: sem o módulo SVG os ícones aparecem
# iguais (conferido em 15/12) e saem o librsvg e o libxml2 (11 MB e um parser de SVG inteiro
# a menos na GUI). O PDF nunca passa por aqui: só o renderizador confinado o lê.
mods_rel="lib/gdk-pixbuf-2.0/2.10.0"
mkdir -p "$destino/$mods_rel/loaders"
modulos=(libpixbufloader-png.dll)
for m in "${modulos[@]}"; do
    install -m644 "$pre/$mods_rel/loaders/$m" "$destino/$mods_rel/loaders/"
done
# O loaders.cache do MSYS2 já usa caminhos relativos ao prefixo: fica só com os blocos dos
# módulos copiados (blocos separados por linha em branco; o primeiro é o cabeçalho).
awk -v RS= -v ORS='\n\n' -v lista="${modulos[*]}" '
    BEGIN { n = split(lista, m, " ") }
    NR == 1 { print; next }
    { for (i = 1; i <= n; i++) if (index($0, m[i] "\"") > 0) { print; next } }
' "$pre/$mods_rel/loaders.cache" > "$destino/$mods_rel/loaders.cache"
for m in "${modulos[@]}"; do
    grep -q "$m" "$destino/$mods_rel/loaders.cache" || { echo "loaders.cache sem $m" >&2; exit 1; }
done

# --- DLLs: fecho das importações, só do prefixo do MSYS2 ------------------------------------
copiar_dependencias() {
    local novas=0 f dll
    while IFS= read -r -d '' f; do
        while IFS= read -r dll; do
            [ -n "$dll" ] || continue
            if [ ! -e "$destino/bin/$(basename "$dll")" ]; then
                install -m644 "$dll" "$destino/bin/"
                novas=$((novas + 1))
            fi
        done < <(ldd "$f" | awk '{print $3}' | grep -i "^$pre/bin/" || true)
    done < <(find "$destino" -type f \( -iname '*.exe' -o -iname '*.dll' \) -print0)
    echo "$novas"
}
importacoes() { objdump -p "$1" | sed -n 's/^\s*DLL Name: //p' | tr -d '\r'; }
# O `ldd` procura no System32 antes do MSYS2. Se o Windows de quem compila tem uma DLL de mesmo nome
# (o vulkan-1.dll, que vem com o driver de vídeo), ela não aparece acima e faltaria no pacote. O GTK
# não abre sem ela, e nem todo Windows a tem. Um pacote do MSYS2 pode pôr `lib` na frente do nome.
copiar_encobertas() {
    local novas=0 f dll origem
    while IFS= read -r -d '' f; do
        while IFS= read -r dll; do
            [ -n "$dll" ] && [ ! -e "$destino/bin/$dll" ] || continue
            origem="$pre/bin/$dll"
            [ -e "$origem" ] || origem="$pre/bin/lib$dll"
            [ -e "$origem" ] || continue
            install -m644 "$origem" "$destino/bin/$dll"
            # O `pacman -Qqo` das licenças não acharia o dono pelo nome trocado.
            pacman -Qqo "$origem" >> "$saida/encobertas.txt"
            novas=$((novas + 1))
        done < <(importacoes "$f")
    done < <(find "$destino" -type f \( -iname '*.exe' -o -iname '*.dll' \) -print0)
    echo "$novas"
}
: > "$saida/encobertas.txt"
while [ "$(copiar_dependencias)" -gt 0 ] || [ "$(copiar_encobertas)" -gt 0 ]; do :; done

# --- dados do GTK, do GLib e do poppler ------------------------------------------------------
mkdir -p "$destino/share/glib-2.0/schemas"
cp "$pre"/share/glib-2.0/schemas/org.gtk.gtk4.Settings.*.gschema.xml \
    "$destino/share/glib-2.0/schemas/"
glib-compile-schemas "$destino/share/glib-2.0/schemas"

# Adwaita: só o que a interface desenha (simbólicos e escaláveis, mais o 16x16 de reserva).
mkdir -p "$destino/share/icons/Adwaita" "$destino/share/icons/hicolor/scalable/apps"
cp "$pre/share/icons/Adwaita/index.theme" "$destino/share/icons/Adwaita/"
cp -r "$pre/share/icons/Adwaita/symbolic" "$pre/share/icons/Adwaita/scalable" \
    "$pre/share/icons/Adwaita/16x16" "$destino/share/icons/Adwaita/"
cp "$pre/share/icons/hicolor/index.theme" "$destino/share/icons/hicolor/"
# O mesmo ícone oficial do .exe, do instalador e dos atalhos (dados/org.countpdfsimple.CPS.svg).
install -m644 dados/org.countpdfsimple.CPS.svg "$destino/share/icons/hicolor/scalable/apps/"
find "$destino/share/icons" -name icon-theme.cache -delete

cp -r "$pre/share/poppler" "$destino/share/"
mkdir -p "$destino/etc/fonts"
cp -rL "$pre/etc/fonts/fonts.conf" "$pre/etc/fonts/conf.d" "$destino/etc/fonts/"

# Traduções do GTK, do libadwaita e do GLib nos idiomas da interface (crates/gui/src/idioma.rs,
# `lang_posix`): botões dos diálogos do sistema e a direção da direita para a esquerda no árabe.
for lingua in pt_BR es zh_CN ru ko ja ar hi; do
    for dominio in gtk40 libadwaita glib20 gdk-pixbuf; do
        mo="$pre/share/locale/$lingua/LC_MESSAGES/$dominio.mo"
        if [ -f "$mo" ]; then
            mkdir -p "$destino/share/locale/$lingua/LC_MESSAGES"
            install -m644 "$mo" "$destino/share/locale/$lingua/LC_MESSAGES/"
        fi
    done
done

# --- licenças: a do projeto e a de cada pacote do MSYS2 que entrou ---------------------------
mkdir -p "$destino/share/licenses"
install -m644 LICENSE "$destino/share/licenses/CountPDFSimple.txt"
pacotes="$( (cat "$saida/encobertas.txt"; find "$destino/bin" -iname '*.dll'; find "$destino/lib" -iname '*.dll') |
    while read -r f; do
        case "$f" in "$destino"/*) pacman -Qqo "$pre/${f#"$destino"/}" 2>/dev/null || true ;; *) echo "$f" ;; esac
    done | sort -u)"
rm -f "$saida/encobertas.txt"
for p in $pacotes; do
    nome="${p#"${MINGW_PACKAGE_PREFIX:-mingw-w64-ucrt-x86_64}"-}"
    if [ -d "$pre/share/licenses/$nome" ]; then
        cp -r "$pre/share/licenses/$nome" "$destino/share/licenses/"
    fi
done
printf '%s\n' $pacotes > "$destino/share/licenses/PACOTES-MSYS2.txt"
# Só avisa: sem rede, ou com uma atualização recém-publicada, o pacote sai do mesmo jeito.
bash "$raiz/scripts/windows/conferir-dlls.sh" "$destino/share/licenses/PACOTES-MSYS2.txt" || true

# --- conferência estática das importações ---------------------------------------------------
sistema="/c/Windows/System32"
faltando=0
while IFS= read -r -d '' f; do
    while IFS= read -r dll; do
        minusc="${dll,,}"
        case "$minusc" in api-ms-win-* | ext-ms-*) continue ;; esac
        if [ -n "$(find "$destino/bin" -maxdepth 1 -iname "$dll" -print -quit)" ]; then continue; fi
        # Vem do driver de vídeo, não do Windows: a que existe aqui não prova nada.
        if [ "$minusc" = vulkan-1.dll ]; then
            echo "FALTA: ${f#"$destino"/} importa $dll, que o Windows não garante" >&2
            faltando=1
            continue
        fi
        if [ -n "$(find "$sistema" -maxdepth 1 -iname "$dll" -print -quit)" ]; then continue; fi
        echo "FALTA: ${f#"$destino"/} importa $dll" >&2
        faltando=1
    done < <(importacoes "$f")
done < <(find "$destino" -type f \( -iname '*.exe' -o -iname '*.dll' \) -print0)
[ "$faltando" -eq 0 ] || { echo "pacote incompleto" >&2; exit 1; }

# --- nada da pasta pessoal de quem compilou -------------------------------------------------
vazou="$(LC_ALL=C grep -rlaiF -e "$perfil" -e "${perfil//\\//}" "$destino" || true)"
[ -z "$vazou" ] || { echo "caminho da pasta do usuário dentro de: $vazou" >&2; exit 1; }

# --- hashes e resumo ------------------------------------------------------------------------
(cd "$destino" && find . -type f | LC_ALL=C sort | sed 's|^\./||' | tr '\n' '\0' |
    xargs -0 sha384sum) > "$saida/arquivos.sha384"
echo "pasta: $destino"
echo "arquivos: $(find "$destino" -type f | wc -l)  DLLs em bin: $(find "$destino/bin" -iname '*.dll' | wc -l)"
echo "tamanho: $(du -sh "$destino" | cut -f1)"
