# Confere o CountPDFSimple no seu Windows 10 ou 11, de preferencia numa maquina virtual, porque
# instala pacotes e muda permissoes do MSYS2. Faz o mesmo que o CI: MSYS2 UCRT64, leitura para o
# AppContainer so no MSYS2 e em target\, diagnostico da sandbox, testes, sondas e capturas.
#
# Uso, num PowerShell como administrador, na pasta do projeto extraido (ex.: C:\cps-teste):
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows\verificar-vm.ps1
# Desfazer a permissao concedida ao AppContainer:
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows\verificar-vm.ps1 -Desfazer
#
# Arquivo so com ASCII: o Windows PowerShell 5.1 le .ps1 sem BOM como ANSI.
param(
    [switch]$Desfazer,
    [switch]$SemCapturas,
    [string]$Msys = 'C:\msys64'
)
$ErrorActionPreference = 'Stop'
$raiz = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$pacotes = 'rust gcc pkgconf poppler cairo gtk4 libadwaita python-gobject python-cairo' -split ' ' |
    ForEach-Object { "mingw-w64-ucrt-x86_64-$_" }
# S-1-15-2-2 = ALL RESTRICTED APPLICATION PACKAGES: o unico grupo que o renderizador (LPAC) enxerga.
$todosOsPacotes = '*S-1-15-2-2'

$principal = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'Abra o PowerShell como administrador (a permissao no MSYS2 exige).'
}

if ($Desfazer) {
    & icacls "$Msys\ucrt64" /remove:g $todosOsPacotes /T /C /Q | Out-Null
    if (Test-Path "$raiz\target") { & icacls "$raiz\target" /remove:g $todosOsPacotes /T /C /Q | Out-Null }
    Write-Host 'Permissao do AppContainer removida do MSYS2 e de target\.'
    exit 0
}

if (-not (Test-Path "$Msys\usr\bin\bash.exe")) {
    if (-not (Get-Command winget -ErrorAction SilentlyContinue)) {
        throw "MSYS2 nao encontrado em $Msys e sem winget. Instale o MSYS2 (msys2.org) e rode de novo."
    }
    # O winget confere o hash do instalador contra o manifesto.
    & winget install --id MSYS2.MSYS2 --exact --accept-source-agreements --accept-package-agreements
    if (-not (Test-Path "$Msys\usr\bin\bash.exe")) { throw "MSYS2 nao apareceu em $Msys." }
}

$bash = "$Msys\usr\bin\bash.exe"
$env:MSYSTEM = 'UCRT64'
$env:CHERE_INVOKING = '1'
Set-Location $raiz

function Msys([string]$comando) {
    & $bash -lc $comando
    if ($LASTEXITCODE -ne 0) { throw "falhou no MSYS2: $comando" }
}

# Duas vezes: a primeira pode atualizar so o nucleo do MSYS2.
Msys 'pacman -Syu --noconfirm'
Msys 'pacman -Syu --noconfirm'
Msys ("pacman -S --needed --noconfirm " + ($pacotes -join ' '))

New-Item -ItemType Directory -Force "$raiz\target" | Out-Null
& icacls "$Msys\ucrt64" /grant "${todosOsPacotes}:(OI)(CI)RX" /T /C /Q | Out-Null
& icacls "$raiz\target" /grant "${todosOsPacotes}:(OI)(CI)RX" /Q | Out-Null

# Versao exata do Windows para o relatorio (sem nome de usuario nem de maquina).
$cv = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
$env:CPS_WINDOWS = "$($cv.ProductName) $($cv.DisplayVersion) build $($cv.CurrentBuild).$($cv.UBR)"

$argumentos = if ($SemCapturas) { '--sem-capturas' } else { '' }
& $bash -lc "bash scripts/windows/verificar-vm.sh $argumentos"
Write-Host ''
Write-Host "Relatorio em: $raiz\relatorio-vm (envie a pasta compactada)."
