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
- Zoom por pinça no touchpad (Wayland) e na tela de toque.
- Dicas de uso ao passar o mouse: com o mouse parado, um cartão com nome, atalho, o que o
  controle faz e como usar. Ligadas por padrão no Windows; no Linux, pelo item "Dicas ao passar
  o mouse" do menu. Com elas desligadas, cada controle mostra o rótulo simples do sistema.
- Tema no estilo do Windows 11 (claro e escuro), usado na versão para Windows.
- Testes em Wayland real (sway headless) no CI: nitidez por escala e renderizador do GTK, troca
  de escala com o app aberto, rolagem, app_id e teclado (`scripts/wayland/`).
- Teste que compara a página renderizada com e sem confinamento e exige igualdade byte a byte,
  para pegar degradação silenciosa causada pelo confinamento.
- Binários prontos para Linux x86_64 e aarch64: tarball com prefixo realocável e `install.sh`
  (instala em `/usr/local` ou `~/.local`, remove e verifica bibliotecas) e `.deb`. Os pacotes são
  reprodutíveis (`SOURCE_DATE_EPOCH`), e o instalador só aceita caminhos dentro do próprio prefixo.
  O workflow `release.yml` gera um rascunho de release com `SHA256SUMS` a cada tag `v*`.
- Caminho do renderizador definido na compilação (`CPS_LIBEXECDIR`), para pacotes que o instalam
  em `/usr/libexec/countpdfsimple` ou `/app/libexec/countpdfsimple`. O `make install` aceita
  `LIBEXECDIR`.

### Corrigido

- O aviso de JavaScript não aparecia no Ubuntu 24.04 (poppler 24.02) quando o script estava na ação
  de abertura do documento. O renderizador agora tem detecção própria, independente da versão do
  poppler. Ela também enxerga nomes ofuscados (`/J#53`) e catálogos comprimidos em object streams.
  Tem limites de trabalho contra arquivos feitos para travá-la; um arquivo que os esgota recebe o
  aviso e abre normalmente.
  Nada mudou na execução: o leitor nunca executa JavaScript.
- Página borrada em monitores HiDPI e com escala fracionária no Wayland (1,25; 1,5; 1,75; 2): os
  tiles agora são renderizados em pixels físicos e alinhados à grade do monitor, inclusive depois de
  rolar e ao mover a janela para um monitor de outra escala. Medido contra a renderização de
  referência: de 23–26 dB para 52–61 dB (idêntico na prática).
- No Wayland sem D-Bus de sessão a janela recebia o app_id `cps` e perdia o ícone e o
  agrupamento na dock; agora é sempre `org.countpdfsimple.CPS`.
- Teste de referência de `AUDIT_ARCH` exigia o valor de x86_64 também em aarch64; agora há um
  valor por arquitetura. O filtro seccomp já estava correto.

### Problemas conhecidos

- PDFs muito grandes (mais de 4096 object streams) podem mostrar o aviso de JavaScript sem ter
  script; o documento abre normalmente (R-40).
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
