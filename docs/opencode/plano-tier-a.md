<!-- @v:1.0 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/plano-tier-a.md fixes: - deps: docs/plano.md, docs/manual/src/SUMMARY.md -->
# Plano — tier A “uso diário seguro”

**Objetivo:** trocar o zathura pelo CountPDFSimple sem ressalvas de segurança.
**Critério de aceitação:** licença no repo; binários instalados no escopo do usuário com `.desktop`,
ícone e PDF padrão; segunda chamada foca a janela existente e abre o arquivo nela; renderizador morto
ou travado não deixa a GUI pendurada; corpus hostil passa em `make check`; fuzz mínimo do decodificador.

**Must-NOT-Have:** novas features visuais, fase 5 (confinamento da GUI), impressão, senha, anexos,
reescrita de PDF, mudança de motor.

## Tarefas

| # | Entrega | Evidência |
|---|---|---|
| 1 | `LICENSE` GPL-3.0-or-later (texto local SPDX) | arquivo + `Cargo.toml` coerente |
| 2 | `~/.local/bin/cps`, `~/.local/libexec/countpdfsimple/cps-render`, `.desktop`, ícone SVG | `which cps`, `xdg-mime query default application/pdf`, `gtk-launch` |
| 3 | Descoberta do renderizador: ao lado → `$HOME/.local/libexec` → `/usr/local/libexec` | testes unitários de candidatos |
| 4 | Instância única: `HANDLES_OPEN`, uma `Tela` por processo; segunda chamada abre no existente | 2 lançamentos, 1 processo, 2 `documento_aberto` na telemetria |
| 5 | Documento morto: erro/timeout do worker mata o filho, marca morto e avisa | matar `cps-render` e navegar: GUI responde |
| 6 | Corpus hostil (xref quebrado, MediaBox gigante, Kids recursivo, stream mentiroso, 0 páginas, aninhamento) | teste de integração com timeout; nunca SIGSEGV |
| 7 | Fuzz do decodificador do protocolo com `cargo-fuzz` (sessão curta) | relatório com tempo e nº de execuções |

## Riscos e rollback

- PDF padrão: altera `~/.config/mimeapps.list`; reverter com `xdg-mime default <anterior>`.
- Instalação é aditiva em `~/.local`; remover = apagar os 4 arquivos instalados.
- `HANDLES_OPEN` muda o caminho de argumentos: se quebrar, voltar ao `run_with_args(&[])` capturando o
  argumento antes (comportamento atual).
