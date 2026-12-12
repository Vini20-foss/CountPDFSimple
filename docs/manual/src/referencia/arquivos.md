# Arquivos instalados

Caminhos para a instalação de usuário (`PREFIX=~/.local`); num pacote, troque o prefixo por `/usr`.

| Arquivo | Função |
|---|---|
| `bin/cps` | interface |
| `libexec/countpdfsimple/cps-render` | renderizador confinado |
| `share/applications/org.countpdfsimple.CPS.desktop` | entrada do menu e associação a `application/pdf` |
| `share/icons/hicolor/{16,22,24,32,48,64,128,256,512}x…/apps/org.countpdfsimple.CPS.png` | ícones |
| `share/icons/hicolor/scalable/apps/org.countpdfsimple.CPS.svg` | ícone vetorial |

## Arquivos criados em uso

| Arquivo | Função |
|---|---|
| `$XDG_STATE_HOME/CountPDFSimple/telemetria.jsonl` (padrão `~/.local/state/…`) | telemetria local (veja [Privacidade](../usuario/privacidade.md)) |

O leitor não cria outros arquivos: não há configuração gravada nem cache em disco. O cache de
ladrilhos fica só em memória.

O identificador da aplicação é `org.countpdfsimple.CPS`.
