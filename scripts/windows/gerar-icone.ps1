<#
.SYNOPSIS
  Gera dados\windows\cps.ico a partir do ícone oficial (dados\org.countpdfsimple.CPS.svg).

.DESCRIPTION
  Rasteriza o SVG com o rsvg-convert do MSYS2 UCRT64 em 16 a 256 px e monta o .ico: bitmap de
  32 bits até 128 px e PNG em 256 px. Só lê o SVG do
  repositório e só grava o .ico de saída; nada é baixado. Rodar de novo só quando o ícone mudar.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\windows\gerar-icone.ps1
#>
[CmdletBinding()]
param(
    [string]$Svg,
    [string]$Saida,
    [string]$Msys2 = 'C:\msys64'
)
$ErrorActionPreference = 'Stop'
# No Windows PowerShell 5.1 o `$PSScriptRoot` ainda está vazio nos valores padrão do param.
$raiz = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
if (-not $Svg) { $Svg = Join-Path $raiz 'dados\org.countpdfsimple.CPS.svg' }
if (-not $Saida) { $Saida = Join-Path $raiz 'dados\windows\cps.ico' }
Import-Module (Join-Path $PSScriptRoot 'Icone.psm1') -Force

$rsvg = Join-Path $Msys2 'ucrt64\bin\rsvg-convert.exe'
if (-not (Test-Path -LiteralPath $rsvg)) { throw "rsvg-convert não encontrado em $rsvg" }
# As DLLs do rsvg-convert estão ao lado dele: sem isso no PATH o Windows mostra uma caixa de
# erro por DLL ausente (error_patterns EP-CPS-37).
$env:PATH = (Join-Path $Msys2 'ucrt64\bin') + ';' + $env:PATH

$temp = Join-Path ([IO.Path]::GetTempPath()) ("cps-icone-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $temp | Out-Null
try {
    Add-Type -AssemblyName System.Drawing
    $imagens = foreach ($lado in 16, 20, 24, 32, 40, 48, 64, 128, 256) {
        $png = Join-Path $temp "$lado.png"
        & $rsvg -w $lado -h $lado -o $png -- (Resolve-Path -LiteralPath $Svg).Path
        if ($LASTEXITCODE -ne 0) { throw "rsvg-convert falhou em $lado px" }
        if ($lado -eq 256) {
            $dados = [IO.File]::ReadAllBytes($png)
        } else {
            $bmp = New-Object System.Drawing.Bitmap($png)
            try {
                $area = New-Object System.Drawing.Rectangle(0, 0, $lado, $lado)
                $bits = $bmp.LockBits($area, 'ReadOnly', 'Format32bppArgb')
                $bgra = New-Object byte[] (4 * $lado * $lado)
                for ($y = 0; $y -lt $lado; $y++) {
                    [Runtime.InteropServices.Marshal]::Copy(
                        [IntPtr]($bits.Scan0.ToInt64() + $y * $bits.Stride), $bgra, 4 * $lado * $y, 4 * $lado)
                }
                $bmp.UnlockBits($bits)
            } finally { $bmp.Dispose() }
            $dados = ConvertTo-DibIcone -Largura $lado -Altura $lado -Bgra $bgra
        }
        [pscustomobject]@{ Lado = $lado; Dados = $dados }
    }
    $pasta = Split-Path -Parent $Saida
    if (-not (Test-Path -LiteralPath $pasta)) { New-Item -ItemType Directory -Path $pasta | Out-Null }
    [IO.File]::WriteAllBytes($Saida, (ConvertTo-Ico -Imagens $imagens))
    Write-Output "gerado: $Saida ($((Get-Item -LiteralPath $Saida).Length) bytes)"
} finally {
    Remove-Item -LiteralPath $temp -Recurse -Force
}
