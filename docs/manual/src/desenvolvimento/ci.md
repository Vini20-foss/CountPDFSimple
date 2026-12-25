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
`dpkg-shlibdeps`. No fim, `scripts/release/completar.py` entrega os pacotes:

- **o release da tag já existe** (publicado ou rascunho, criado à mão): anexa só os arquivos que
  faltam, como os de ARM, e acrescenta as linhas deles em `SHA256SUMS`, `SHA384SUMS` e
  `SHA3-512SUMS`. Notas e pacotes já anexados não mudam;
- **não existe release**: cria um **rascunho** com todos os pacotes do Linux.

O workflow nunca publica. Só o job `publicar` tem permissão de escrita, e nenhum segredo é usado.

Para publicar à mão:

1. confira que o `main` já tem a versão nova no `Cargo.toml` e no metainfo; a tag tem de apontar para
   esse commit, senão o workflow para no começo;
2. crie o release pela página do GitHub, com as notas, o instalador do Windows e os `SHA*SUMS`, e
   publique. Os pacotes ARM entram quando o workflow termina, minutos depois;
3. se o workflow já criou um rascunho para a tag, edite e publique esse rascunho em vez de criar outro.

Se o job `publicar` falhar no meio, rode-o de novo: ele só faz o que falta. Se um hash publicado não
bate com o arquivo anexado, se há linha inválida num `SHA*SUMS` ou se um envio está incompleto, o job
para antes de alterar o release; corrija na página e rode-o de novo.

Pacotes são reconhecidos pelo nome, não pelo commit. Ao mover uma tag cujo release já recebeu pacotes
do workflow, apague antes esses pacotes e as linhas deles nos `SHA*SUMS`; senão, os antigos ficam.

Para ver o que seria feito
sem alterar nada, use `completar.py --ensaio`.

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
