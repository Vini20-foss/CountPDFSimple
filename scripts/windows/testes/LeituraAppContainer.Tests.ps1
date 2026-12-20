#Requires -Modules @{ ModuleName = 'Pester'; ModuleVersion = '5.0' }
# Testes em pastas temporárias do próprio usuário (sem administrador).
#   Invoke-Pester scripts\windows\testes

BeforeAll {
    Import-Module (Join-Path $PSScriptRoot '..\LeituraAppContainer.psm1') -Force
    $script:Sid = New-Object Security.Principal.SecurityIdentifier 'S-1-15-2-2'
    $script:SidAntigo = New-Object Security.Principal.SecurityIdentifier 'S-1-15-2-1'

    function Add-RegraAntiga([string]$Caminho, [string]$Direitos = 'ReadAndExecute') {
        # A regra que versões antigas do script davam a ALL APPLICATION PACKAGES.
        $acl = Get-Acl -LiteralPath $Caminho
        $acl.AddAccessRule((New-Object Security.AccessControl.FileSystemAccessRule($script:SidAntigo, $Direitos, 'ContainerInherit, ObjectInherit', 'None', 'Allow')))
        Set-Acl -LiteralPath $Caminho -AclObject $acl
    }

    function Get-RegraAntiga([string]$Caminho) {
        @((Get-Acl -LiteralPath $Caminho).GetAccessRules($true, $false, [Security.Principal.SecurityIdentifier]) |
            Where-Object { $_.IdentityReference -eq $script:SidAntigo })
    }

    function Initialize-Pasta {
        $p = Join-Path ([IO.Path]::GetTempPath()) ("cps-acl-[x] " + [guid]::NewGuid())
        [IO.Directory]::CreateDirectory((Join-Path $p 'sub')) | Out-Null
        [IO.File]::WriteAllText((Join-Path $p 'sub\a.dll'), 'x')
        $p
    }

    function Get-RegraEfetiva([string]$Caminho) {
        @((Get-Acl -LiteralPath $Caminho).GetAccessRules($true, $true, [Security.Principal.SecurityIdentifier]) |
            Where-Object { $_.IdentityReference -eq $script:Sid })
    }
}

Describe 'Grant-LeituraAppContainer' {
    BeforeEach { $p = Initialize-Pasta }
    AfterEach { [IO.Directory]::Delete($p, $true) }

    It 'começa sem leitura (pasta com "[" e espaço no nome)' {
        Test-LeituraAppContainer -Pasta $p | Should -BeFalse
    }

    It 'concede leitura herdável, que chega aos arquivos já existentes' {
        Grant-LeituraAppContainer -Pasta $p | Should -BeTrue
        Test-LeituraAppContainer -Pasta $p | Should -BeTrue
        $herdada = Get-RegraEfetiva (Join-Path $p 'sub\a.dll')
        $herdada.Count | Should -BeGreaterThan 0
        $herdada[0].IsInherited | Should -BeTrue
    }

    It 'nunca concede escrita' {
        Grant-LeituraAppContainer -Pasta $p | Out-Null
        $escrita = [Security.AccessControl.FileSystemRights]'WriteData, AppendData, WriteExtendedAttributes, WriteAttributes, DeleteSubdirectoriesAndFiles, Delete, ChangePermissions, TakeOwnership'
        foreach ($c in $p, (Join-Path $p 'sub\a.dll')) {
            Get-RegraEfetiva $c | Where-Object { $_.FileSystemRights -band $escrita } | Should -BeNullOrEmpty
        }
    }

    It 'é idempotente' {
        Grant-LeituraAppContainer -Pasta $p | Should -BeTrue
        Grant-LeituraAppContainer -Pasta $p | Should -BeFalse
        (Get-RegraAppContainer -Pasta $p).Count | Should -Be 1
    }

    It 'WhatIf não muda nada' {
        Grant-LeituraAppContainer -Pasta $p -WhatIf | Should -BeFalse
        Test-LeituraAppContainer -Pasta $p | Should -BeFalse
    }

    It 'troca a regra antiga (S-1-15-2-1) pela nova (S-1-15-2-2)' {
        Add-RegraAntiga $p
        Grant-LeituraAppContainer -Pasta $p | Should -BeTrue
        Test-LeituraAppContainer -Pasta $p | Should -BeTrue
        Get-RegraAntiga $p | Should -BeNullOrEmpty
    }

    It 'já com a nova, ainda tira a antiga; depois, nada a fazer' {
        Grant-LeituraAppContainer -Pasta $p | Out-Null
        Add-RegraAntiga $p
        Grant-LeituraAppContainer -Pasta $p | Should -BeTrue
        Get-RegraAntiga $p | Should -BeNullOrEmpty
        Grant-LeituraAppContainer -Pasta $p | Should -BeFalse
    }

    It 'não mexe em regra de S-1-15-2-1 que não é a do script' {
        Add-RegraAntiga $p 'Read'
        Grant-LeituraAppContainer -Pasta $p | Out-Null
        (Get-RegraAntiga $p).Count | Should -Be 1
    }

    It 'leitura com escrita junto não conta como "só leitura"' {
        $acl = Get-Acl -LiteralPath $p
        $acl.AddAccessRule((New-Object Security.AccessControl.FileSystemAccessRule($script:Sid, 'Modify', 'ContainerInherit, ObjectInherit', 'None', 'Allow')))
        Set-Acl -LiteralPath $p -AclObject $acl
        Test-LeituraAppContainer -Pasta $p | Should -BeFalse
    }
}

Describe 'Revoke-LeituraAppContainer' {
    BeforeEach { $p = Initialize-Pasta }
    AfterEach { [IO.Directory]::Delete($p, $true) }

    It 'remove o que Grant concedeu, inclusive o herdado nos filhos' {
        Grant-LeituraAppContainer -Pasta $p | Out-Null
        Revoke-LeituraAppContainer -Pasta $p | Should -BeTrue
        Get-RegraAppContainer -Pasta $p | Should -BeNullOrEmpty
        Get-RegraEfetiva (Join-Path $p 'sub\a.dll') | Should -BeNullOrEmpty
    }

    It 'não toca regra diferente da que concede' {
        $acl = Get-Acl -LiteralPath $p
        $acl.AddAccessRule((New-Object Security.AccessControl.FileSystemAccessRule($script:Sid, 'Read', 'None', 'None', 'Allow')))
        Set-Acl -LiteralPath $p -AclObject $acl
        Revoke-LeituraAppContainer -Pasta $p | Should -BeFalse
        (Get-RegraAppContainer -Pasta $p).Count | Should -Be 1
    }

    It 'sem regra, nada a fazer' {
        Revoke-LeituraAppContainer -Pasta $p | Should -BeFalse
    }

    It 'desfazer também tira a regra antiga do script' {
        Add-RegraAntiga $p
        Revoke-LeituraAppContainer -Pasta $p | Should -BeTrue
        Get-RegraAntiga $p | Should -BeNullOrEmpty
    }
}

Describe 'leitura-appcontainer.ps1 executado como o usuário executa (powershell -File)' {
    BeforeAll {
        $script:Script = (Resolve-Path (Join-Path $PSScriptRoot '..\leitura-appcontainer.ps1')).Path
        $script:Projeto = (Resolve-Path (Join-Path $PSScriptRoot '..\..\..')).Path
        function Invoke-Script([string[]]$Argumentos) {
            $saida = & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $script:Script @Argumentos 2>&1
            [pscustomobject]@{ Codigo = $LASTEXITCODE; Saida = ($saida | Out-String) }
        }
    }
    BeforeEach { $p = Initialize-Pasta }
    AfterEach { [IO.Directory]::Delete($p, $true) }

    It 'sem -Pasta, resolve o padrão (msys64 e target do projeto) sem erro e sem mudar nada' {
        $r = Invoke-Script @('-Listar')
        $r.Codigo | Should -Be 0 -Because $r.Saida
        $r.Saida | Should -Match ([regex]::Escape('C:\msys64\ucrt64'))
        $r.Saida | Should -Match ([regex]::Escape((Join-Path $script:Projeto 'target')))
    }

    It 'concede e desfaz numa pasta dada' {
        $r = Invoke-Script @('-Pasta', $p)
        $r.Codigo | Should -Be 0 -Because $r.Saida
        $r.Saida | Should -Match 'leitura concedida'
        Test-LeituraAppContainer -Pasta $p | Should -BeTrue
        $r = Invoke-Script @('-Pasta', $p, '-Desfazer')
        $r.Codigo | Should -Be 0 -Because $r.Saida
        $r.Saida | Should -Match 'leitura removida'
        Test-LeituraAppContainer -Pasta $p | Should -BeFalse
    }
}

Describe 'Pasta inexistente' {
    It 'recusa' {
        { Test-LeituraAppContainer -Pasta (Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid())) } | Should -Throw
    }
}
