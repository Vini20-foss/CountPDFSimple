<#
.SYNOPSIS
  Dá leitura+execução ao AppContainer (ALL RESTRICTED APPLICATION PACKAGES, S-1-15-2-2) nas
  pastas da bancada de desenvolvimento, para o renderizador confinado.

.DESCRIPTION
  O renderizador roda num AppContainer menos privilegiado (LPAC), sem capacidades, e só lê o
  que concede leitura a S-1-15-2-2 (ou ao SID do contêiner). Troca a regra antiga para
  S-1-15-2-1, de versões anteriores deste script. Instalado, o programa fica em Program Files,
  que já concede isso. Na bancada, o
  binário fica em target\ e as DLLs do GTK/poppler em C:\msys64\ucrt64; o CI faz o mesmo
  (passo "Leitura para o AppContainer" em .github/workflows/ci.yml).

  Concede só leitura+execução, herdável, nunca escrita. O perfil do usuário e o TEMP continuam
  fechados para o AppContainer (as sondas provam). Não exige administrador se as pastas são do
  usuário. Lógica em LeituraAppContainer.psm1 (testada com Pester).

.PARAMETER Desfazer
  Remove só a regra que este script concede.

.PARAMETER Pasta
  Pastas alvo. Padrão: C:\msys64\ucrt64 e a pasta target\ do projeto.

.PARAMETER Listar
  Só mostra as pastas que seriam alteradas e o estado de cada uma; não muda nada.
#>
[CmdletBinding()]
param(
    [switch]$Desfazer,
    [switch]$Listar,
    [string[]]$Pasta
)

$ErrorActionPreference = 'Stop'
# $PSScriptRoot não existe nos valores padrão do param() no PowerShell 5.1 com -File: o padrão
# é calculado aqui, a partir do caminho do próprio script.
$aqui = Split-Path -Parent $MyInvocation.MyCommand.Path
Import-Module (Join-Path $aqui 'LeituraAppContainer.psm1') -Force
if (-not $Pasta) {
    $projeto = Split-Path -Parent (Split-Path -Parent $aqui)
    $Pasta = @('C:\msys64\ucrt64', (Join-Path $projeto 'target'))
}

if ($Listar) {
    foreach ($p in $Pasta) {
        $estado = if (Test-Path -LiteralPath $p -PathType Container) { Test-LeituraAppContainer -Pasta $p } else { 'inexistente' }
        Write-Output ("{0}: {1}" -f $p, $estado)
    }
    return
}

foreach ($p in $Pasta) {
    if (-not (Test-Path -LiteralPath $p)) { New-Item -ItemType Directory -Path $p | Out-Null }
    if ($Desfazer) {
        $mudou = Revoke-LeituraAppContainer -Pasta $p
        Write-Output ("{0}: {1}" -f $p, $(if ($mudou) { 'leitura removida' } else { 'nada a remover' }))
    } else {
        $mudou = Grant-LeituraAppContainer -Pasta $p
        if (-not (Test-LeituraAppContainer -Pasta $p)) { throw "Leitura não ficou aplicada em $p" }
        Write-Output ("{0}: {1}" -f $p, $(if ($mudou) { 'leitura concedida' } else { 'já tinha leitura' }))
    }
}
