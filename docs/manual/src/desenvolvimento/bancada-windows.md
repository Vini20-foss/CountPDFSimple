# Bancada de desenvolvimento no Windows

Como montar, numa máquina Windows 10/11, o mesmo ambiente que o job `windows` do CI usa, mais
as ferramentas de análise de segurança. Serve para um computador ou uma máquina virtual, inclusive
com o **ASLR obrigatório ligado para o sistema inteiro**.

## Dois toolchains, cada um com o seu papel

| Toolchain | Para quê | Por quê |
|---|---|---|
| Rust do **MSYS2 UCRT64** | compilar e testar `cps.exe`, `cps-render.exe` e tudo o que linka GTK/poppler | é o mesmo do CI; não mistura CRTs (msvcrt × ucrt) com as DLLs do GTK/poppler |
| Rust **MSVC** (rustup: 1.99, stable, nightly) | clippy/rustfmt, `cargo audit`/`deny`/`mutants`/`geiger`, **miri** e **ASan** nos crates sem GTK/poppler | o ASan do Rust no Windows existe só no alvo MSVC, com o runtime do Visual Studio |

Os crates `protocolo`, `telemetria`, `transporte` e `confinamento` compilam nos dois. `render` e
`gui` só no UCRT64.

## Instalação

Pelo `winget` (cada instalador tem o hash conferido pelo próprio winget):

```powershell
winget install --id Git.Git --exact --source winget
winget install --id MSYS2.MSYS2 --exact --source winget
winget install --id Rustlang.Rustup --exact --source winget
winget install --id Microsoft.VisualStudio.2022.BuildTools --exact --source winget --override "--quiet --wait --norestart --add Microsoft.VisualStudio.Workload.VCTools --add Microsoft.VisualStudio.Component.VC.Tools.x86.x64 --add Microsoft.VisualStudio.Component.VC.ASAN --add Microsoft.VisualStudio.Component.Windows11SDK.26100"
```

Com o ASLR obrigatório ligado, o instalador do MSYS2 copia os arquivos e trava no passo final;
veja [ASLR obrigatório e MSYS2](#aslr-obrigatório-e-msys2) antes de continuar.

Toolchains Rust e ferramentas (versões fixadas, compiladas da fonte com `--locked`):

```powershell
rustup toolchain install 1.99 --profile minimal --component clippy,rustfmt
rustup toolchain install nightly --profile minimal --component miri,rust-src,llvm-tools
cargo install --locked cargo-audit@0.23.0 cargo-deny@0.22.3 cargo-mutants@27.1.0
cargo install --locked cargo-fuzz@0.13.2 cargo-geiger@0.14.0 cargo-outdated@0.20.0
```

Pacotes do MSYS2 (no shell UCRT64), os mesmos do CI:

```bash
pacman-key --init && pacman-key --populate msys2
pacman -Syuu --noconfirm      # duas vezes: a 1ª atualiza o próprio pacman e fecha o shell
pacman -S --needed --noconfirm mingw-w64-ucrt-x86_64-{rust,gcc,pkgconf,poppler,cairo,gtk4,libadwaita,python-gobject,python-cairo} make
```

Testes dos scripts PowerShell (no PowerShell do usuário, sem administrador):

```powershell
Install-Module Pester -MinimumVersion 5.7.0 -Scope CurrentUser -SkipPublisherCheck
Install-Module PSScriptAnalyzer -Scope CurrentUser
Invoke-Pester scripts\windows\testes
```

O Windows já traz o Pester 3.4, que não roda esses testes. `-SkipPublisherCheck` é preciso
porque o Pester novo é assinado por outro certificado; a assinatura dele vale e pode ser conferida
com `Get-AuthenticodeSignature`.

## ASLR obrigatório e MSYS2

Com **Forçar randomização de imagens** (ASLR obrigatório) e **Randomizar alocações de memória**
(ASLR bottom-up) ligados para o sistema, o `fork` do runtime MSYS2/Cygwin (`msys-2.0.dll`) falha
com `0xC0000142` ou `cygheap read copy failed` (erro 299). O pacman, o bash e o `make` param de
funcionar.

O leitor **não** é afetado. `cps.exe`, `cps-render.exe` e as DLLs do GTK/poppler são binários
nativos do UCRT64: não usam o `msys-2.0.dll` e não fazem `fork`. O renderizador ainda pede para
si mesmo ASLR forçado, bottom-up e de alta entropia (`MITIGACOES` em `crates/confinamento`).

A solução é uma exceção só para os executáveis do runtime MSYS2, **por caminho exato**:

```powershell
# PowerShell como administrador
powershell -ExecutionPolicy Bypass -File scripts\windows\excecao-aslr-msys2.ps1
# para desfazer:
powershell -ExecutionPolicy Bypass -File scripts\windows\excecao-aslr-msys2.ps1 -Desfazer
```

O script:

1. salva a configuração atual de Proteção contra Explorações em
   `%USERPROFILE%\exploit-protection-backup-<data>.xml`;
2. grava uma regra por executável de `C:\msys64\usr` com filtro de caminho completo
   (`UseFilter` + `FilterFullPath` em Image File Execution Options), com uma subchave por
   caminho. Assim o `tar.exe`, o `curl.exe`, o `find.exe`, o `whoami.exe` e outros do System32,
   que têm o mesmo nome de executáveis do MSYS2, seguem a configuração do sistema;
3. desliga só o ASLR obrigatório e o bottom-up. A alta entropia e o resto continuam;
4. confere que cada executável tem a sua regra, faz 30 `fork` seguidos e verifica que nenhum
   executável do System32 ganhou regra por nome.

**Rode o script de novo depois de instalar pacotes do MSYS2** que tragam executáveis novos em
`/usr`: os que ainda não têm regra voltam a falhar no `fork`.

Erros que a primeira versão cometeu e que viraram teste (`scripts/windows/testes`):
- `Set-ProcessMitigation -PolicyFilePath` **ignora** o atributo `Path` e grava pelo nome. Com
  isso, dez programas do System32 ficaram sem ASLR obrigatório até a correção;
- o MSYS2 tem um executável chamado `[.exe`, que o PowerShell trata como curinga. Toda operação
  de caminho usa `-LiteralPath`, e as chaves são criadas pela API .NET do registro, porque o
  `New-Item` do PowerShell 5.1 não tem `-LiteralPath`;
- `usr\bin\hostname.exe` e `usr\lib\gettext\hostname.exe` têm o mesmo nome. Com uma subchave só
  por nome, um sobrescrevia o outro.

O **bash do Git for Windows** usa o mesmo runtime e também não funciona com o ASLR obrigatório.
A exceção não o cobre, por escolha: use o shell do MSYS2 ou o PowerShell.

## Leitura para o AppContainer

O renderizador roda num AppContainer **menos privilegiado** (LPAC), sem capacidades, numa
estação de janelas e num desktop próprios. Ele só lê pastas que concedam leitura a
**ALL RESTRICTED APPLICATION PACKAGES** (`S-1-15-2-2`). O grupo mais largo, ALL APPLICATION
PACKAGES (`S-1-15-2-1`), não vale para ele: as sondas mostraram que esse grupo dá leitura a
partes do registro do usuário. Instalado em Program
Files, a leitura já vale. Na bancada o binário fica em `target\` e as DLLs em
`C:\msys64\ucrt64`:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\windows\leitura-appcontainer.ps1
# para desfazer: o mesmo com -Desfazer
```

O script concede só leitura e execução, herdável, nunca escrita. Ele não precisa de
administrador quando as pastas são do usuário. O perfil do usuário e o `%TEMP%` continuam fechados
para o AppContainer, e as sondas provam isso. O CI faz o mesmo com `icacls`.

Observação: o instalador do MSYS2 deixa `C:\msys64` com o usuário como dono, então qualquer
processo do usuário pode trocar os binários do MSYS2. Numa máquina de desenvolvimento isso é o
esperado; o leitor instalado fica em Program Files, protegido.

## Rodar os portões

A suíte do job `windows` do CI, de uma vez, a partir do PowerShell (log em
`target\suite-local.log`):

```powershell
$env:MSYSTEM='UCRT64'; $env:CHERE_INVOKING='1'; & C:\msys64\usr\bin\bash.exe -l scripts/windows/suite-local.sh
```

Ou passo a passo, no **shell UCRT64** (`C:\msys64\ucrt64.exe`), na pasta do projeto:

```bash
cargo build --locked --workspace --all-targets
cargo test --locked -p protocolo -p telemetria -p transporte -p confinamento
cargo test --locked --no-fail-fast -p render -p gui    # sondas, comparação, GUI
```

No **PowerShell**, com o rustup:

```powershell
cargo +1.99 fmt --all -- --check
$env:CARGO_TARGET_DIR = "$PWD\target\msvc"
cargo +1.99 clippy --locked -p protocolo -p telemetria -p transporte -p confinamento --all-targets -- -D warnings
cargo audit
cargo deny check                          # precisa do git no PATH
cargo +nightly miri test -p protocolo --lib -- --skip proptests::
cargo +1.99 mutants -p protocolo --timeout 60
```

**ASan** (nightly MSVC; o runtime `clang_rt.asan_dynamic-x86_64.dll` vem do Build Tools e
precisa estar no `PATH`):

```powershell
$env:Path = "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Tools\MSVC\<versão>\bin\Hostx64\x64;$env:Path"
$env:CARGO_TARGET_DIR = "$PWD\target\asan"
$env:RUSTFLAGS = '-Zsanitizer=address'
cargo +nightly test --locked --target x86_64-pc-windows-msvc -p protocolo -p telemetria -p transporte
```

Pastas de build separadas (`target\msvc`, `target\asan`) evitam que os dois toolchains
recompilem o mesmo `target\debug` a cada troca.

## Gerar o instalador

Ferramentas: o MSYS2 UCRT64 da bancada e o Inno Setup 6.7.3, instalado só para o usuário:

```powershell
winget install --id JRSoftware.InnoSetup --exact --version 6.7.3 --scope user
```

Depois, um comando faz tudo (sem administrador):

```powershell
powershell -ExecutionPolicy Bypass -File scripts\windows\gerar-instalador.ps1
```

1. `scripts/windows/montar-pacote.sh` compila em release e monta
   `target\pacote\CountPDFSimple` (prefixo `bin/lib/share/etc`), só com as DLLs que os
   executáveis importam. Antes de qualquer execução, confere com `objdump -p` que toda DLL
   importada está em `bin\` ou na lista fixa das que vêm em todo Windows, e não no System32 desta
   máquina, que também tem DLLs de drivers: uma DLL faltando faria o Windows abrir uma caixa de
   erro na tela de quem instalou. Grava `target\pacote\arquivos.sha384`. Também avisa, sem parar,
   se alguma DLL do pacote tem versão mais nova no MSYS2 (`scripts/windows/conferir-dlls.sh`): os
   scanners de dependências só veem os crates. Com aviso, rode `pacman -Syu` e gere de novo.
2. O Inno Setup compila `scripts\windows\instalador\CountPDFSimple.iss` com compressão LZMA2.
3. Ao lado do instalador ficam `SHA384SUMS` e `SHA3-512SUMS`.

O ícone do Windows (`dados\windows\cps.ico`) sai do SVG oficial por
`scripts\windows\gerar-icone.ps1`. Só é preciso rodar de novo quando o ícone mudar. O
`crates/gui/build.rs` embute esse ícone e as informações de versão no `cps.exe` com o `windres`
do MSYS2.

### Conferir a instalação

Depois de instalar (como administrador), sem administrador:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\windows\conferir-instalacao.ps1
```

O script compara cada arquivo instalado com `arquivos.sha384`, tenta criar arquivo em cada pasta
do programa (tem de falhar) e lista os atalhos e o "Abrir com". As sondas de isolamento rodam
contra o renderizador **instalado** apontando `CPS_RENDER_BIN` para ele (no bash do MSYS2):

```bash
CPS_RENDER_BIN='C:\Program Files\CountPDFSimple\bin\cps-render.exe' \
    cargo test --locked -p render --test sonda_windows --test protocolo_windows
```

O job `windows (instalador)` do CI faz o caminho inteiro no Windows Server 2025, com
`scripts\windows\testar-instalador.ps1`: tira a `vulkan-1.dll` do sistema, prova que sem ela o
programa não abre, instala, abre um PDF comum e um com senha como usuário comum, confere de onde vem
cada DLL e desinstala. O script altera o Windows: só rode numa máquina descartável.

## O que a bancada já pegou

- **Renderizador morto antes de começar no Windows 11 recente.** Em builds recentes, todo processo
  confinado saía com `0xC0000142`, inclusive com zero mitigações. A causa: com `CREATE_NO_WINDOW`
  o processo ganha um console oculto, cujo `conhost.exe` nasce como filho dele, e a proibição de
  processos filhos barra esse filho. Os executores do CI (Windows Server) não mostravam
  isso. Hoje o renderizador nasce sem console (`DETACHED_PROCESS`). A suíte completa está em
  `scripts/windows/suite-local.sh`.

- **Telemetria desligada em silêncio no Windows.** O diretório vinha de `HOME`/`XDG_STATE_HOME`,
  que existem no shell do MSYS2 mas não num `cps.exe` aberto pelo Explorador. Foi achado rodando
  os testes pelo PowerShell, sem `HOME`. Agora usa `%LOCALAPPDATA%\CountPDFSimple`.

## Limites

- O ASan cobre só os crates sem GTK/poppler. O `render` e a `gui` linkam DLLs MinGW, que não
  combinam com o runtime do ASan do MSVC.
- O fuzz (`cargo fuzz`) no Windows exige o alvo MSVC, que não tem poppler. `cargo +nightly fuzz build`
  compila `decodificador` e `javascript`; `renderizador` fica no Linux, com `--features poppler`.
  Com o ASan, a pasta `bin\Hostx64\x64` do MSVC precisa estar no `PATH`.
