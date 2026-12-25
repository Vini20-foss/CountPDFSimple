#!/usr/bin/python3
"""Entrega os pacotes do workflow de release sem criar um segundo release para a mesma tag.

O mantenedor publica à mão, com notas próprias e o instalador do Windows. Este script:
- se já existe release da tag (publicado ou rascunho), anexa só os arquivos que faltam nele e
  acrescenta as linhas que faltam nos arquivos de hashes;
- se não existe nenhum, cria um rascunho, para um humano revisar e publicar.

Nunca publica, nunca muda as notas e nunca troca um pacote já anexado. Dos arquivos do mantenedor,
só os *SUMS são reenviados, com as linhas originais intactas e as novas no fim. Rodar de novo não
muda nada. Se um hash publicado não bate com o arquivo anexado, avisa e sai com 1.

Uso: completar.py --repo DONO/REPO --tag vX.Y.Z --dist DIR --notas ARQUIVO [--ensaio]
Com --ensaio só lê: mostra o que faria e não altera o release.
Precisa do `gh` autenticado (GH_TOKEN).
"""
import argparse
import hashlib
import json
import pathlib
import subprocess
import sys
import tempfile

SOMAS = {"SHA256SUMS": "sha256", "SHA384SUMS": "sha384", "SHA3-512SUMS": "sha3_512"}


def gh(*args, saida=None):
    """Roda o gh e devolve a saída; qualquer falha interrompe o script."""
    if saida is None:
        return subprocess.run(["gh", *args], check=True, stdout=subprocess.PIPE).stdout
    with open(saida, "wb") as destino:
        subprocess.run(["gh", *args], check=True, stdout=destino)
    return b""


def paginas(caminho):
    itens, n = [], 1
    while True:
        pagina = json.loads(gh("api", f"{caminho}?per_page=100&page={n}"))
        itens += pagina
        if len(pagina) < 100:
            return itens
        n += 1


def escolher(releases, tag):
    """O release da tag: o publicado ou, sem ele, o único rascunho. None se não há nenhum."""
    da_tag = [r for r in releases if r["tag_name"] == tag]
    publicados = [r for r in da_tag if not r["draft"]]
    if publicados:
        return publicados[0]
    if len(da_tag) > 1:
        sys.exit(f"::error::Há {len(da_tag)} rascunhos para {tag}. Deixe só um e rode o job de novo.")
    return da_tag[0] if da_tag else None


def resumo(arquivo, algoritmo):
    with open(arquivo, "rb") as f:
        return hashlib.file_digest(f, algoritmo).hexdigest()


def completar_somas(texto, algoritmo, arquivos):
    """Acrescenta a `texto` (bytes) as linhas que faltam. Devolve (novo, incluídos, divergentes)."""
    conhecidos = {}
    for linha in texto.decode("utf-8-sig").splitlines():
        partes = linha.split(maxsplit=1)
        if len(partes) == 2:
            conhecidos[partes[1].strip().removeprefix("*")] = partes[0].lower()
    novas, divergentes = [], []
    for nome in sorted(arquivos):
        valor = resumo(arquivos[nome], algoritmo)
        if nome not in conhecidos:
            novas.append((nome, valor))
        elif conhecidos[nome] != valor:
            divergentes.append(nome)
    if novas and texto and not texto.endswith(b"\n"):
        texto += b"\n"
    texto += "".join(f"{valor}  {nome}\n" for nome, valor in novas).encode()
    return texto, [nome for nome, _ in novas], divergentes


def main():
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("--repo", required=True)
    p.add_argument("--tag", required=True)
    p.add_argument("--dist", required=True, type=pathlib.Path)
    p.add_argument("--notas", required=True, type=pathlib.Path)
    p.add_argument("--ensaio", action="store_true")
    a = p.parse_args()

    pacotes = {f.name: f for f in a.dist.iterdir() if f.is_file() and f.name not in SOMAS}
    if not pacotes:
        sys.exit(f"::error::Nenhum pacote em {a.dist}.")

    release = escolher(paginas(f"repos/{a.repo}/releases"), a.tag)
    anexos = {}
    if release:
        print(f"Release existente: {release['html_url']} (rascunho: {release['draft']})")
        anexos = {x["name"]: x for x in paginas(f"repos/{a.repo}/releases/{release['id']}/assets")}
    else:
        print(f"Nenhum release para {a.tag}: será criado um rascunho.")

    faltam = {n: f for n, f in pacotes.items() if n not in anexos}
    for nome in sorted(pacotes):
        print(f"  {'anexar' if nome in faltam else 'já está no release, mantido'}: {nome}")

    with tempfile.TemporaryDirectory() as tmp:
        tmp = pathlib.Path(tmp)
        # Os hashes são dos arquivos que o usuário baixa: os do release, mais os que entram agora.
        conferir = dict(faltam)
        originais = {}
        for nome, x in anexos.items():
            if x["state"] != "uploaded":
                print(f"::warning::{nome} ainda não terminou de ser enviado; ficou sem hash.")
                continue
            baixado = tmp / f"anexo-{x['id']}"
            gh("api", f"repos/{a.repo}/releases/assets/{x['id']}",
               "-H", "Accept: application/octet-stream", saida=baixado)
            if nome in SOMAS:
                originais[nome] = baixado.read_bytes()
            else:
                conferir[nome] = baixado

        divergentes, enviar = [], []
        (tmp / "novo").mkdir()
        for soma, algoritmo in SOMAS.items():
            antes = originais.get(soma, b"")
            texto, incluidos, ruins = completar_somas(antes, algoritmo, conferir)
            divergentes += [f"{soma}: {nome}" for nome in ruins]
            if incluidos:
                (tmp / "novo" / soma).write_bytes(texto)
                enviar.append(str(tmp / "novo" / soma))
                print(f"--- {soma}: linhas novas para {', '.join(incluidos)}")
                print(texto.decode("utf-8-sig"), end="")

        novos = [str(faltam[n]) for n in sorted(faltam)]
        if a.ensaio:
            print("Ensaio: nada foi alterado.")
        elif not release:
            gh("release", "create", a.tag, *novos, *enviar, "--repo", a.repo, "--draft",
               "--verify-tag", "--title", f"CountPDFSimple {a.tag.removeprefix('v')}",
               "--notes-file", str(a.notas))
        else:
            # Pacotes sem --clobber: se alguém anexar o mesmo nome neste meio-tempo, falha em vez
            # de trocar. Os hashes vão por último, para nunca citarem um arquivo ausente.
            if novos:
                gh("release", "upload", a.tag, *novos, "--repo", a.repo)
            if enviar:
                gh("release", "upload", a.tag, *enviar, "--repo", a.repo, "--clobber")

    if divergentes:
        for d in divergentes:
            print(f"::error::Hash publicado não bate com o arquivo anexado — {d}")
        sys.exit(1)


if __name__ == "__main__":
    main()
