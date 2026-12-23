# Funções do gerar-instalador.ps1 (testadas em testes\Instalador.Tests.ps1).

function Get-VersaoDoCargo {
    <#
    .SYNOPSIS
      Versão do workspace no Cargo.toml (primeira linha `version = "x.y.z"` da seção
      [workspace.package]).
    #>
    [CmdletBinding()]
    param([Parameter(Mandatory)][string]$Texto)
    $na = $false
    foreach ($linha in $Texto -split "`r?`n") {
        if ($linha -match '^\s*\[(.+)\]\s*$') { $na = ($Matches[1] -eq 'workspace.package'); continue }
        if ($na -and $linha -match '^\s*version\s*=\s*"([0-9]+\.[0-9]+\.[0-9]+[0-9A-Za-z.+-]*)"\s*$') {
            return $Matches[1]
        }
    }
    throw 'versão do [workspace.package] não encontrada no Cargo.toml'
}

function Format-LinhaDeHash {
    <#
    .SYNOPSIS
      Linha no formato do sha384sum/sha3sum em modo binário: "<hash em minúsculas> *<nome>".
    #>
    [CmdletBinding()]
    param(
        [Parameter(Mandatory)][string]$Hash,
        [Parameter(Mandatory)][string]$Nome
    )
    if ($Hash -notmatch '^[0-9A-Fa-f]+$') { throw "hash inválido: $Hash" }
    if ($Nome -match '[\\/\r\n]') { throw "nome com separador ou quebra de linha: $Nome" }
    '{0} *{1}' -f $Hash.ToLowerInvariant(), $Nome
}

function Find-Iscc {
    <#
    .SYNOPSIS
      Caminho do ISCC.exe do Inno Setup 6: o informado, a instalação por usuário (winget
      --scope user) ou a por máquina. Nada vem do PATH.
    #>
    [CmdletBinding()]
    param([string]$Informado, [string[]]$Candidatos)
    if ($Informado) {
        if (Test-Path -LiteralPath $Informado -PathType Leaf) { return (Resolve-Path -LiteralPath $Informado).Path }
        throw "ISCC.exe não encontrado em $Informado"
    }
    if (-not $Candidatos) {
        $Candidatos = @(
            (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe'),
            (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'),
            (Join-Path $env:ProgramFiles 'Inno Setup 6\ISCC.exe'))
    }
    foreach ($c in $Candidatos) {
        if ($c -and (Test-Path -LiteralPath $c -PathType Leaf)) { return $c }
    }
    throw 'Inno Setup 6 não encontrado (winget install JRSoftware.InnoSetup --scope user)'
}

function Compare-Manifesto {
    <#
    .SYNOPSIS
      Compara a pasta instalada com o manifesto do pacote (linhas "<sha384>  <caminho relativo>",
      como o sha384sum grava). Devolve objetos { Caminho; Situacao } para o que difere:
      'faltando', 'alterado' ou 'sobrando'. Vazio = idêntico.
    #>
    [CmdletBinding()]
    param(
        [Parameter(Mandatory)][string]$Pasta,
        [Parameter(Mandatory)][string[]]$Linhas
    )
    $esperado = @{}
    foreach ($l in $Linhas) {
        if ($l -match '^([0-9a-f]{96}) [ *](.+)$') { $esperado[($Matches[2] -replace '/', '\')] = $Matches[1] }
        elseif ($l.Trim()) { throw "linha de manifesto inválida: $l" }
    }
    $base = (Resolve-Path -LiteralPath $Pasta).Path.TrimEnd('\') + '\'
    $achados = @{}
    foreach ($f in Get-ChildItem -LiteralPath $Pasta -Recurse -File -Force) {
        $achados[$f.FullName.Substring($base.Length)] = $f.FullName
    }
    foreach ($rel in $esperado.Keys | Sort-Object) {
        if (-not $achados.ContainsKey($rel)) { [pscustomobject]@{ Caminho = $rel; Situacao = 'faltando' }; continue }
        $h = (Get-FileHash -LiteralPath $achados[$rel] -Algorithm SHA384).Hash.ToLowerInvariant()
        if ($h -ne $esperado[$rel]) { [pscustomobject]@{ Caminho = $rel; Situacao = 'alterado' } }
    }
    foreach ($rel in $achados.Keys | Sort-Object) {
        if (-not $esperado.ContainsKey($rel)) { [pscustomobject]@{ Caminho = $rel; Situacao = 'sobrando' } }
    }
}

Export-ModuleMember -Function Get-VersaoDoCargo, Format-LinhaDeHash, Find-Iscc, Compare-Manifesto