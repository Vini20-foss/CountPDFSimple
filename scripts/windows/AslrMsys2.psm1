<#
  Regras de Proteção contra Explorações (Image File Execution Options) por CAMINHO EXATO para os
  executáveis do runtime MSYS2. Usado por excecao-aslr-msys2.ps1 e testado por
  testes/AslrMsys2.Tests.ps1 numa chave de teste em HKCU (sem administrador).

  Toda operação de caminho usa -LiteralPath: o MSYS2 tem um executável chamado "[.exe", e o
  PowerShell trataria o "[" como curinga.
#>

Set-StrictMode -Version Latest

$script:Subchave = 'CountPDFSimple-msys2'
$script:ValoresMitigacao = 'MitigationOptions', 'MitigationAuditOptions', 'EAFModules'

function New-ChaveRegistro {
    <#
      Cria (ou abre) uma chave de registro pelo caminho literal. O New-Item do PowerShell 5.1 não
      tem -LiteralPath e trata "[" como curinga mesmo no provedor de registro; por isso, API .NET.
      Aceita caminhos "HKLM:\..." e "HKCU:\...".
    #>
    [CmdletBinding(SupportsShouldProcess)]
    param([Parameter(Mandatory)][string]$Chave)
    if ($Chave -notmatch '^(HKLM|HKCU):\\(.+)$') { throw "Caminho de registro não suportado: $Chave" }
    $hive = if ($Matches[1] -eq 'HKLM') { [Microsoft.Win32.Registry]::LocalMachine } else { [Microsoft.Win32.Registry]::CurrentUser }
    $sub = $Matches[2].TrimEnd('\')
    if ($PSCmdlet.ShouldProcess($Chave, 'criar chave')) {
        $k = $hive.CreateSubKey($sub)
        if ($null -eq $k) { throw "Não foi possível criar $Chave" }
        $k.Dispose()
    }
}

function Get-ExecutavelMsys2 {
    <# Executáveis do runtime MSYS2 (tudo sob <raiz>\usr). #>
    [CmdletBinding()]
    [OutputType([IO.FileInfo])]
    param([Parameter(Mandatory)][string]$Usr)
    if (-not (Test-Path -LiteralPath $Usr -PathType Container)) { throw "Pasta inexistente: $Usr" }
    Get-ChildItem -LiteralPath $Usr -Recurse -Filter *.exe -File
}

function Get-NomeProtegido {
    <# Nomes de executável que tinham regra antes da primeira execução (backup XML original). #>
    [CmdletBinding()]
    [OutputType([string[]])]
    param([string]$BackupOriginal)
    if (-not $BackupOriginal) { return @() }
    if (-not (Test-Path -LiteralPath $BackupOriginal -PathType Leaf)) { throw "Backup inexistente: $BackupOriginal" }
    [xml]$x = Get-Content -LiteralPath $BackupOriginal -Raw
    $apps = $x.SelectNodes('/MitigationPolicy/AppConfig')
    @($apps | ForEach-Object { $_.GetAttribute('Executable') } | Where-Object { $_ })
}

function Remove-RegraPorNome {
    <#
      Remove os valores de mitigação gravados POR NOME nos nomes dados (deixados pela primeira
      versão do script, que usava Set-ProcessMitigation -PolicyFilePath). Nomes em -Proteger
      (regras do usuário anteriores ao script) nunca são tocados. Devolve quantos limpou.
    #>
    [CmdletBinding(SupportsShouldProcess)]
    [OutputType([int])]
    param(
        [Parameter(Mandatory)][string]$Ifeo,
        [Parameter(Mandatory)][string[]]$Nome,
        [string[]]$Proteger = @()
    )
    $limpas = 0
    foreach ($n in $Nome) {
        if ($Proteger -contains $n) { continue }
        $k = Join-Path $Ifeo $n
        if (-not (Test-Path -LiteralPath $k)) { continue }
        $props = Get-ItemProperty -LiteralPath $k
        if ($null -eq $props.PSObject.Properties['MitigationOptions']) { continue }
        if ($PSCmdlet.ShouldProcess($k, 'remover regra por nome')) {
            foreach ($v in $script:ValoresMitigacao) {
                Remove-ItemProperty -LiteralPath $k -Name $v -ErrorAction SilentlyContinue
            }
            $limpas++
        }
    }
    $limpas
}

function Remove-ChaveVazia {
    [CmdletBinding(SupportsShouldProcess)]
    param([Parameter(Mandatory)][string]$Chave)
    if (-not (Test-Path -LiteralPath $Chave)) { return }
    $item = Get-Item -LiteralPath $Chave
    $resto = @($item.Property | Where-Object { $_ -ne 'UseFilter' })
    if ($item.SubKeyCount -eq 0 -and $resto.Count -eq 0 -and $PSCmdlet.ShouldProcess($Chave, 'remover chave vazia')) {
        Remove-Item -LiteralPath $Chave
    }
}

function Get-SubchaveDoCaminho {
    <#
      Nome da subchave de um caminho. Um por caminho, não por nome: o MSYS2 tem executáveis com o
      mesmo nome em pastas diferentes (usr\bin\hostname.exe e usr\lib\gettext\hostname.exe), e
      uma subchave só por nome fazia o último sobrescrever o primeiro.
    #>
    [CmdletBinding()]
    [OutputType([string])]
    param([Parameter(Mandatory)][string]$Caminho)
    $sha = [Security.Cryptography.SHA256]::Create()
    try {
        $hash = $sha.ComputeHash([Text.Encoding]::UTF8.GetBytes($Caminho.ToLowerInvariant()))
    } finally { $sha.Dispose() }
    '{0}-{1}' -f $script:Subchave, (($hash[0..7] | ForEach-Object { $_.ToString('x2') }) -join '')
}

function Get-SubchaveDoScript {
    <# Subchaves criadas por este script sob a chave de um nome (inclui a da 1ª versão, sem hash). #>
    [CmdletBinding()]
    param([Parameter(Mandatory)][string]$Base)
    if (-not (Test-Path -LiteralPath $Base)) { return }
    Get-ChildItem -LiteralPath $Base | Where-Object {
        $_.PSChildName -eq $script:Subchave -or $_.PSChildName -like "$($script:Subchave)-*"
    }
}

function Remove-RegraPorCaminho {
    <# Remove as subchaves deste script; a chave do nome some se ficar vazia. #>
    [CmdletBinding(SupportsShouldProcess)]
    param(
        [Parameter(Mandatory)][string]$Ifeo,
        [Parameter(Mandatory)][string[]]$Nome
    )
    foreach ($n in $Nome) {
        $base = Join-Path $Ifeo $n
        foreach ($k in @(Get-SubchaveDoScript -Base $base)) {
            if ($PSCmdlet.ShouldProcess($k.PSPath, 'remover regra por caminho')) {
                Remove-Item -LiteralPath $k.PSPath -Recurse
            }
        }
        Remove-ChaveVazia -Chave $base
    }
}

function Get-ExecutavelSemRegra {
    <# Executáveis sem a própria regra por caminho (deve voltar vazio depois de Set-RegraPorCaminho). #>
    [CmdletBinding()]
    param(
        [Parameter(Mandatory)][string]$Ifeo,
        [Parameter(Mandatory)][IO.FileInfo[]]$Executavel
    )
    foreach ($e in $Executavel) {
        $k = Join-Path (Join-Path $Ifeo $e.Name) (Get-SubchaveDoCaminho -Caminho $e.FullName)
        $ok = (Test-Path -LiteralPath $k) -and (Get-ItemProperty -LiteralPath $k).FilterFullPath -eq $e.FullName
        if (-not $ok) { $e }
    }
}

function Set-RegraPorCaminho {
    <# Uma regra por executável, filtrada pelo caminho completo (UseFilter + FilterFullPath). #>
    [CmdletBinding(SupportsShouldProcess)]
    param(
        [Parameter(Mandatory)][string]$Ifeo,
        [Parameter(Mandatory)][IO.FileInfo[]]$Executavel,
        [Parameter(Mandatory)][byte[]]$MitigationOptions
    )
    foreach ($e in $Executavel) {
        $base = Join-Path $Ifeo $e.Name
        $filtro = Join-Path $base (Get-SubchaveDoCaminho -Caminho $e.FullName)
        if (-not $PSCmdlet.ShouldProcess($e.FullName, 'criar regra por caminho')) { continue }
        New-ChaveRegistro -Chave $filtro
        New-ItemProperty -LiteralPath $base -Name UseFilter -PropertyType DWord -Value 1 -Force | Out-Null
        New-ItemProperty -LiteralPath $filtro -Name FilterFullPath -PropertyType String -Value $e.FullName -Force | Out-Null
        New-ItemProperty -LiteralPath $filtro -Name MitigationOptions -PropertyType Binary -Value $MitigationOptions -Force | Out-Null
    }
}

function Get-RegraPorNomeColidente {
    <#
      Nomes que têm regra POR NOME e também existem em alguma das pastas do sistema dadas: devem
      voltar vazios, senão um programa do Windows perdeu proteção.
    #>
    [CmdletBinding()]
    [OutputType([string[]])]
    param(
        [Parameter(Mandatory)][string]$Ifeo,
        [Parameter(Mandatory)][string[]]$Nome,
        [Parameter(Mandatory)][string[]]$PastaSistema
    )
    $achados = foreach ($n in $Nome) {
        $k = Join-Path $Ifeo $n
        if (-not (Test-Path -LiteralPath $k)) { continue }
        $props = Get-ItemProperty -LiteralPath $k
        if ($null -eq $props.PSObject.Properties['MitigationOptions']) { continue }
        foreach ($d in $PastaSistema) {
            $alvo = Join-Path $d $n
            if (Test-Path -LiteralPath $alvo -PathType Leaf) { $alvo }
        }
    }
    @($achados)
}

Export-ModuleMember -Function New-ChaveRegistro, Get-SubchaveDoCaminho, Get-ExecutavelSemRegra, Get-ExecutavelMsys2, Get-NomeProtegido, Remove-RegraPorNome,
    Remove-RegraPorCaminho, Set-RegraPorCaminho, Get-RegraPorNomeColidente, Remove-ChaveVazia
