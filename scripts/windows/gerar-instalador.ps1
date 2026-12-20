<#
.SYNOPSIS
  Gera o instalador do CountPDFSimple para Windows e os hashes de validação.

.DESCRIPTION
  1. Monta a pasta do programa (scripts/windows/montar-pacote.sh, no bash do MSYS2 UCRT64),
     que compila em release e confere que nenhuma DLL importada ficou de fora.
  2. Compila scripts\windows\instalador\CountPDFSimple.iss com o Inno Setup 6.
  3. Grava, ao lado do instalador, SHA384SUMS e SHA3-512SUMS no formato do sha384sum/sha3sum.

  SHA-384 confere com o PowerShell de qualquer Windows:
    (Get-FileHash .\CountPDFSimple-<versão>-instalador-x64.exe -Algorithm SHA384).Hash
  SHA3-512 é de outra família (Keccak), para quem quiser um segundo hash independente.

  Não altera nada fora de target\pacote. Não precisa de administrador.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\windows\gerar-instalador.ps1
#>
[CmdletBinding()]
param(
    [string]$Iscc,
    [string]$Msys2 = 'C:\msys64',
    # Usa a pasta já montada em target\pacote\CountPDFSimple.
    [switch]$SemMontar
)
$ErrorActionPreference = 'Stop'
$raiz = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
Import-Module (Join-Path $PSScriptRoot 'Instalador.psm1') -Force

$versao = Get-VersaoDoCargo -Texto ([IO.File]::ReadAllText((Join-Path $raiz 'Cargo.toml')))
$iscc = Find-Iscc -Informado $Iscc
$bash = Join-Path $Msys2 'usr\bin\bash.exe'
if (-not (Test-Path -LiteralPath $bash)) { throw "bash do MSYS2 não encontrado em $bash" }
$saida = Join-Path $raiz 'target\pacote'
$pacote = Join-Path $saida 'CountPDFSimple'

function Invoke-ComandoMsys2([string]$Comando) {
    $env:MSYSTEM = 'UCRT64'; $env:CHERE_INVOKING = '1'
    Push-Location -LiteralPath $raiz
    try {
        & $bash -l -c $Comando
        if ($LASTEXITCODE -ne 0) { throw "falhou no MSYS2: $Comando" }
    } finally { Pop-Location }
}

if (-not $SemMontar) {
    Write-Output '== montando a pasta do programa'
    Invoke-ComandoMsys2 'scripts/windows/montar-pacote.sh'
}
if (-not (Test-Path -LiteralPath (Join-Path $pacote 'bin\cps.exe'))) {
    throw "pasta do programa incompleta: $pacote"
}

Write-Output "== compilando o instalador $versao"
$iss = Join-Path $PSScriptRoot 'instalador\CountPDFSimple.iss'
& $iscc /Q "/DVersao=$versao" "/DPacote=$pacote" "/DSaida=$saida" $iss
if ($LASTEXITCODE -ne 0) { throw "ISCC falhou ($LASTEXITCODE)" }
$nome = "CountPDFSimple-$versao-instalador-x64.exe"
$instalador = Join-Path $saida $nome
if (-not (Test-Path -LiteralPath $instalador)) { throw "instalador não gerado: $instalador" }

Write-Output '== hashes'
$sha384 = (Get-FileHash -LiteralPath $instalador -Algorithm SHA384).Hash
# SHA3-512 pelo openssl do MSYS2 (o PowerShell 5.1 não tem SHA-3).
$env:MSYSTEM = 'UCRT64'
$linhaSha3 = & $bash -l -c "openssl dgst -sha3-512 -r '$(($instalador -replace '\\', '/'))'"
if ($LASTEXITCODE -ne 0 -or $linhaSha3 -notmatch '^([0-9a-f]{128}) ') { throw "SHA3-512 falhou: $linhaSha3" }
$sha3 = $Matches[1]
$utf8 = New-Object Text.UTF8Encoding($false)
[IO.File]::WriteAllText((Join-Path $saida 'SHA384SUMS'), (Format-LinhaDeHash -Hash $sha384 -Nome $nome) + "`n", $utf8)
[IO.File]::WriteAllText((Join-Path $saida 'SHA3-512SUMS'), (Format-LinhaDeHash -Hash $sha3 -Nome $nome) + "`n", $utf8)

$mb = (Get-Item -LiteralPath $instalador).Length / 1MB
Write-Output ("instalador: {0} ({1:N1} MB)" -f $instalador, $mb)
Write-Output "SHA-384:  $($sha384.ToLowerInvariant())"
Write-Output "SHA3-512: $sha3"
