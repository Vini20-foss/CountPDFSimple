# Arquivos instalados

## Windows

Tudo em `C:\Program Files\CountPDFSimple` (só administradores alteram):

| Arquivo ou pasta | Função |
|---|---|
| `bin\cps.exe` | interface (com o ícone do programa) |
| `bin\cps-render.exe` | renderizador, sempre aberto isolado pela interface |
| `bin\*.dll` | GTK, libadwaita, poppler e o que eles importam, do MSYS2 UCRT64 |
| `lib\gdk-pixbuf-2.0\2.10.0\` | módulo PNG para os ícones da interface |
| `share\glib-2.0\schemas\` | configurações do GTK |
| `share\icons\` | ícones da interface (Adwaita) e do programa |
| `share\poppler\` | tabelas para texto chinês, japonês e coreano |
| `share\locale\pt_BR\` | traduções do GTK e do libadwaita |
| `share\licenses\` | licença do CountPDFSimple e das bibliotecas incluídas |
| `etc\fonts\` | configuração do fontconfig (usa as fontes do Windows) |
| `unins000.exe`, `unins000.dat` | desinstalador |

Opcionais, conforme escolhido no instalador: atalho no menu Iniciar e na área de trabalho de
todos os usuários, e as chaves de "Abrir com" em `HKLM\Software\Classes` e
`HKLM\Software\RegisteredApplications`. Em uso: `%LOCALAPPDATA%\CountPDFSimple`
(preferências e telemetria local) e a pasta do AppContainer em
`%LOCALAPPDATA%\Packages\countpdfsimple.renderizador` (cache de fontes do renderizador).

## Linux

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
| `%LOCALAPPDATA%\CountPDFSimple\telemetria.jsonl` | a mesma telemetria, no Windows |
| `%LOCALAPPDATA%\CountPDFSimple\preferencias.txt` (Linux: `$XDG_CONFIG_HOME/CountPDFSimple/`) | tema e ajuste de visão (`tema=…`, `visao=…`); valores desconhecidos são ignorados |

O leitor não cria outros arquivos: a única configuração gravada é a das preferências acima e
não há cache em disco. O cache de ladrilhos fica só em memória.

O identificador da aplicação é `org.countpdfsimple.CPS`.
