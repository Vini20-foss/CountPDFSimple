# Variáveis de ambiente

## Execução

| Variável | Valores | Efeito |
|---|---|---|
| `CPS_TELEMETRIA` | `0` | desliga a telemetria local; nenhum arquivo é criado |
| `CPS_DEBUG_DRAG` | qualquer | imprime no stderr os eventos de arrasto (depuração da interface) |
| `CPS_PERMITIR_X11` | `1` | Linux: numa sessão Wayland o leitor tira `DISPLAY` e `XAUTHORITY` do próprio ambiente e usa só o Wayland, para não virar cliente do Xwayland ([modelo de ameaça](../seguranca/modelo.md)). `1` desliga isso; só para diagnóstico |
| `CPS_SEM_DOACAO` | `1` | não mostra o pedido de doação na primeira abertura (testes automáticos); continua em **Sobre** |
| `SPEECHD_ADDRESS` | `unix_socket:<caminho absoluto>` | Linux: socket do speech-dispatcher para ler em voz alta (o padrão é `$XDG_RUNTIME_DIR/speech-dispatcher/speechd.sock`). Qualquer outra forma, como `inet_socket:…`, é recusada e não há voz |

O renderizador **não herda** o ambiente da interface. Ele recebe só `HOME`, `LANG`, `LC_ALL`,
`LC_CTYPE`, `XDG_CACHE_HOME`, `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `FONTCONFIG_FILE` e
`FONTCONFIG_PATH`, com `PWD=/`. Ficam de fora, de propósito, tokens, `SSH_AUTH_SOCK`,
`DBUS_SESSION_BUS_ADDRESS`, `XDG_RUNTIME_DIR`, `WAYLAND_DISPLAY`, `DISPLAY` e `PATH`.

## Compilação

| Variável | Efeito |
|---|---|
| `CPS_LIBEXECDIR` | caminho absoluto onde o `cps` procura o `cps-render`, gravado no binário (veja [Empacotamento](../sistema/empacotamento.md)) |
| `RUSTUP_TOOLCHAIN` | versão do Rust usada pelo `cargo` (o CI usa `1.99`) |

## Makefile

| Variável | Padrão | Efeito |
|---|---|---|
| `PREFIX` | `~/.local` | raiz da instalação |
| `LIBEXECDIR` | `$(PREFIX)/libexec/countpdfsimple` | destino do `cps-render` |
| `DESTDIR` | vazio | raiz de montagem para pacotes |
| `CARGO`, `RSVG` | `cargo`, `rsvg-convert` | ferramentas usadas |
| `AUDIT`, `DENY`, `MUTANTS`, `GEIGER` | `~/.cargo/bin/…` | ferramentas de análise |

## Testes e CI

| Variável | Usada por | Efeito |
|---|---|---|
| `CPS_SONDA_ALVO` | sonda `chmod` | arquivo que a sonda tenta alterar |
| `CPS_JOB` | `scripts/ci-ambiente.sh` | nome do job no relatório |
| `CPS_GNOME_VERSOES` | `scripts/ci-flatpak-explorar.sh` | versões do GNOME SDK a tentar (padrão `51 50 49 48`) |
| `CPS_POPPLER_VERSAO` | `scripts/ci-flatpak-explorar.sh` | poppler compilado no SDK (padrão `26.11.0`) |

As variáveis do executor de testes pesados estão em [Fuzz e ferramentas de
análise](../desenvolvimento/analise.md).
