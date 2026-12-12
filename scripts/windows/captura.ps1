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
    # Posiciona e depois gera movimento como entrada de mouse de verdade (mouse_event): só
    # reposicionar o cursor não chega ao GTK como movimento, e a dica de região só abre com
    # movimento real dentro dela.
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class Mouse {
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint f, int dx, int dy, uint d, UIntPtr e);
}
'@
    [Mouse]::SetCursorPos($CursorX - 12, $CursorY - 8) | Out-Null
    foreach ($passo in 1..4) {
        Start-Sleep -Milliseconds 120
        [Mouse]::mouse_event(0x0001, 3, 2, 0, [UIntPtr]::Zero)  # MOUSEEVENTF_MOVE, relativo
    }
}
if ($Espera -gt 0) { Start-Sleep -Milliseconds $Espera }

$tela = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$bmp = New-Object System.Drawing.Bitmap $tela.Width, $tela.Height
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.CopyFromScreen($tela.Location, [System.Drawing.Point]::Empty, $tela.Size)
$bmp.Save($Saida, [System.Drawing.Imaging.ImageFormat]::Png)
$g.Dispose(); $bmp.Dispose()
Write-Host "captura: $Saida ($($tela.Width)x$($tela.Height))"
