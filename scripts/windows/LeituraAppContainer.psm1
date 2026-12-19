<#
  Leitura+execução para "ALL RESTRICTED APPLICATION PACKAGES" (S-1-15-2-2) numa pasta,
  herdável, para o renderizador confinado carregar o próprio binário e as DLLs do GTK/poppler.

  O renderizador roda como AppContainer **menos privilegiado** (LPAC): não herda o que o Windows
  concede a "ALL APPLICATION PACKAGES" (S-1-15-2-1), só o que vai para S-1-15-2-2 ou para o SID
  do contêiner. Uma regra para S-1-15-2-2 serve aos dois tipos de AppContainer. Instalado, o
  programa fica em Program Files, que já concede isso; só a bancada (C:\msys64\ucrt64 e target\)
  precisa. Nunca concede escrita.

  Versões antigas deste script concediam a S-1-15-2-1; Grant e Revoke removem essa regra antiga
  (só se for exatamente a que o script dava).

  Usado por leitura-appcontainer.ps1 e testado por testes/LeituraAppContainer.Tests.ps1.
#>

Set-StrictMode -Version Latest

$script:Sid = New-Object Security.Principal.SecurityIdentifier 'S-1-15-2-2'
$script:SidAntigo = New-Object Security.Principal.SecurityIdentifier 'S-1-15-2-1'
$script:Direitos = [Security.AccessControl.FileSystemRights]::ReadAndExecute
$script:Heranca = [Security.AccessControl.InheritanceFlags]'ContainerInherit, ObjectInherit'

function Get-RegraExplicita([string]$Pasta, [Security.Principal.SecurityIdentifier]$Sid) {
    if (-not (Test-Path -LiteralPath $Pasta -PathType Container)) { throw "Pasta inexistente: $Pasta" }
    $acl = Get-Acl -LiteralPath $Pasta
    @($acl.GetAccessRules($true, $false, [Security.Principal.SecurityIdentifier]) |
        Where-Object { $_.IdentityReference -eq $Sid })
}

function Get-RegraDoScript([string]$Pasta, [Security.Principal.SecurityIdentifier]$Sid) {
    # Só a regra exata que este script concede (leitura+execução herdável, permitir).
    @(Get-RegraExplicita $Pasta $Sid | Where-Object {
            $_.AccessControlType -eq 'Allow' -and $_.InheritanceFlags -eq $script:Heranca -and
            ($_.FileSystemRights -band -bnot [Security.AccessControl.FileSystemRights]::Synchronize) -eq $script:Direitos
        })
}

function Get-RegraAppContainer {
    <# Regras EXPLÍCITAS (não herdadas) para S-1-15-2-2 na pasta. #>
    [CmdletBinding()]
    param([Parameter(Mandatory)][string]$Pasta)
    Get-RegraExplicita $Pasta $script:Sid
}

function Test-LeituraAppContainer {
    <# A pasta concede leitura+execução herdável a S-1-15-2-2, sem nenhum direito de escrita? #>
    [CmdletBinding()]
    [OutputType([bool])]
    param([Parameter(Mandatory)][string]$Pasta)
    $regras = Get-RegraAppContainer -Pasta $Pasta
    $escrita = [Security.AccessControl.FileSystemRights]'WriteData, AppendData, WriteExtendedAttributes, WriteAttributes, DeleteSubdirectoriesAndFiles, Delete, ChangePermissions, TakeOwnership'
    $ok = $regras | Where-Object {
        $_.AccessControlType -eq 'Allow' -and
        ($_.FileSystemRights -band $script:Direitos) -eq $script:Direitos -and
        ($_.InheritanceFlags -band $script:Heranca) -eq $script:Heranca
    }
    $algumaEscrita = $regras | Where-Object { $_.AccessControlType -eq 'Allow' -and ($_.FileSystemRights -band $escrita) }
    [bool]$ok -and -not $algumaEscrita
}

function Grant-LeituraAppContainer {
    <# Concede a S-1-15-2-2 e tira a regra antiga de S-1-15-2-1 (idempotente). $true se mudou. #>
    [CmdletBinding(SupportsShouldProcess)]
    [OutputType([bool])]
    param([Parameter(Mandatory)][string]$Pasta)
    $antigas = Get-RegraDoScript $Pasta $script:SidAntigo
    if ((Test-LeituraAppContainer -Pasta $Pasta) -and -not $antigas) { return $false }
    if (-not $PSCmdlet.ShouldProcess($Pasta, 'conceder leitura+execução a ALL RESTRICTED APPLICATION PACKAGES')) { return $false }
    $acl = Get-Acl -LiteralPath $Pasta
    if (-not (Test-LeituraAppContainer -Pasta $Pasta)) {
        $regra = New-Object Security.AccessControl.FileSystemAccessRule(
            $script:Sid, $script:Direitos, $script:Heranca,
            [Security.AccessControl.PropagationFlags]::None, [Security.AccessControl.AccessControlType]::Allow)
        $acl.AddAccessRule($regra)
    }
    foreach ($r in $antigas) { [void]$acl.RemoveAccessRuleSpecific($r) }
    Set-Acl -LiteralPath $Pasta -AclObject $acl
    $true
}

function Revoke-LeituraAppContainer {
    <# Remove só as regras exatas que este script concede (a atual e a antiga). #>
    [CmdletBinding(SupportsShouldProcess)]
    [OutputType([bool])]
    param([Parameter(Mandatory)][string]$Pasta)
    $regras = @(Get-RegraDoScript $Pasta $script:Sid) + @(Get-RegraDoScript $Pasta $script:SidAntigo)
    if (-not $regras) { return $false }
    if (-not $PSCmdlet.ShouldProcess($Pasta, 'remover leitura de ALL RESTRICTED APPLICATION PACKAGES')) { return $false }
    $acl = Get-Acl -LiteralPath $Pasta
    foreach ($r in $regras) { [void]$acl.RemoveAccessRuleSpecific($r) }
    Set-Acl -LiteralPath $Pasta -AclObject $acl
    $true
}

Export-ModuleMember -Function Get-RegraAppContainer, Test-LeituraAppContainer, Grant-LeituraAppContainer,
    Revoke-LeituraAppContainer
