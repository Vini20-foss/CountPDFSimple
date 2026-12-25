# Integração contínua

O workflow `.github/workflows/ci.yml` roda a cada push e pull request. O objetivo é provar em
**ambientes reais** o que compilar e simular não provam: outros kernels, arquiteturas e versões de
biblioteca.

## Matriz

| Job | Executor | O que prova |
|---|---|---|
| `ubuntu-x86` | `ubuntu-24.04` | GTK/libadwaita perto dos mínimos (4.14/1.5) |
| `ubuntu-arm` | `ubuntu-24.04-arm` | aarch64 real: seccomp com os números de syscall do ARM |
| `debian13` | container `debian:trixie` | userland Debian 13 |
| `arch` | container `archlinux:latest` | bibliotecas mais novas |
| `wayland-ubuntu` | `ubuntu-24.04` + sway headless | Wayland real com GTK 4.14: nitidez em 1–2× e escala fracionária, troca de escala, rolagem, app_id, teclado |
| `wayland-arch` | container `archlinux:latest` + sway headless | o mesmo com o GTK mais recente |
| `flatpak (exploratório)` | `ubuntu-24.04` + GNOME SDK | confinamento dentro do sandbox do Flatpak |
| `audit + deny` | `ubuntu-24.04` | cadeia de suprimentos (RustSec, licenças, origens) |

Cada job Linux:

1. registra kernel, LSMs, ABI do Landlock, filtro seccomp herdado e versões
   (`scripts/ci-ambiente.sh`, também no resumo do job);
2. roda `fmt`, `clippy`, todos os testes, as sondas, os testes de confinamento e a comparação de
   bitmap;
3. confere o portão `no-poppler` e uma instalação com `PREFIX=/usr`, incluindo o caminho do
   renderizador gravado no `cps` e o `desktop-file-validate`;
4. se falhar, guarda os bitmaps divergentes como artefato.

## Release

O workflow `release.yml` roda quando uma tag `vX.Y.Z` é enviada (a versão tem de bater com a do
`Cargo.toml`). Ele compila no Ubuntu 24.04 nativo, em x86_64 e aarch64, roda **todos** os testes,
inclusive sondas e comparação confinado x livre, e chama `scripts/empacotar.sh`, que gera o
tarball realocável com `install.sh` e `MANIFESTO` e o `.deb` com dependências tiradas do
`dpkg-shlibdeps`. Depois junta tudo, gera o `SHA256SUMS` e cria o release como **rascunho**.
Ninguém publica sem revisar. Só o job `publicar` tem permissão de escrita, e nenhum segredo é usado.
A atestação de proveniência (Sigstore) só roda em repositório público.

O CI comum também roda `scripts/empacotar.sh` em cada job Linux e guarda os pacotes como
artefato por 14 dias, para testar antes de uma tag.

## Regras do workflow

- Permissões só de leitura; nenhum segredo; ações fixadas por SHA; checkout sem credenciais
  persistidas.
- Sem `continue-on-error` e sem `|| true` em testes de segurança. Os passos usam `!cancelled()` só
  para que todos os portões rodem e apareçam no relatório; qualquer falha deixa o job vermelho.
- Os containers rodam **sem** `--security-opt seccomp=unconfined`: o filtro padrão do Docker não
  atrapalha o confinamento.

## Testar o que foi publicado

O workflow `testar-release.yml` é rodado à mão (**Actions → testar-release → Run workflow**) depois
de publicar um release ou de anexar pacotes a ele. Baixa os próprios arquivos publicados, confere o
hash e segue o que o manual manda fazer:

| Pacote | Onde |
|---|---|
| instalador do Windows | Windows Server 2025 sem a `vulkan-1.dll` do sistema |
| `.deb` | Debian 13, Ubuntu 24.04 e 26.04 limpos (e Debian 13 em arm64) |
| pacote do Arch | `archlinux:latest` limpo |
| Flatpak | instalado do arquivo, com o GNOME 51 vindo do Flathub (x86_64 e aarch64) |
| `PKGBUILD` e manifesto do Flatpak | compilados como estão, a partir do que foi publicado |

Em todos, uma janela real abre um PDF. Se falta um pacote no release, o job falha; só os de ARM, que
podem ser anexados depois, viram um aviso. Só lê o release.

## Estado atual

Todos os jobs devem ficar verdes. A falha conhecida do Ubuntu 24.04 (detecção de JavaScript com o
poppler 24.02) foi resolvida com detecção própria no renderizador, sem alterar o teste.
O resultado de cada execução fica na aba **Actions** do repositório.

## Rodar localmente o que o CI roda

```bash
sh scripts/ci-ambiente.sh
make fmt clippy test no-poppler
make install DESTDIR="$PWD/destdir" PREFIX=/usr
```

Testes do Wayland (precisam de `sway`, `grim`, `wtype`, `jq`, Python com numpy e PIL, e
python-gobject com cairo para gerar o PDF de exemplo; `scripts/ci-deps-wayland.sh` instala tudo):

```bash
cargo build --workspace
scripts/wayland/funcional.sh
GSK_RENDERERS="padrao cairo ngl" scripts/wayland/medir.sh
```

O `medir.sh` sobe um sway próprio, sem monitor nem GPU, e não mexe na sua sessão. Capturas e
`resumo.md` ficam em `target/wayland/`.
