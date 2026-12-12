# Empacotamento

Notas para quem vai criar pacotes para uma distribuição. Os pacotes oficiais (`.deb`, PKGBUILD,
Flatpak) ainda estão em preparação.

## Instalação com prefixo e `DESTDIR`

```bash
make install DESTDIR="$pkgdir" PREFIX=/usr
```

| Variável | Padrão | Efeito |
|---|---|---|
| `PREFIX` | `~/.local` | raiz da instalação |
| `LIBEXECDIR` | `$(PREFIX)/libexec/countpdfsimple` | onde fica o `cps-render`; **gravado no binário** do `cps` |
| `DESTDIR` | vazio | raiz de montagem do pacote; não entra no caminho gravado |

## Como o `cps` encontra o renderizador

O caminho de `LIBEXECDIR` é gravado no `cps` durante a compilação (variável `CPS_LIBEXECDIR`,
definida pelo `make install`). A busca é feita nesta ordem, e vence o primeiro arquivo que existe:

1. ao lado do próprio `cps` (compilação de desenvolvimento);
2. `../libexec/countpdfsimple/` relativo ao `cps` (prefixo realocável: o pacote binário funciona
   extraído em qualquer pasta, em `/opt` ou em `~/.local`; links simbólicos são resolvidos antes);
3. o `LIBEXECDIR` gravado na compilação (pacote);
4. `~/.local/libexec/countpdfsimple/` (instalação de usuário);
5. `/usr/local/libexec/countpdfsimple/`.

O caminho do pacote vem **antes** do de usuário para que um `cps` de pacote não use um
`cps-render` antigo esquecido em `~/.local`, que poderia falar outra versão do protocolo.

| Formato | `PREFIX` | Renderizador em |
|---|---|---|
| Debian, Arch | `/usr` | `/usr/libexec/countpdfsimple/cps-render` |
| Flatpak | `/app` | `/app/libexec/countpdfsimple/cps-render` |

Ao compilar fora do `make`, defina a variável você mesmo:

```bash
CPS_LIBEXECDIR=/usr/libexec/countpdfsimple cargo build --release
```

## Cuidados

- **Não inclua `icon-theme.cache` nem `mimeinfo.cache`** no pacote. O `make install` os gera para
  a instalação de usuário; num pacote, quem atualiza esses caches é o gerenciador de pacotes
  (gatilhos do `dpkg`, hooks do `pacman`).
- Ícones: PNG de 16 a 512 px e SVG, em `hicolor`, como manda a especificação freedesktop. O
  `rsvg-convert` é necessário na compilação.
- **Não habilite a impressão via CUPS** passando o PDF: os filtros do CUPS interpretariam o arquivo
  fora do confinamento.
- O `cps` não pode linkar o poppler (portão `make no-poppler`).

## Flatpak

O job exploratório do CI mostrou que o confinamento funciona dentro do sandbox do Flatpak, então
**não é preciso uma variante menos segura**. Duas pendências para o manifesto:

- o GNOME SDK não traz poppler-glib: o manifesto precisa compilar o poppler;
- as fontes do sistema aparecem em `/run/host/fonts`, fora das regras do Landlock; documentos que
  usem fontes só presentes ali podem sair sem texto (R-37, a testar).
