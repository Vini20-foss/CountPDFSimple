# Changelog

Todas as mudanças notáveis deste projeto são registradas aqui.

O formato segue o [Keep a Changelog](https://keepachangelog.com/pt-BR/1.1.0/), e o projeto adota o
[Versionamento Semântico](https://semver.org/lang/pt-BR/).

## [Não lançado]

### Adicionado

- Manual em mdBook (`docs/manual/`), com guia do usuário, empacotamento, segurança,
  desenvolvimento e referência; capturas de tela geradas com o leitor real (`scripts/capturas.sh`).
- `CONTRIBUTING.md`, `SECURITY.md`, `CODE_OF_CONDUCT.md` e modelos de issue e pull request.
- CI no GitHub Actions com execução real em Ubuntu 24.04 (x86_64 e aarch64), Debian 13, Arch Linux
  e, de forma exploratória, Flatpak (GNOME 51); `cargo audit` e `cargo deny`; compilação e
  verificação de links do manual.
- Teste que compara a página renderizada com e sem confinamento e exige igualdade byte a byte,
  para pegar degradação silenciosa causada pelo confinamento.
- Caminho do renderizador definido na compilação (`CPS_LIBEXECDIR`), para pacotes que o instalam
  em `/usr/libexec/countpdfsimple` ou `/app/libexec/countpdfsimple`. O `make install` aceita
  `LIBEXECDIR`.

### Corrigido

- Teste de referência de `AUDIT_ARCH` exigia o valor de x86_64 também em aarch64; agora há um
  valor por arquitetura. O filtro seccomp já estava correto.

### Problemas conhecidos

- Com poppler 24.02 (Ubuntu 24.04), JavaScript na ação de abertura (`/OpenAction`) não é
  detectado e o aviso não aparece. Nada é executado (R-36).
- No Flatpak, fontes do host em `/run/host/fonts` ficam fora das regras do Landlock (R-37, a
  testar).

## [0.1.0] — base, sem lançamento

Estado importado em 11/12/2026.

### Adicionado

- Interface GTK 4/libadwaita (`cps`) e renderizador isolado com poppler (`cps-render`), ligados
  por socket SEQPACKET; o PDF é passado por descritor e os pixels voltam em memfd selado.
- Confinamento do renderizador: higiene de processo, Landlock (ABI ≥ 4, direitos por ABI) e
  seccomp (x86_64 e aarch64), com falha fechada e sondas de fuga.
- Rolagem contínua, zoom de 25% a 800% em ladrilhos com cache, painel de miniaturas, salto por
  página.
- Seleção e cópia de texto higienizado; busca com destaque.
- Aviso de JavaScript e anexos embutidos.
- Telemetria local opcional, sem conteúdo do documento.
- Instalação de usuário com `.desktop` e ícones PNG e SVG.

[Não lançado]: https://github.com/Vini20-foss/CountPDFSimple/commits/main
[0.1.0]: https://github.com/Vini20-foss/CountPDFSimple/commit/9797212
