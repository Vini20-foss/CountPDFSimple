# Empacotamento

Notas para quem gera os pacotes oficiais ou empacota para uma distribuição. Todos os formatos
saem do mesmo `make install`, então instalam os mesmos arquivos (veja
[Arquivos instalados](../referencia/arquivos.md)).

| Formato | Onde está | Gera com | Testado com |
|---|---|---|---|
| `.tar.gz` realocável | `scripts/empacotar.sh` | `scripts/empacotar.sh` | `install.sh`, conferidor e remoção num Debian 13 limpo |
| `.deb` | `scripts/empacotar.sh` | idem (em Debian/Ubuntu) | `apt install` com as Recommends num Debian 13 limpo, conferidor, `funcional.sh` no sway, remoção |
| Arch | `empacotamento/arch/PKGBUILD` | `makepkg` | `scripts/pacote/testar-arch.sh` num `archlinux:latest` limpo |
| Flatpak | `empacotamento/flatpak/org.countpdfsimple.CPS.yml` | `flatpak-builder` (+ `flatpak build-bundle` no release) | `scripts/pacote/conferir-flatpak.sh`: permissões, arquivos, voz e `funcional.sh` no sandbox, a partir do bundle instalado |

Os três primeiros são conferidos por `scripts/pacote/conferir-instalado.sh PREFIXO LIBEXECDIR`
(arquivos no lugar, `desktop-file-validate`, `appstreamcli validate`, a voz instalada falando pt
e en de verdade com `scripts/voz/fumaca.py` e, com `FUNCIONAL=1`, o teste funcional no Wayland).

## Instalação com prefixo e `DESTDIR`

```bash
make voz                                   # motor da voz + base + pacotes de idioma (uma vez)
make install VOZ=1 DESTDIR="$pkgdir" PREFIX=/usr
```

| Variável | Padrão | Efeito |
|---|---|---|
| `PREFIX` | `~/.local` | raiz da instalação |
| `LIBEXECDIR` | `$(PREFIX)/libexec/countpdfsimple` | onde ficam `cps-render` e `cps-voz`; **gravado no binário** do `cps` |
| `DESTDIR` | vazio | raiz de montagem do pacote; não entra no caminho gravado |
| `VOZ` | `0` | `1` instala a voz interna: `cps-voz`, a base em `share/countpdfsimple/voz/espeak-ng-data` (núcleo, pt, en; 1,6 MB) e os créditos |

Sem `VOZ=1` o leitor funciona igual e lê em voz alta só pela voz do sistema (speech-dispatcher).

## Como o `cps` encontra o renderizador e a voz

O caminho de `LIBEXECDIR` é gravado no `cps` durante a compilação (variável `CPS_LIBEXECDIR`,
definida pelo `make install`). A busca é feita nesta ordem, e vence o primeiro arquivo que existe:

1. ao lado do próprio `cps` (compilação de desenvolvimento);
2. `../libexec/countpdfsimple/` relativo ao `cps` (prefixo realocável: o pacote binário funciona
   extraído em qualquer pasta, em `/opt` ou em `~/.local`; links simbólicos são resolvidos antes);
3. o `LIBEXECDIR` gravado na compilação (pacote);
4. `~/.local/libexec/countpdfsimple/` (instalação de usuário);
5. `/usr/local/libexec/countpdfsimple/`.

O caminho do pacote vem **antes** do de usuário para que um `cps` de pacote não use um
`cps-render` antigo esquecido em `~/.local`, que poderia falar outra versão do protocolo. O
`cps-voz` é procurado do mesmo jeito; a base da voz, em `<prefixo>/share/countpdfsimple/voz/`
relativo ao `cps`.

| Formato | `PREFIX` | Renderizador e voz em |
|---|---|---|
| Debian | `/usr` | `/usr/libexec/countpdfsimple/` |
| Arch | `/usr` | `/usr/lib/countpdfsimple/` (as diretrizes do Arch usam `/usr/lib/<pacote>` para executáveis internos) |
| Flatpak | `/app` | `/app/libexec/countpdfsimple/` |
| `.tar.gz` | qualquer | `<prefixo>/libexec/countpdfsimple/` |

Ao compilar fora do `make`, defina a variável você mesmo:

```bash
CPS_LIBEXECDIR=/usr/lib/countpdfsimple cargo build --release
```

## A voz interna nos pacotes

- O **motor** (`scripts/voz/construir-espeak.sh`) é o eSpeak NG 1.52.0, clonado da tag e
  **recusado se o commit não for o fixado no script**. Sai sem áudio próprio, sem thread e sem
  MBROLA/Klatt/sonic, ligado estático no `cps-voz`. Depende só da libc, libm e libgcc
  (`readelf -d`); o `.deb` declara isso pelo `dpkg-shlibdeps`.
- Antes de compilar, o script aplica `scripts/voz/espeak-ng-ordem-estavel.patch`. O compilador de
  dicionários do eSpeak NG trunca nomes de grupo de regras em 2 bytes; no japonês e no coreano
  vários grupos ficam com o mesmo nome, e o desempate era pelo **endereço no heap** de cada grupo
  (`compiledict.c`, `rgroup_sorter`). O `ja_dict` saía com outra ordem no Arch que no Ubuntu
  (achado ao testar o PKGBUILD). Com o patch o desempate é a ordem na fonte, e os sete pacotes
  de idioma saem byte a byte iguais no Ubuntu 24.04 e no Arch.
- Os **pacotes de idioma** (`.cpsvoz`) e o `SHA384SUMS` não vão em nenhum pacote do sistema:
  são publicados no Release. O workflow de release os refaz e confere contra o manifesto embutido
  no leitor (`crates/voz/src/manifesto.rs`); se um byte divergir, o release falha.
- Builds de distro (PKGBUILD, Flatpak) usam `CPS_VOZ_CONFERIR=0`: só a base é instalada, e uma
  divergência nos `.cpsvoz` gerados ali vira aviso, não falha.
- Créditos e licenças do motor: `share/countpdfsimple/voz/CREDITOS.txt` e `COPYING.UCD`
  (tabelas Unicode, licença Unicode-DFS-2016). No `.deb` eles também vão no `copyright`; no
  Arch, em `/usr/share/licenses/countpdfsimple/`.
- Para tocar a voz interna, o GTK precisa do módulo de mídia GStreamer e do `wavparse` e da saída
  de áudio do `gst-plugins-good`: no Arch, `gst-plugins-good` é **dependência obrigatória** do
  PKGBUILD (o `gtk4` já traz o GStreamer; o `pkgrel 2` passou a exigir o pacote de plugins); no
  Debian/Ubuntu são Recommends do `.deb` (`libgtk-4-media-gstreamer`,
  `gstreamer1.0-plugins-good`). O runtime do GNOME já tem os dois.

## Debian e `.tar.gz`

`scripts/empacotar.sh [versão]` gera os dois em `dist/` (o `.deb` só onde houver `dpkg-deb`).
Compila o motor se ainda não estiver em `target/espeak-ng` (precisa de `git` e `cmake`);
`CPS_SEM_VOZ=1` gera os pacotes sem a voz interna. Datas fixas (`SOURCE_DATE_EPOCH` do último
commit), para o mesmo código gerar os mesmos bytes.

## Arch Linux

O `PKGBUILD` compila a partir da tag `v<versão>` do Git; o motor vem por
`git+https://github.com/espeak-ng/espeak-ng.git#commit=…`, e o `construir-espeak.sh` confere o
commit de novo. Os crates são baixados no `prepare()` (`cargo fetch --locked`); `build()`,
`check()` e `package()` rodam sem rede. `options=('!lto')`: o LTO do makepkg deixaria só bitcode
do GCC nas bibliotecas estáticas do motor, que o `rustc` liga sem `-flto`. A voz interna é
incluída no pacote (`cps-voz` + base pt/en) e `gst-plugins-good` é dependência obrigatória;
`speech-dispatcher` e `espeak-ng` ficam em `optdepends` para a voz do sistema (opcional).

```bash
cd empacotamento/arch && makepkg -si
```

Antes de mudar o PKGBUILD, rode o teste num Arch limpo (compila o commit atual, roda `namcap`,
instala, confere e remove) e atualize o `.SRCINFO`, que o teste também compara:

```bash
docker run --rm -v "$PWD:/src:ro" archlinux:latest /src/scripts/pacote/testar-arch.sh /src
```

```bash
makepkg --printsrcinfo > .SRCINFO
```

## Flatpak

```bash
flatpak install flathub org.gnome.Sdk//51 org.gnome.Platform//51 org.freedesktop.Sdk.Extension.rust-stable//26.08
```

```bash
flatpak-builder --user --install --force-clean flatpak-build empacotamento/flatpak/org.countpdfsimple.CPS.yml
```

```bash
FUNCIONAL=1 dbus-run-session -- scripts/pacote/conferir-flatpak.sh
```

O workflow de release faz o mesmo nas duas arquiteturas e publica um bundle
(`flatpak build-bundle`, com o Flathub como origem do runtime).

- **Permissões:** `wayland`, `fallback-x11`, `dri`, `ipc` e `pulseaudio` (só para a voz interna).
  Sem rede, sem `--filesystem` (os PDFs chegam pelo portal) e sem acesso ao speech-dispatcher:
  no Flatpak a leitura em voz alta tem duas camadas no projeto (sistema → interna), mas a camada
  do sistema não existe no sandbox (runtime sem `speech-dispatcher` nem socket), então a voz
  interna é usada diretamente, com português e inglês na base e os demais idiomas em `.cpsvoz`
  instalados manualmente por **Leitura em voz alta → Instalar idioma…** (portal).
- **Wayland primeiro, X11 só como fallback.** Medido no sandbox: em sessão Wayland,
  `WAYLAND_DISPLAY=wayland-1`, `DISPLAY` vazio e `/tmp/.X11-unix` vazio; numa sessão sem Wayland,
  `DISPLAY=:0` e `/tmp/.X11-unix/X0` aparecem. O código ainda aplica o isolamento do X11
  (`isolar_do_x11`) como defesa em profundidade.
- O GNOME SDK não traz poppler-glib; o manifesto compila o poppler 26.12.0 (tarball fixado por
  SHA-256), só a biblioteca glib, sem rede, assinatura digital nem Qt.
- O job exploratório do CI mostrou que o Landlock e o seccomp do renderizador funcionam dentro
  do sandbox do Flatpak sem afrouxar nada.
- O módulo do app tem rede **só durante o build**, para o `cargo fetch --locked`; o resto roda
  com `CARGO_NET_OFFLINE`. O Flathub não aceita rede no build: para publicar lá, troque a fonte
  `dir` pela tag e o commit do Git e gere o `cargo-sources.json` com o
  [flatpak-cargo-generator](https://github.com/flatpak/flatpak-builder-tools/tree/master/cargo)
  a partir do `Cargo.lock`.
- O Flathub também exige que o ID seja de um domínio do projeto ou `io.github.<usuário>.<app>`;
  `org.countpdfsimple.CPS` só serve se o projeto tiver o domínio `countpdfsimple.org`.
- As fontes do sistema aparecem em `/run/host/fonts`, fora das regras do Landlock; documentos que
  usem fontes só presentes ali podem sair sem texto (ainda a testar).

## Cuidados

- **Não inclua `icon-theme.cache`, `mimeinfo.cache` nem `intent.cache`** no pacote. O
  `make install` só os gera numa instalação direta (sem `DESTDIR`); num pacote, quem atualiza
  esses caches é o gerenciador de pacotes (gatilhos do `dpkg`, hooks do `pacman`). O
  `intent.cache` vem do `update-desktop-database` mais novo (Arch) e conflitava com o do sistema.
- Ícones: PNG de 16 a 512 px e SVG, em `hicolor`, como manda a especificação freedesktop. O
  `rsvg-convert` é necessário na compilação.
- Metainfo do AppStream em `share/metainfo/org.countpdfsimple.CPS.metainfo.xml` (GNOME Software,
  KDE Discover, Flatpak). Ao lançar uma versão, acrescente o `<release>` dela: o workflow de
  release recusa a tag se a versão não estiver lá.
- **Não habilite a impressão via CUPS** passando o PDF: os filtros do CUPS interpretariam o arquivo
  fora do confinamento.
- O `cps` não pode linkar o poppler (portão `make no-poppler`).
- Scripts de teste que abrem a interface devem exportar `CPS_SEM_DOACAO=1`: na primeira abertura
  o leitor mostra o pedido de doação, que tomaria o foco do teclado.
