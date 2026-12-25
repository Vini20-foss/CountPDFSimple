<#
.SYNOPSIS
  Instala o CountPDFSimple e prova que ele abre num Windows sem a vulkan-1.dll do driver de vídeo.

.DESCRIPTION
  Só para máquina descartável (o CI): cria um usuário comum, tira a vulkan-1.dll do System32,
  instala e desinstala o programa.

  1. O instalador silencioso termina bem e, com -Manifesto, grava os mesmos arquivos do pacote.
  2. Uma cópia da instalação sem a vulkan-1.dll não abre (0xC0000135). Prova que o teste enxerga o
     defeito.
  3. Um usuário comum abre um PDF, e depois um PDF com senha digitada pelo teclado.
  4. Toda DLL carregada pelo cps.exe vem da instalação ou do Windows; a vulkan-1.dll, da instalação.
  5. O desinstalador não deixa arquivos.

  Grava as capturas de tela em -Saida.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Instalador,
    [Parameter(Mandatory)][string]$Pdf,
    [Parameter(Mandatory)][string]$PdfComSenha,
    [Parameter(Mandatory)][string]$Senha,
    [Parameter(Mandatory)][string]$Saida,
    # arquivos.sha384 do pacote de onde saiu o instalador.
    [string]$Manifesto,
    [switch]$MaquinaDescartavel
)
$ErrorActionPreference = 'Stop'
if (-not $MaquinaDescartavel) { throw 'este teste altera o Windows; confirme com -MaquinaDescartavel' }
Import-Module (Join-Path $PSScriptRoot 'Instalador.psm1') -Force
Add-Type -AssemblyName System.Windows.Forms
Add-Type -Namespace Cps -Name Win -MemberDefinition @'
[DllImport("kernel32.dll")] public static extern uint SetErrorMode(uint modo);
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr janela);
'@
New-Item -ItemType Directory -Force -Path $Saida | Out-Null
$sistema = Join-Path $env:SystemRoot 'System32'
$instalado = Join-Path $env:ProgramFiles 'CountPDFSimple'

function Save-Captura([string]$Nome) {
    & (Join-Path $PSScriptRoot 'captura.ps1') -Saida (Join-Path $Saida $Nome)
}
function Wait-Ate([scriptblock]$Condicao, [int]$Segundos, [string]$Oque) {
    $fim = (Get-Date).AddSeconds($Segundos)
    while ((Get-Date) -lt $fim) {
        if (& $Condicao) { return }
        Start-Sleep -Milliseconds 500
    }
    Save-Captura 'falha.png'
    Get-Process cps, cps-render -ErrorAction SilentlyContinue | Format-Table Id, Name, MainWindowTitle | Out-String | Write-Output
    throw "não aconteceu em $Segundos s: $Oque"
}
function Stop-Leitor {
    Get-Process cps, cps-render -ErrorAction SilentlyContinue | Stop-Process -Force
    Wait-Ate { -not (Get-Process cps, cps-render -ErrorAction SilentlyContinue) } 20 'o leitor encerrar'
}

Write-Output '== vulkan-1.dll do sistema'
$vulkan = Join-Path $sistema 'vulkan-1.dll'
if (Test-Path -LiteralPath $vulkan) {
    & "$sistema\takeown.exe" /F $vulkan | Out-Null
    & "$sistema\icacls.exe" $vulkan /grant '*S-1-5-32-544:F' /Q | Out-Null
    Rename-Item -LiteralPath $vulkan -NewName 'vulkan-1.dll.guardada'
    Write-Output '   existia e foi tirada'
} else { Write-Output '   não existe neste Windows' }
if (Test-Path -LiteralPath $vulkan) { throw 'a vulkan-1.dll continua no System32' }

Write-Output '== 1. instalação silenciosa'
$p = Start-Process -FilePath $Instalador -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/SP-' -PassThru -Wait
if ($p.ExitCode -ne 0) { throw "o instalador saiu com $($p.ExitCode)" }
if ($Manifesto) {
    $linhas = Get-Content -LiteralPath $Manifesto -Encoding UTF8
    $dif = @(Compare-Manifesto -Pasta $instalado -Linhas $linhas |
        Where-Object { -not ($_.Situacao -eq 'sobrando' -and $_.Caminho -match '^unins\d{3}\.(exe|dat)$') })
    if ($dif.Count) { $dif | Format-Table | Out-String | Write-Output; throw 'instalação diferente do pacote' }
    Write-Output "   ok: $($linhas.Count) arquivos idênticos"
} else { Write-Output '   ok: instalado (sem manifesto para comparar)' }

Write-Output '== 2. sem a DLL em lugar nenhum, não abre'
$copia = Join-Path $env:SystemDrive 'cps-sem-vulkan'
Copy-Item -LiteralPath $instalado -Destination $copia -Recurse
Remove-Item -LiteralPath (Join-Path $copia 'bin\vulkan-1.dll')
[Cps.Win]::SetErrorMode(0x8003) | Out-Null # sem caixa de erro: o código de saída basta
# Sem ShellExecute, o processo herda o modo de erro; e o PATH só tem o Windows.
$inicio = New-Object Diagnostics.ProcessStartInfo (Join-Path $copia 'bin\cps.exe')
$inicio.UseShellExecute = $false
$inicio.EnvironmentVariables['PATH'] = "$sistema;$env:SystemRoot"
$p = [Diagnostics.Process]::Start($inicio)
if (-not $p.WaitForExit(30000)) {
    Save-Captura '0-sem-vulkan.png'
    $p.Refresh()
    Write-Output "   janela: '$($p.MainWindowTitle)'"
    $p.Modules | Where-Object { $_.ModuleName -match 'vulkan|gtk' } | ForEach-Object { Write-Output "   $($_.FileName)" }
    Stop-Leitor
    throw 'continuou no ar sem a vulkan-1.dll: o teste não prova nada'
}
if ($p.ExitCode -ne -1073741515) { throw ('saiu com 0x{0:X8}, e não 0xC0000135' -f $p.ExitCode) }
Write-Output '   ok: 0xC0000135 (DLL não encontrada)'
[Cps.Win]::SetErrorMode(0) | Out-Null
Remove-Item -LiteralPath $copia -Recurse -Force

Write-Output '== 3. abrir como usuário comum'
$usuario = 'cpsteste'
$frase = ConvertTo-SecureString ('Aa1!' + [guid]::NewGuid().ToString('N')) -AsPlainText -Force
New-LocalUser -Name $usuario -Password $frase -AccountNeverExpires | Out-Null
Add-LocalGroupMember -SID 'S-1-5-32-545' -Member $usuario
$credencial = New-Object Management.Automation.PSCredential("$env:COMPUTERNAME\$usuario", $frase)
$pasta = Join-Path $env:PUBLIC 'Documents'
Copy-Item -LiteralPath $Pdf, $PdfComSenha -Destination $pasta
function Start-Leitor([string]$Arquivo) {
    $alvo = Join-Path $pasta (Split-Path -Leaf $Arquivo)
    Start-Process -FilePath (Join-Path $instalado 'bin\cps.exe') -ArgumentList "`"$alvo`"" -Credential $credencial -WorkingDirectory $pasta
}
function Test-Aberto([string]$Arquivo) {
    $nome = [regex]::Escape([IO.Path]::GetFileNameWithoutExtension($Arquivo))
    [bool](Get-Process cps -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowTitle -match $nome }) -and
        [bool](Get-Process cps-render -ErrorAction SilentlyContinue)
}
Start-Leitor $Pdf
Wait-Ate { Test-Aberto $Pdf } 90 'o PDF comum abrir'
Start-Sleep -Seconds 4
Save-Captura '1-pdf.png'
Write-Output '   ok: PDF comum aberto, com o renderizador isolado no ar'

Write-Output '== 4. origem das DLLs carregadas'
[Diagnostics.Process]::EnterDebugMode()
$modulos = @((Get-Process cps).Modules | ForEach-Object { $_.FileName })
$fora = @($modulos | Where-Object { -not $_.StartsWith("$instalado\", 'OrdinalIgnoreCase') -and -not $_.StartsWith("$env:SystemRoot\", 'OrdinalIgnoreCase') })
if ($fora.Count) { throw "DLL de outro lugar: $($fora -join '; ')" }
$v = @($modulos | Where-Object { (Split-Path -Leaf $_) -eq 'vulkan-1.dll' })
if ($v.Count -ne 1 -or $v[0] -ne (Join-Path $instalado 'bin\vulkan-1.dll')) { throw "vulkan-1.dll carregada: $($v -join '; ')" }
Write-Output "   ok: $($modulos.Count) módulos; $($v[0])"
Stop-Leitor

Write-Output '== PDF com senha digitada'
Start-Leitor $PdfComSenha
Wait-Ate { [bool](Get-Process cps -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne [IntPtr]::Zero }) } 60 'a janela aparecer'
Start-Sleep -Seconds 8
Save-Captura '2-pedido-de-senha.png'
if (Test-Aberto $PdfComSenha) { throw 'o PDF com senha consta como aberto antes de a senha ser digitada' }
[Cps.Win]::SetForegroundWindow((Get-Process cps).MainWindowHandle) | Out-Null
Start-Sleep -Seconds 1
foreach ($c in $Senha.ToCharArray()) { [Windows.Forms.SendKeys]::SendWait("$c"); Start-Sleep -Milliseconds 150 }
[Windows.Forms.SendKeys]::SendWait('{ENTER}')
Wait-Ate { Test-Aberto $PdfComSenha } 60 'o PDF com senha abrir'
Start-Sleep -Seconds 3
Save-Captura '3-pdf-com-senha.png'
Stop-Leitor
Write-Output '   ok: PDF com senha aberto'

Write-Output '== 5. desinstalação'
$p = Start-Process -FilePath (Join-Path $instalado 'unins000.exe') -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART' -PassThru -Wait
if ($p.ExitCode -ne 0) { throw "o desinstalador saiu com $($p.ExitCode)" }
Wait-Ate { -not (Test-Path -LiteralPath $instalado) } 30 'a pasta sumir'
Write-Output '   ok: sem restos'
