<!-- @v:1.0 @h:cps1 @t:contracts @s:ativo @c:docs/opencode/contracts.md fixes: - deps: crates/protocolo/src/lib.rs -->
# contracts — interfaces estáveis do CountPDFSimple

## C-01 Protocolo GUI ⇄ renderizador (QB-001)
- **Quadro:** cabeçalho fixo de 12 bytes (id `u32`, tipo, versão 1, tamanho) + corpo ≤ 64 KiB;
  tamanho declarado = tamanho real (`crates/protocolo/src/lib.rs`).
- **Um pedido em voo:** a GUI envia e espera a resposta antes do próximo; ids crescentes por
  janela; `Erro` carrega só `codigo`, mas o quadro carrega o `id` do pedido.
- **Bitmaps:** viajam em `memfd` selado, com `fstat` conferido pela GUI.
- **Tetos:** `MAX_PAGINAS` 100 000; `MAX_LADO_PX` 16 384; `MAX_BITMAP_BYTES` 256 MiB;
  `MAX_TILE_PX` e `MAX_MINIATURA_PX` 1 024, agora aplicados **também nas respostas**
  (`Tile`/`Miniatura`); `MAX_TEXTO_SELECIONADO_BYTES` 4 MiB; `MAX_ACHADOS_PAGINA` 256.
- **Códigos de erro:** 1 abrir, 2 sem documento, 3 página, 4 geometria, 5 bitmap,
  6 resposta acima do teto. Códigos são estáveis; texto do PDF nunca acompanha.
- **Mudança de contrato:** restringir `Tile`/`Miniatura` a 1 024 no consumidor (QB-001,
  11/12/2026) — o produtor já respeitava; o consumidor passou a reimpor.

## C-02 Posse de descritores
- A GUI abre o PDF e envia o fd por `SCM_RIGHTS`; o caminho nunca cruza o socket.
- O renderizador entrega pixels/texto em `memfd`; a GUI só mapeia após selos e `fstat`.
- Controle `SCM_RIGHTS` com mais de um fd é rejeitado/fechado; `MSG_CTRUNC` é erro.
- memfd recebido: **selos antes do tamanho** (`Memfd::de_fd_recebido`); tamanho só vale com
  `F_SEAL_SHRINK|GROW|WRITE|SEAL` presentes.

## C-03 Confinamento do renderizador
- Ordem: higiene → Landlock → seccomp; falha em qualquer etapa impede o desenho.
- Rede, `exec` e escrita no filesystem são negados; fontes são leitura via Landlock.
- Landlock: ABI mínima 4; direitos de fs = os que a ABI do kernel conhece (`direitos_fs`).
- seccomp: x86_64 e aarch64 (constantes da `libc`); metadados (`chmod`/`chown`/`utime`/`xattr`) nunca
  permitidos — o Landlock não os controla.
- Ambiente do renderizador: `env_clear` + `HOME`, `LANG`, `LC_ALL`, `LC_CTYPE`, `XDG_{CACHE,CONFIG,DATA}_HOME`,
  `FONTCONFIG_{FILE,PATH}`; `PWD=/`, cwd `/`.
- O renderizador nunca recebe caminho de arquivo, só o fd do documento.

## C-04 Instalação de usuário
- `~/.local/bin/cps`, `~/.local/libexec/countpdfsimple/cps-render`,
  `~/.local/share/applications/org.countpdfsimple.CPS.desktop` (Exec/TryExec absolutos),
  ícone em `~/.local/share/icons/hicolor/scalable/apps/`.
- Remoção: `make uninstall`; PDF padrão volta com `xdg-mime default <leitor> application/pdf`.
