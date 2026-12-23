#!/bin/sh
# Instala o CountPDFSimple a partir do pacote binário extraído.
#
#   sudo ./install.sh              instala para todos os usuários em /usr/local
#   ./install.sh --usuario         instala só para você em ~/.local (sem sudo)
#   sudo ./install.sh --remover    remove de /usr/local   (./install.sh --usuario --remover: de ~/.local)
#   ./install.sh --verificar       só confere se as bibliotecas necessárias existem
#
# Também roda sem instalar: ./bin/cps arquivo.pdf
set -eu

aqui=$(cd "$(dirname "$0")" && pwd)
prefixo=/usr/local
acao=instalar
for arg in "$@"; do
    case "$arg" in
        --usuario) prefixo="${HOME:?HOME não definido}/.local" ;;
        --remover) acao=remover ;;
        --verificar) acao=verificar ;;
        -h | --help) sed -n '2,9p' "$0"; exit 0 ;;
        *) echo "opção desconhecida: $arg (veja --help)" >&2; exit 2 ;;
    esac
done

# Arquivos do pacote (gerado na compilação): o --remover apaga só estes. Como o --remover roda
# `rm` com sudo, cada linha é validada antes: só caminhos relativos dentro de bin/, libexec/ e
# share/, sem `..`, sem barra inicial e só com caracteres de nome de arquivo comuns.
[ -s "$aqui/MANIFESTO" ] || { echo "MANIFESTO ausente ou vazio: pacote incompleto." >&2; exit 1; }
arquivos=$(cat "$aqui/MANIFESTO")
echo "$arquivos" | while IFS= read -r f; do
    case "$f" in
        bin/?* | libexec/countpdfsimple/?* | share/?*) ;;
        *) echo "MANIFESTO: caminho fora do esperado: '$f'" >&2; exit 1 ;;
    esac
    case "$f" in
        *..* | *//* | */ | *[!A-Za-z0-9._/+-]*)
            echo "MANIFESTO: caminho inválido: '$f'" >&2; exit 1 ;;
    esac
done

verificar() {
    faltando=$(ldd "$aqui/bin/cps" "$aqui/libexec/countpdfsimple/cps-render" 2>&1 |
        sed -n 's/^[[:space:]]*\([^ ]*\) => not found.*/\1/p' | sort -u)
    if [ -n "$faltando" ]; then
        echo "Bibliotecas ausentes:" >&2
        echo "$faltando" | sed 's/^/  /' >&2
        cat >&2 <<'MSG'
Instale GTK 4, libadwaita e poppler-glib pela sua distribuição:
  Debian/Ubuntu:  sudo apt install libgtk-4-1 libadwaita-1-0 libpoppler-glib8t64
  Fedora:         sudo dnf install gtk4 libadwaita poppler-glib
  Arch:           sudo pacman -S gtk4 libadwaita poppler-glib
  openSUSE:       sudo zypper install libgtk-4-1 libadwaita-1-0 libpoppler-glib8
MSG
        return 1
    fi
    if ldd "$aqui/bin/cps" 2>&1 | grep -q "version .* not found"; then
        echo "A glibc do sistema é mais antiga que a usada na compilação; use o pacote da sua distro ou compile do código-fonte." >&2
        return 1
    fi
    echo "Bibliotecas: ok"
}

atualizar_caches() {
    command -v update-desktop-database >/dev/null && update-desktop-database -q "$prefixo/share/applications" 2>/dev/null || :
    command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q -t -f "$prefixo/share/icons/hicolor" 2>/dev/null || :
}

case "$acao" in
    verificar) verificar ;;
    instalar)
        verificar
        echo "$arquivos" | while read -r f; do
            # Link simbólico no pacote poderia copiar um arquivo qualquer do sistema para o prefixo.
            if [ -L "$aqui/$f" ]; then echo "Recusado: $f é um link simbólico." >&2; exit 1; fi
            [ -f "$aqui/$f" ] || continue
            case "$f" in
                bin/* | libexec/*) modo=755 ;;
                *) modo=644 ;;
            esac
            install -Dm"$modo" "$aqui/$f" "$prefixo/$f"
        done
        sed -i -e "s|^Exec=cps|Exec=$prefixo/bin/cps|" -e "s|^TryExec=cps|TryExec=$prefixo/bin/cps|" \
            "$prefixo/share/applications/org.countpdfsimple.CPS.desktop"
        atualizar_caches
        echo "Instalado em $prefixo."
        case ":$PATH:" in *":$prefixo/bin:"*) ;; *) echo "Aviso: $prefixo/bin não está no PATH; o menu de aplicativos funciona mesmo assim." ;; esac
        echo "Para abrir PDFs com ele por padrão: xdg-mime default org.countpdfsimple.CPS.desktop application/pdf"
        ;;
    remover)
        echo "$arquivos" | while read -r f; do rm -f "$prefixo/$f"; done
        rmdir "$prefixo/libexec/countpdfsimple" 2>/dev/null || :
        # Pastas que ficaram vazias da voz interna (share/countpdfsimple/voz/espeak-ng-data/…).
        if [ -d "$prefixo/share/countpdfsimple" ]; then
            find "$prefixo/share/countpdfsimple" -depth -type d -empty -delete 2>/dev/null || :
        fi
        atualizar_caches
        echo "Removido de $prefixo. Ficam os dados de cada usuário: preferências em ~/.config/CountPDFSimple,"
        echo "telemetria local em ~/.local/state/CountPDFSimple e idiomas da voz em ~/.local/share/CountPDFSimple/vozes"
        echo "(mais a cópia montada em ~/.cache/CountPDFSimple). Apague essas pastas se quiser limpar tudo."
        ;;
esac
