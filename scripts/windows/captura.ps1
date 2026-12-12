# Captura a tela inteira do runner Windows em PNG (registro visual da interface no CI).
# Uso: pwsh -File scripts/windows/captura.ps1 -Saida arquivo.png [-CursorX x -CursorY y]
# Com -CursorX/-CursorY, move o ponteiro antes (dispara as dicas de região ao passar o mouse).
param(
    [Parameter(Mandatory = $true)][string]$Saida,
    [int]$CursorX = -1,
    [int]$CursorY = -1,
    [int]$Espera = 0
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing

if ($CursorX -ge 0 -and $CursorY -ge 0) {
    # Dois passos pequenos: a dica de região só abre com movimento real dentro dela.
    [System.Windows.Forms.Cursor]::Position = New-Object System.Drawing.Point($CursorX, $CursorY)
    Start-Sleep -Milliseconds 300
    [System.Windows.Forms.Cursor]::Position = New-Object System.Drawing.Point(($CursorX + 3), ($CursorY + 2))
}
if ($Espera -gt 0) { Start-Sleep -Milliseconds $Espera }

$tela = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$bmp = New-Object System.Drawing.Bitmap $tela.Width, $tela.Height
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.CopyFromScreen($tela.Location, [System.Drawing.Point]::Empty, $tela.Size)
$bmp.Save($Saida, [System.Drawing.Imaging.ImageFormat]::Png)
$g.Dispose(); $bmp.Dispose()
Write-Host "captura: $Saida ($($tela.Width)x$($tela.Height))"
