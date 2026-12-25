#!/usr/bin/python3
"""Entrega os pacotes do workflow de release sem criar um segundo release para a mesma tag.

O mantenedor publica à mão, com notas próprias e o instalador do Windows. Este script:
- se já existe release da tag (publicado ou rascunho), anexa só os arquivos que faltam nele e
  acrescenta as linhas que faltam nos arquivos de hashes;
- se não existe nenhum, cria um rascunho, para um humano revisar e publicar.

Nunca publica, nunca muda as notas e nunca troca um pacote já anexado. Dos arquivos do mantenedor,
só os *SUMS são reenviados, com as linhas originais intactas e as novas no fim. Rodar de novo não
muda nada. Se um hash publicado não bate com o arquivo anexado, se um *SUMS tem linha inválida ou se
um envio ainda está em andamento, para com erro antes de alterar qualquer coisa.

Uso: completar.py --repo DONO/REPO --tag vX.Y.Z --dist DIR --notas ARQUIVO [--ensaio]
Com --ensaio só lê: mostra o que faria e não altera o release.
Precisa do `gh` autenticado (GH_TOKEN).
"""
import argparse
import hashlib
import json
import pathlib
import re
import subprocess
import sys
import tempfile
import urllib.parse

SOMAS = {"SHA256SUMS": "sha256", "SHA384SUMS": "sha384", "SHA3-512SUMS": "sha3_512"}
# Nome provisório de um *SUMS novo, até o antigo sair do lugar.
NOVO = ".novo"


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
    """Acrescenta a `texto` (bytes) as linhas que faltam. Devolve (novo, incluídos, problemas)."""
    digitos = hashlib.new(algoritmo).digest_size * 2
    conhecidos, problemas = {}, []
    for linha in texto.decode("utf-8-sig").splitlines():
        if not linha.strip():
            continue
        m = re.fullmatch(rf"([0-9a-fA-F]{{{digitos}}}) [ *](\S.*)", linha.rstrip())
        if m:
            conhecidos.setdefault(m[2], set()).add(m[1].lower())
        else:
            problemas.append(f"linha inválida: {linha!r}")
    novas = []
    for nome in sorted(arquivos):
        valor = resumo(arquivos[nome], algoritmo)
        if nome not in conhecidos:
            novas.append((nome, valor))
        elif conhecidos[nome] != {valor}:
            problemas.append(f"o hash publicado de {nome} não bate com o arquivo anexado")
    if novas and texto and not texto.endswith(b"\n"):
        texto += b"\n"
    texto += "".join(f"{valor}  {nome}\n" for nome, valor in novas).encode()
    return texto, [nome for nome, _ in novas], problemas


def listar_anexos(repo, release):
    return {x["name"]: x for x in paginas(f"repos/{repo}/releases/{release['id']}/assets")}


def enviar(release, arquivo, nome):
    """Anexa ao release escolhido, pelo id: a tag pode ter também um rascunho. Nome repetido falha."""
    url = release["upload_url"].partition("{")[0]
    return json.loads(gh("api", "--method", "POST", f"{url}?name={urllib.parse.quote(nome)}",
                         "-H", "Content-Type: application/octet-stream", "--input", str(arquivo)))


def apagar(repo, anexo):
    gh("api", "--method", "DELETE", f"repos/{repo}/releases/assets/{anexo['id']}")


def renomear(repo, anexo, nome):
    gh("api", "--method", "PATCH", f"repos/{repo}/releases/assets/{anexo['id']}",
       "-f", f"name={nome}")


def trocar_soma(repo, release, arquivo, lido):
    """Troca um *SUMS sem perder o antigo se o envio falhar. `lido` é o anexo que serviu de base."""
    nome = arquivo.name
    novo = enviar(release, arquivo, nome + NOVO)
    atual = listar_anexos(repo, release).get(nome)
    if (atual and atual["id"]) != (lido and lido["id"]):
        apagar(repo, novo)
        sys.exit(f"::error::{nome} mudou durante a execução. Rode o job de novo.")
    if atual:
        apagar(repo, atual)
    renomear(repo, novo, nome)


def retomar(repo, release):
    """Termina ou desfaz uma troca de *SUMS interrompida."""
    anexos = listar_anexos(repo, release)
    for nome in SOMAS:
        if provisorio := anexos.get(nome + NOVO):
            if nome in anexos or provisorio["state"] != "uploaded":
                apagar(repo, provisorio)
            else:
                renomear(repo, provisorio, nome)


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
        if not a.ensaio:
            retomar(a.repo, release)
        anexos = listar_anexos(a.repo, release)
        if parciais := [n for n, x in anexos.items() if x["state"] != "uploaded"]:
            sys.exit(f"::error::Envio incompleto de {', '.join(parciais)}. Espere terminar, ou apague "
                     "o arquivo na página do release, e rode o job de novo.")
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
            baixado = tmp / f"anexo-{x['id']}"
            gh("api", f"repos/{a.repo}/releases/assets/{x['id']}",
               "-H", "Accept: application/octet-stream", saida=baixado)
            if nome in SOMAS:
                originais[nome] = baixado.read_bytes()
            else:
                conferir[nome] = baixado

        problemas, somas = [], []
        (tmp / "novo").mkdir()
        for soma, algoritmo in SOMAS.items():
            antes = originais.get(soma, b"")
            texto, incluidos, ruins = completar_somas(antes, algoritmo, conferir)
            problemas += [f"{soma}: {ruim}" for ruim in ruins]
            if incluidos:
                (tmp / "novo" / soma).write_bytes(texto)
                somas.append(tmp / "novo" / soma)
                print(f"--- {soma}: linhas novas para {', '.join(incluidos)}")
                print(texto.decode("utf-8-sig"), end="")

        if problemas:
            for problema in problemas:
                print(f"::error::{problema}")
            sys.exit("Nada foi alterado no release.")

        novos = [faltam[n] for n in sorted(faltam)]
        if a.ensaio:
            print("Ensaio: nada foi alterado.")
        elif not release:
            gh("release", "create", a.tag, *map(str, novos + somas), "--repo", a.repo, "--draft",
               "--verify-tag", "--title", f"CountPDFSimple {a.tag.removeprefix('v')}",
               "--notes-file", str(a.notas))
        else:
            # Os hashes vão por último, para nunca citarem um arquivo ausente.
            for arquivo in novos:
                enviar(release, arquivo, arquivo.name)
            for arquivo in somas:
                trocar_soma(a.repo, release, arquivo, anexos.get(arquivo.name))


if __name__ == "__main__":
    main()
