# Monta um arquivo .ico (testado em testes\Icone.Tests.ps1).
#
# Tamanhos até 128 px vão como bitmap de 32 bits (DIB com máscara AND), 256 px vai como PNG: é o
# formato que todo leitor de ícone aceita. PNG nos tamanhos pequenos é válido desde o Vista, mas
# o System.Drawing (e outros leitores) os interpreta como bitmap e mostra ruído
# (error_patterns EP-CPS-43).

function ConvertTo-DibIcone {
    <#
    .SYNOPSIS
      Bytes de uma imagem de ícone em DIB de 32 bits: BITMAPINFOHEADER, pixels BGRA de baixo
      para cima e máscara AND de 1 bit (zerada: a transparência vem do alfa).
    .PARAMETER Bgra
      Pixels de cima para baixo, 4 bytes por pixel (B, G, R, A), sem preenchimento.
    #>
    [CmdletBinding()]
    param(
        [Parameter(Mandatory)][int]$Largura,
        [Parameter(Mandatory)][int]$Altura,
        [Parameter(Mandatory)][byte[]]$Bgra
    )
    if ($Largura -lt 1 -or $Largura -gt 256 -or $Altura -lt 1 -or $Altura -gt 256) {
        throw "tamanho inválido: ${Largura}x$Altura"
    }
    $linha = 4 * $Largura
    if ($Bgra.Length -ne $linha * $Altura) { throw 'pixels não batem com o tamanho' }
    $linhaMascara = [int]([math]::Ceiling($Largura / 32.0)) * 4
    $fluxo = New-Object IO.MemoryStream
    $w = New-Object IO.BinaryWriter($fluxo)
    $w.Write([uint32]40); $w.Write([int32]$Largura); $w.Write([int32](2 * $Altura))
    $w.Write([uint16]1); $w.Write([uint16]32); $w.Write([uint32]0)
    $w.Write([uint32]($linha * $Altura + $linhaMascara * $Altura))
    $w.Write([int32]0); $w.Write([int32]0); $w.Write([uint32]0); $w.Write([uint32]0)
    for ($y = $Altura - 1; $y -ge 0; $y--) { $w.Write($Bgra, $y * $linha, $linha) }
    $w.Write((New-Object byte[] ($linhaMascara * $Altura)))
    $w.Flush()
    , $fluxo.ToArray()
}

function ConvertTo-Ico {
    <#
    .SYNOPSIS
      Bytes de um .ico. Cada imagem tem Lado (1..256) e Dados (DIB de ConvertTo-DibIcone ou
      PNG). O cabeçalho de cada entrada diz o lado; 256 é gravado como 0.
    #>
    [CmdletBinding()]
    param([Parameter(Mandatory)][object[]]$Imagens)

    foreach ($i in $Imagens) {
        if ($i.Lado -lt 1 -or $i.Lado -gt 256) { throw "lado inválido: $($i.Lado)" }
        if (([byte[]]$i.Dados).Length -lt 8) { throw "imagem de $($i.Lado) px vazia" }
    }
    $fluxo = New-Object IO.MemoryStream
    $w = New-Object IO.BinaryWriter($fluxo)
    $w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]$Imagens.Count)
    $deslocamento = 6 + 16 * $Imagens.Count
    foreach ($i in $Imagens) {
        $lado = if ($i.Lado -eq 256) { 0 } else { $i.Lado }
        $w.Write([byte]$lado); $w.Write([byte]$lado); $w.Write([byte]0); $w.Write([byte]0)
        $w.Write([uint16]1); $w.Write([uint16]32)
        $w.Write([uint32]$i.Dados.Length); $w.Write([uint32]$deslocamento)
        $deslocamento += $i.Dados.Length
    }
    foreach ($i in $Imagens) { $w.Write([byte[]]$i.Dados) }
    $w.Flush()
    , $fluxo.ToArray()
}

Export-ModuleMember -Function ConvertTo-DibIcone, ConvertTo-Ico
