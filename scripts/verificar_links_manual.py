#!/usr/bin/python3
"""Confere links internos, âncoras e imagens do manual já compilado (target/manual).

O mdBook não acusa link quebrado nem âncora inexistente; este script sim. Uso:
    mdbook build docs/manual && python3 scripts/verificar_links_manual.py [diretório]
Sai com 1 se houver algo quebrado.
"""
import html
import os
import re
import sys
from urllib.parse import unquote

raiz_livro = sys.argv[1] if len(sys.argv) > 1 else os.path.join(
    os.path.dirname(os.path.abspath(__file__)), "..", "target", "manual")
ignorar = {"print.html", "toc.html", "404.html"}
quebrados = 0
paginas = 0

for raiz, _, arquivos in os.walk(raiz_livro):
    for nome in arquivos:
        if not nome.endswith(".html") or nome in ignorar:
            continue
        pagina = os.path.join(raiz, nome)
        paginas += 1
        texto = open(pagina, encoding="utf-8").read()
        corpo = texto[texto.find("<main>"):texto.find("</main>")]
        for href in re.findall(r'href="([^"]+)"', corpo):
            href = html.unescape(href)
            if href.startswith(("http://", "https://", "mailto:")):
                continue
            alvo, _, ancora = href.partition("#")
            destino = os.path.normpath(os.path.join(raiz, unquote(alvo))) if alvo else pagina
            if not os.path.exists(destino):
                print(f"link quebrado: {os.path.relpath(pagina, raiz_livro)} -> {href}")
                quebrados += 1
            elif ancora and destino.endswith(".html"):
                if f'id="{unquote(ancora)}"' not in open(destino, encoding="utf-8").read():
                    print(f"âncora inexistente: {os.path.relpath(pagina, raiz_livro)} -> {href}")
                    quebrados += 1
        for src in re.findall(r'src="([^"]+)"', corpo):
            if src.startswith(("http://", "https://", "data:")):
                continue
            if not os.path.exists(os.path.normpath(os.path.join(raiz, unquote(src)))):
                print(f"imagem ausente: {os.path.relpath(pagina, raiz_livro)} -> {src}")
                quebrados += 1

if paginas == 0:
    print(f"nenhuma página em {raiz_livro}: rode `mdbook build docs/manual` antes")
    sys.exit(1)
print(f"{paginas} páginas, {quebrados} problema(s)")
sys.exit(1 if quebrados else 0)
