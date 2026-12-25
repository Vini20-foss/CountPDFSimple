#!/usr/bin/python3
"""Testes do completar.py com um `gh` de mentira: um diretório faz o papel do GitHub, sem rede.

Uso: python3 scripts/release/teste_completar.py
"""
import hashlib
import json
import os
import pathlib
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

AQUI = pathlib.Path(__file__).resolve().parent
TAG = "v9.9.9"

# Imita só o que o completar.py usa. Como o GitHub: nome repetido é recusado e `create --draft` cria
# outro release mesmo que a tag já tenha um (a origem do rascunho duplicado). FALHAR=<trecho> faz
# falhar a escrita que contém o trecho.
GH = r'''#!/usr/bin/python3
import json, os, pathlib, re, shutil, sys
base = pathlib.Path(os.environ["GH_FALSO"])
banco = base / "banco.json"
rs = json.loads(banco.read_text())
a = sys.argv[1:]
def anexar(r, f, nome):
    if any(x["name"] == nome for x in r["assets"]): sys.exit("already_exists")
    n = 1 + max([x["id"] for q in rs for x in q["assets"]] + [1000])
    shutil.copy(f, base / str(n))
    r["assets"].append({"id": n, "name": nome, "state": "uploaded"})
    return r["assets"][-1]
if a[0] == "api" and a[1] != "--method":
    c = a[1]
    if m := re.search(r"/releases/assets/(\d+)$", c):
        sys.stdout.buffer.write((base / m[1]).read_bytes())
    elif m := re.search(r"/releases/(\d+)/assets\?", c):
        print(json.dumps(next(r for r in rs if r["id"] == int(m[1]))["assets"]))
    else:
        print(json.dumps([{**r, "html_url": "falso", "assets": None,
                           "upload_url": f"https://envio/{r['id']}/assets{{?name,label}}"} for r in rs]))
    sys.exit()
linha = " ".join(a)
if (alvo := os.environ.get("FALHAR")) and alvo in linha: sys.exit("falha simulada")
with open(base / "escritas", "a") as f: f.write(linha + "\n")
if a[:2] == ["release", "create"]:
    assert "--draft" in a, "só pode criar rascunho"
    r = {"id": 100 + len(rs), "tag_name": a[2], "draft": True, "assets": []}
    rs.append(r)
    for f in a[3:a.index("--repo")]: anexar(r, f, pathlib.Path(f).name)
elif a[2] == "POST":
    m = re.fullmatch(r"https://envio/(\d+)/assets\?name=(.+)", a[3])
    r = next(r for r in rs if r["id"] == int(m[1]))
    print(json.dumps(anexar(r, a[a.index("--input") + 1], m[2])))
else:
    n = int(a[3].rsplit("/", 1)[1])
    r = next(r for r in rs for x in r["assets"] if x["id"] == n)
    if a[2] == "DELETE":
        r["assets"] = [x for x in r["assets"] if x["id"] != n]
    elif a[2] == "PATCH":
        nome = a[-1].removeprefix("name=")
        assert all(x["name"] != nome for x in r["assets"]), "already_exists"
        next(x for x in r["assets"] if x["id"] == n)["name"] = nome
    else:
        sys.exit("comando inesperado")
banco.write_text(json.dumps(rs))
'''


class Completar(unittest.TestCase):
    def setUp(self):
        t = tempfile.TemporaryDirectory()
        self.addCleanup(t.cleanup)
        self.base = pathlib.Path(t.name)
        (self.base / "bin").mkdir()
        (self.base / "bin" / "gh").write_text(GH)
        (self.base / "bin" / "gh").chmod(0o755)
        self.dist = self.base / "dist"
        self.dist.mkdir()
        for nome in ("cps_amd64.deb", "cps_arm64.deb"):
            (self.dist / nome).write_text(f"workflow {nome}")
        self.gravar([])

    def gravar(self, releases):
        (self.base / "banco.json").write_text(json.dumps(releases))

    def release(self, ident, arquivos, rascunho=False):
        anexos = []
        for i, (nome, dados) in enumerate(arquivos.items()):
            (self.base / str(ident * 10 + i)).write_bytes(dados)
            anexos.append({"id": ident * 10 + i, "name": nome, "state": "uploaded"})
        return {"id": ident, "tag_name": TAG, "draft": rascunho, "assets": anexos}

    def rodar(self, *extra, falhar=""):
        amb = {**os.environ, "FALHAR": falhar, "GH_FALSO": str(self.base),
               "PATH": f"{self.base / 'bin'}:{os.environ['PATH']}"}
        return subprocess.run(
            [sys.executable, str(AQUI / "completar.py"), "--repo", "x/y", "--tag", TAG,
             "--dist", str(self.dist), "--notas", str(AQUI / "notas-rascunho.md"), *extra],
            env=amb, capture_output=True, text=True)

    def ler(self, i=0):
        r = json.loads((self.base / "banco.json").read_text())[i]
        return {x["name"]: (self.base / str(x["id"])).read_bytes() for x in r["assets"]}

    def quantos(self):
        return len(json.loads((self.base / "banco.json").read_text()))

    def manual(self, **kw):
        arqs = {"instalador.exe": b"windows", "cps_amd64.deb": b"manual amd64"}
        for soma, alg in (("SHA256SUMS", "sha256"), ("SHA384SUMS", "sha384"),
                          ("SHA3-512SUMS", "sha3_512")):
            arqs[soma] = "".join(f"{hashlib.new(alg, d).hexdigest()}  {n}\n"
                                 for n, d in list(arqs.items())[:2]).encode()
        return self.release(1, arqs, **kw)

    def conferir_somas(self, anexos):
        for soma, alg in (("SHA256SUMS", "sha256"), ("SHA384SUMS", "sha384"),
                          ("SHA3-512SUMS", "sha3_512")):
            linhas = dict(reversed(x.split("  ")) for x in anexos[soma].decode().splitlines())
            esperado = {n: hashlib.new(alg, d).hexdigest() for n, d in anexos.items()
                        if not n.endswith("SUMS")}
            self.assertEqual(linhas, esperado)

    def test_completa_publicado_sem_trocar_nada(self):
        self.gravar([self.manual()])
        antes = self.ler()
        r = self.rodar()
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(self.quantos(), 1)
        depois = self.ler()
        self.assertEqual(depois["cps_amd64.deb"], b"manual amd64")
        self.assertEqual(depois["cps_arm64.deb"], b"workflow cps_arm64.deb")
        for soma in ("SHA256SUMS", "SHA384SUMS", "SHA3-512SUMS"):
            self.assertTrue(depois[soma].startswith(antes[soma]))
        self.conferir_somas(depois)

    def test_rodar_de_novo_nao_muda_nada(self):
        self.gravar([self.manual()])
        self.rodar()
        escritas = (self.base / "escritas").read_text()
        self.assertEqual(self.rodar().returncode, 0)
        self.assertEqual((self.base / "escritas").read_text(), escritas)

    def test_completa_rascunho_do_mantenedor(self):
        self.gravar([self.manual(rascunho=True)])
        self.assertEqual(self.rodar().returncode, 0)
        self.assertEqual(self.quantos(), 1)
        self.assertEqual(self.ler()["cps_arm64.deb"], b"workflow cps_arm64.deb")
        self.conferir_somas(self.ler())

    def test_sem_release_cria_um_rascunho(self):
        self.assertEqual(self.rodar().returncode, 0)
        self.assertEqual(self.quantos(), 1)
        self.assertTrue(json.loads((self.base / "banco.json").read_text())[0]["draft"])
        self.conferir_somas(self.ler())

    def test_release_sem_somas_ganha_as_de_todos_os_arquivos(self):
        self.gravar([self.release(1, {"instalador.exe": b"windows"})])
        self.assertEqual(self.rodar().returncode, 0)
        self.conferir_somas(self.ler())

    def test_somas_sem_quebra_de_linha_no_fim(self):
        r = self.release(1, {"a.exe": b"a", "SHA256SUMS":
                             f"{hashlib.sha256(b'a').hexdigest()}  a.exe".encode()})
        self.gravar([r])
        self.assertEqual(self.rodar().returncode, 0)
        self.conferir_somas(self.ler())

    def test_publicado_tem_preferencia_sobre_rascunho_que_sobrou(self):
        self.gravar([self.release(2, {}, rascunho=True), self.manual()])
        self.assertEqual(self.rodar().returncode, 0)
        self.assertEqual(self.ler(0), {})
        self.assertIn("cps_arm64.deb", self.ler(1))

    def test_dois_rascunhos_param_sem_escrever(self):
        self.gravar([self.release(1, {}, rascunho=True), self.release(2, {}, rascunho=True)])
        self.assertNotEqual(self.rodar().returncode, 0)
        self.assertFalse((self.base / "escritas").exists())

    def test_problema_para_antes_de_escrever(self):
        certa, errada = hashlib.sha256(b"a").hexdigest(), "0" * 64
        for caso, somas in {"hash errado": f"{errada}  a.exe\n",
                            "repetida em conflito": f"{errada}  a.exe\n{certa}  a.exe\n",
                            "linha inválida": f"{certa}  a.exe\nabc  b.exe\n"}.items():
            with self.subTest(caso):
                self.gravar([self.release(1, {"a.exe": b"a", "SHA256SUMS": somas.encode()})])
                r = self.rodar()
                self.assertNotEqual(r.returncode, 0)
                self.assertIn("::error::SHA256SUMS", r.stdout)
                self.assertFalse((self.base / "escritas").exists())

    def test_envio_incompleto_para_antes_de_escrever(self):
        r = self.manual()
        r["assets"][0]["state"] = "starter"
        self.gravar([r])
        saida = self.rodar()
        self.assertNotEqual(saida.returncode, 0)
        self.assertIn("instalador.exe", saida.stderr)
        self.assertFalse((self.base / "escritas").exists())

    def test_falha_em_cada_etapa_da_troca_nao_perde_somas(self):
        for etapa in ("name=SHA256SUMS.novo", "DELETE", "PATCH"):
            with self.subTest(etapa):
                self.gravar([self.manual()])
                antes = self.ler()["SHA256SUMS"]
                self.assertNotEqual(self.rodar(falhar=etapa).returncode, 0)
                meio = self.ler()
                guardado = meio.get("SHA256SUMS") or meio["SHA256SUMS.novo"]
                self.assertTrue(guardado.startswith(antes))
                self.assertEqual(self.rodar().returncode, 0)
                self.assertFalse([n for n in self.ler() if n.endswith(".novo")])
                self.conferir_somas(self.ler())

    def test_soma_trocada_pelo_mantenedor_no_meio_e_respeitada(self):
        sys.path.insert(0, str(AQUI))
        import completar
        apagados = []
        with mock.patch.multiple(
                completar, enviar=lambda *_: {"id": 9}, apagar=lambda _, x: apagados.append(x["id"]),
                listar_anexos=lambda *_: {"SHA256SUMS": {"id": 2}}):
            with self.assertRaises(SystemExit):
                completar.trocar_soma("x/y", {}, pathlib.Path("SHA256SUMS"), {"id": 1})
        self.assertEqual(apagados, [9])

    def test_ensaio_nao_escreve(self):
        self.gravar([self.manual()])
        self.assertEqual(self.rodar("--ensaio").returncode, 0)
        self.assertFalse((self.base / "escritas").exists())


if __name__ == "__main__":
    unittest.main()
