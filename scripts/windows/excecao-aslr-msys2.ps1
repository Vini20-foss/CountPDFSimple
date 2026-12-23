<#
.SYNOPSIS
  Exceção ao ASLR obrigatório e ao ASLR bottom-up só para o runtime do MSYS2, por caminho exato.

.DESCRIPTION
  Com "Forçar randomização de imagens" e "Randomizar alocações de memória (bottom-up)" ligados
  no sistema, o fork do runtime MSYS2/Cygwin (msys-2.0.dll) falha (0xC0000142, "cygheap read
  copy failed", erro 299) e o pacman/bash não funcionam.

  Grava, em Image File Execution Options, uma regra por executável de C:\msys64\usr com FILTRO
  DE CAMINHO COMPLETO (UseFilter + subchave com FilterFullPath), o mesmo mecanismo da opção
  "caminho exato" da Proteção contra Explorações. O tar.exe, curl.exe, find.exe etc. do System32
  continuam com a configuração do sistema. (Set-ProcessMitigation -PolicyFilePath ignora o
  atributo Path e grava só pelo nome; por isso não é usado.)

  Não afeta o CountPDFSimple: cps.exe, cps-render.exe e as DLLs do GTK/poppler são binários
  UCRT64 nativos, fora de C:\msys64\usr, e o renderizador pede ASLR forçado para si mesmo.

  Rode como administrador. Salva antes a configuração atual em
  %USERPROFILE%\exploit-protection-backup-<data>.xml. Rode de novo depois de instalar pacotes do
  MSYS2 que tragam executáveis novos em /usr. Lógica em AslrMsys2.psm1 (testada com Pester).

.PARAMETER Desfazer
  Remove só as regras criadas por este script.

.PARAMETER BackupOriginal
  Backup feito antes da primeira execução: nomes com regra lá nunca são alterados. Padrão: o
  backup mais antigo em %USERPROFILE%.
#>
[CmdletBinding()]
param(
    [switch]$Desfazer,
    [string]$Raiz = 'C:\msys64',
    [string]$BackupOriginal
)

$ErrorActionPreference = 'Stop'
Import-Module (Join-Path $PSScriptRoot 'AslrMsys2.psm1') -Force

$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
    [Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $admin) { throw 'Rode num PowerShell aberto como administrador.' }

$ifeo = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options'
$usr = Join-Path $Raiz 'usr'

if (-not $BackupOriginal) {
    $BackupOriginal = Get-ChildItem -LiteralPath $env:USERPROFILE -Filter 'exploit-protection-backup-*.xml' -File |
        Sort-Object Name | Select-Object -First 1 -ExpandProperty FullName
}
$proteger = Get-NomeProtegido -BackupOriginal $BackupOriginal
Write-Output "Regras do usuário preservadas (de $BackupOriginal): $($proteger.Count)"

$backup = Join-Path $env:USERPROFILE ("exploit-protection-backup-{0:yyyyMMdd-HHmmss}.xml" -f (Get-Date))
Get-ProcessMitigation -RegistryConfigFilePath $backup
Write-Output "Backup da configuração atual: $backup"

$exes = @(Get-ExecutavelMsys2 -Usr $usr)
$nomes = @($exes | Select-Object -ExpandProperty Name -Unique)

$limpas = Remove-RegraPorNome -Ifeo $ifeo -Nome $nomes -Proteger $proteger
Write-Output "Regras por nome removidas: $limpas"
Remove-RegraPorCaminho -Ifeo $ifeo -Nome $nomes

if ($Desfazer) {
    Write-Output 'Regras do MSYS2 removidas.'
    return
}

# Bytes de MitigationOptions gerados pelo próprio Windows num nome descartável.
$modelo = 'cps-modelo-aslr-msys2.exe'
Set-ProcessMitigation -Name $modelo -Disable ForceRelocateImages, BottomUp
$chaveModelo = Join-Path $ifeo $modelo
$bytes = [byte[]](Get-ItemProperty -LiteralPath $chaveModelo).MitigationOptions
Remove-Item -LiteralPath $chaveModelo -Recurse
if (-not $bytes) { throw 'Não foi possível gerar MitigationOptions.' }

Set-RegraPorCaminho -Ifeo $ifeo -Executavel $exes -MitigationOptions $bytes
$semRegra = @(Get-ExecutavelSemRegra -Ifeo $ifeo -Executavel $exes)
if ($semRegra.Count) { throw "Executáveis sem regra: $($semRegra.FullName -join ', ')" }
Write-Output "Regras por caminho: $($exes.Count) executáveis em $usr, cada um com a sua"

# Prova 1: 30 forks seguidos (a falha do bottom-up é intermitente).
& (Join-Path $usr 'bin\bash.exe') -c 'for i in $(/usr/bin/seq 30); do /usr/bin/true || exit 1; done; echo fork-ok'
if ($LASTEXITCODE -ne 0) { throw 'O fork do MSYS2 ainda falha.' }

# Prova 2: nenhum executável do sistema com o mesmo nome ganhou regra por nome.
$pastas = @('System32', 'System32\OpenSSH', 'SysWOW64') | ForEach-Object { Join-Path $env:SystemRoot $_ }
$colisoes = Get-RegraPorNomeColidente -Ifeo $ifeo -Nome $nomes -PastaSistema $pastas
if ($colisoes.Count) { throw "Regra por nome ainda presente: $($colisoes -join ', ')" }
Write-Output 'Executáveis do sistema com o mesmo nome seguem a configuração do sistema: ok'
