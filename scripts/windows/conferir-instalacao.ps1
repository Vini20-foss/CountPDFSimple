<#
.SYNOPSIS
  Confere o CountPDFSimple instalado, sem administrador e sem alterar nada.

.DESCRIPTION
  1. Cada arquivo em Program Files\CountPDFSimple igual ao pacote gerado (SHA-384 de
     target\pacote\arquivos.sha384), sem arquivo faltando nem sobrando.
  2. O usuário atual não consegue criar arquivo em nenhuma pasta da instalação nem abrir para
     escrita o cps.exe e o cps-render.exe.
  3. Lista os atalhos (menu Iniciar, área de trabalho) e o registro de "Abrir com".

  Para provar o isolamento do renderizador instalado, rode depois as sondas com
  CPS_RENDER_BIN apontando para ele (o manual, em Bancada no Windows, mostra o comando).

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\windows\conferir-instalacao.ps1
#>
[CmdletBinding()]
param(
    [string]$Pasta = (Join-Path $env:ProgramFiles 'CountPDFSimple'),
    [string]$Manifesto
)
$ErrorActionPreference = 'Stop'
$raiz = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
if (-not $Manifesto) { $Manifesto = Join-Path $raiz 'target\pacote\arquivos.sha384' }
Import-Module (Join-Path $PSScriptRoot 'Instalador.psm1') -Force
$falhas = 0

if (-not (Test-Path -LiteralPath (Join-Path $Pasta 'bin\cps.exe'))) { throw "CountPDFSimple não está instalado em $Pasta" }

Write-Output '== 1. arquivos iguais ao pacote (SHA-384)'
# O desinstalador (unins000.exe/.dat) é criado pelo próprio instalador, fora do pacote.
$dif = @(Compare-Manifesto -Pasta $Pasta -Linhas (Get-Content -LiteralPath $Manifesto -Encoding UTF8) |
    Where-Object { -not ($_.Situacao -eq 'sobrando' -and $_.Caminho -match '^unins\d{3}\.(exe|dat)$') })
if ($dif.Count -eq 0) { Write-Output "   ok: $((Get-Content -LiteralPath $Manifesto).Count) arquivos idênticos" }
else { $falhas++; $dif | ForEach-Object { Write-Output "   FALHA: $($_.Situacao) $($_.Caminho)" } }

Write-Output '== 2. pasta protegida contra o usuário comum'
$pastas = @(Get-Item -LiteralPath $Pasta) + @(Get-ChildItem -LiteralPath $Pasta -Recurse -Directory)
$graveis = 0
foreach ($d in $pastas) {
    $teste = Join-Path $d.FullName (".cps-teste-" + [guid]::NewGuid())
    try {
        [IO.File]::Create($teste, 1, [IO.FileOptions]::DeleteOnClose).Dispose()
        $graveis++; Write-Output "   FALHA: dá para criar arquivo em $($d.FullName)"
    } catch [UnauthorizedAccessException] { Write-Verbose "protegida: $($d.FullName)" }
}
foreach ($exe in 'bin\cps.exe', 'bin\cps-render.exe') {
    try {
        [IO.File]::Open((Join-Path $Pasta $exe), 'Open', 'Write', 'ReadWrite').Dispose()
        $graveis++; Write-Output "   FALHA: dá para escrever em $exe"
    } catch [UnauthorizedAccessException] { Write-Verbose "protegido: $exe" }
}
if ($graveis -eq 0) { Write-Output "   ok: nenhuma das $($pastas.Count) pastas nem os executáveis aceitam escrita" } else { $falhas++ }

Write-Output '== 3. atalhos e "Abrir com" (opcionais, conforme escolhido no instalador)'
$atalhos = @(
    (Join-Path ([Environment]::GetFolderPath('CommonPrograms')) 'CountPDFSimple.lnk'),
    (Join-Path ([Environment]::GetFolderPath('CommonDesktopDirectory')) 'CountPDFSimple.lnk'))
foreach ($a in $atalhos) {
    if (Test-Path -LiteralPath $a) {
        $alvo = (New-Object -ComObject WScript.Shell).CreateShortcut($a).TargetPath
        Write-Output "   atalho: $a -> $alvo"
        if ($alvo -ne (Join-Path $Pasta 'bin\cps.exe')) { $falhas++; Write-Output '   FALHA: atalho aponta para outro lugar' }
    } else { Write-Output "   sem atalho: $a" }
}
$abrirCom = Get-ItemProperty -LiteralPath 'Registry::HKEY_LOCAL_MACHINE\Software\Classes\.pdf\OpenWithProgids' -ErrorAction SilentlyContinue
if ($abrirCom -and $abrirCom.PSObject.Properties.Name -contains 'CountPDFSimple.PDF') {
    # O valor existe: tipo REG_SZ vazio, como o do Edge (REG_NONE não aparece aqui).
    $cmd = (Get-ItemProperty -LiteralPath 'Registry::HKEY_LOCAL_MACHINE\Software\Classes\CountPDFSimple.PDF\shell\open\command').'(default)'
    Write-Output "   Abrir com: $cmd"
    if ($cmd -ne ('"{0}" "%1"' -f (Join-Path $Pasta 'bin\cps.exe'))) { $falhas++; Write-Output '   FALHA: comando inesperado' }
} else { Write-Output '   sem "Abrir com"' }

if ($falhas -eq 0) { Write-Output 'RESULTADO: instalação conferida, tudo certo.' }
else { Write-Output "RESULTADO: $falhas problema(s)."; exit 1 }
