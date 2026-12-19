#Requires -Modules @{ ModuleName = 'Pester'; ModuleVersion = '5.0' }
# Testes do módulo AslrMsys2 numa chave de teste em HKCU e numa pasta temporária: sem
# administrador e sem tocar a Proteção contra Explorações real.
#   Invoke-Pester scripts\windows\testes

BeforeAll {
    Import-Module (Join-Path $PSScriptRoot '..\AslrMsys2.psm1') -Force

    function Initialize-Bancada {
        $raiz = Join-Path ([IO.Path]::GetTempPath()) ("cps-aslr-" + [guid]::NewGuid())
        $usr = Join-Path $raiz 'usr'
        $bin = Join-Path $usr 'bin'
        $sistema = Join-Path $raiz 'System32'
        New-Item -ItemType Directory -Path $bin, (Join-Path $usr 'lib\x'), (Join-Path $usr 'lib\gettext'), $sistema -Force | Out-Null
        # "[.exe" existe de verdade no MSYS2 e quebrava a primeira versão (curinga).
        foreach ($n in '[.exe', 'bash.exe', 'tar.exe', 'nome com espaço.exe', 'hostname.exe') {
            [IO.File]::WriteAllBytes((Join-Path $bin $n), [byte[]](0x4D, 0x5A))
        }
        [IO.File]::WriteAllBytes((Join-Path $usr 'lib\x\gpg-agent.exe'), [byte[]](0x4D, 0x5A))
        # Mesmo nome em duas pastas, como usr\bin\hostname.exe e usr\lib\gettext\hostname.exe no MSYS2.
        [IO.File]::WriteAllBytes((Join-Path $usr 'lib\gettext\hostname.exe'), [byte[]](0x4D, 0x5A))
        [IO.File]::WriteAllBytes((Join-Path $sistema 'tar.exe'), [byte[]](0x4D, 0x5A))
        $ifeo = "HKCU:\Software\CountPDFSimple-Teste\$([guid]::NewGuid())\IFEO"
        New-Item -Path $ifeo -Force | Out-Null
        [pscustomobject]@{ Raiz = $raiz; Usr = $usr; Sistema = $sistema; Ifeo = $ifeo }
    }

    $script:Bytes = [byte[]](0, 6, 2, 0, 0, 0, 0, 0)
}

AfterAll {
    Remove-Item -LiteralPath 'HKCU:\Software\CountPDFSimple-Teste' -Recurse -ErrorAction SilentlyContinue
}

Describe 'Get-ExecutavelMsys2' {
    BeforeEach { $b = Initialize-Bancada }
    AfterEach { Remove-Item -LiteralPath $b.Raiz -Recurse -Force }

    It 'acha executáveis com "[" e espaço no nome, em subpastas' {
        $nomes = Get-ExecutavelMsys2 -Usr $b.Usr | Select-Object -ExpandProperty Name
        $nomes | Should -Contain '[.exe'
        $nomes | Should -Contain 'nome com espaço.exe'
        $nomes | Should -Contain 'gpg-agent.exe'
        $nomes.Count | Should -Be 7
    }

    It 'recusa pasta inexistente' {
        { Get-ExecutavelMsys2 -Usr (Join-Path $b.Raiz 'nada') } | Should -Throw
    }
}

Describe 'Set-RegraPorCaminho' {
    BeforeEach { $b = Initialize-Bancada; $exes = @(Get-ExecutavelMsys2 -Usr $b.Usr) }
    AfterEach { Remove-Item -LiteralPath $b.Raiz -Recurse -Force }

    It 'grava regra filtrada por caminho completo, nunca por nome' {
        Set-RegraPorCaminho -Ifeo $b.Ifeo -Executavel $exes -MitigationOptions $script:Bytes
        foreach ($e in $exes) {
            $base = Join-Path $b.Ifeo $e.Name
            (Get-ItemProperty -LiteralPath $base).UseFilter | Should -Be 1
            (Get-ItemProperty -LiteralPath $base).PSObject.Properties['MitigationOptions'] | Should -BeNullOrEmpty
            $filtro = Get-ItemProperty -LiteralPath (Join-Path $base (Get-SubchaveDoCaminho -Caminho $e.FullName))
            $filtro.FilterFullPath | Should -BeExactly $e.FullName
            $filtro.MitigationOptions | Should -Be $script:Bytes
        }
    }

    It 'executáveis com o mesmo nome em pastas diferentes têm cada um a sua regra' {
        Set-RegraPorCaminho -Ifeo $b.Ifeo -Executavel $exes -MitigationOptions $script:Bytes
        $caminhos = Get-ChildItem -LiteralPath (Join-Path $b.Ifeo 'hostname.exe') |
            ForEach-Object { (Get-ItemProperty -LiteralPath $_.PSPath).FilterFullPath }
        $caminhos.Count | Should -Be 2
        $caminhos | Should -Contain (Join-Path $b.Usr 'bin\hostname.exe')
        $caminhos | Should -Contain (Join-Path $b.Usr 'lib\gettext\hostname.exe')
        Get-ExecutavelSemRegra -Ifeo $b.Ifeo -Executavel $exes | Should -BeNullOrEmpty
    }

    It 'sem regras, todos aparecem como sem regra' {
        @(Get-ExecutavelSemRegra -Ifeo $b.Ifeo -Executavel $exes).Count | Should -Be $exes.Count
    }

    It 'desfazer também remove a subchave sem hash da versão anterior' {
        New-ChaveRegistro -Chave (Join-Path $b.Ifeo 'hostname.exe\CountPDFSimple-msys2')
        Set-RegraPorCaminho -Ifeo $b.Ifeo -Executavel $exes -MitigationOptions $script:Bytes
        Remove-RegraPorCaminho -Ifeo $b.Ifeo -Nome $exes.Name
        Get-ChildItem -LiteralPath $b.Ifeo | Should -BeNullOrEmpty
    }

    It 'é idempotente' {
        Set-RegraPorCaminho -Ifeo $b.Ifeo -Executavel $exes -MitigationOptions $script:Bytes
        Set-RegraPorCaminho -Ifeo $b.Ifeo -Executavel $exes -MitigationOptions $script:Bytes
        (Get-ChildItem -LiteralPath (Join-Path $b.Ifeo 'bash.exe')).Count | Should -Be 1
    }

    It 'não deixa nome colidente com o sistema' {
        Set-RegraPorCaminho -Ifeo $b.Ifeo -Executavel $exes -MitigationOptions $script:Bytes
        $nomes = $exes.Name
        Get-RegraPorNomeColidente -Ifeo $b.Ifeo -Nome $nomes -PastaSistema $b.Sistema | Should -BeNullOrEmpty
    }

    It 'WhatIf não grava nada' {
        Set-RegraPorCaminho -Ifeo $b.Ifeo -Executavel $exes -MitigationOptions $script:Bytes -WhatIf
        Get-ChildItem -LiteralPath $b.Ifeo | Should -BeNullOrEmpty
    }
}

Describe 'Remove-RegraPorNome (limpeza da 1ª versão)' {
    BeforeEach {
        $b = Initialize-Bancada
        # Estado deixado pela 1ª versão: regra por nome em tar.exe e [.exe.
        foreach ($n in 'tar.exe', '[.exe') {
            New-ChaveRegistro -Chave (Join-Path $b.Ifeo $n)
            New-ItemProperty -LiteralPath (Join-Path $b.Ifeo $n) -Name MitigationOptions -PropertyType Binary -Value $script:Bytes | Out-Null
        }
        # Regra do próprio usuário, anterior ao script, e um valor alheio (Debugger) que não pode sumir.
        New-ChaveRegistro -Chave (Join-Path $b.Ifeo 'bash.exe')
        New-ItemProperty -LiteralPath (Join-Path $b.Ifeo 'bash.exe') -Name MitigationOptions -PropertyType Binary -Value ([byte[]](1, 1)) | Out-Null
        New-ItemProperty -LiteralPath (Join-Path $b.Ifeo 'tar.exe') -Name Debugger -PropertyType String -Value 'x' | Out-Null
    }
    AfterEach { Remove-Item -LiteralPath $b.Raiz -Recurse -Force }

    It 'detecta a colisão antes da limpeza' {
        Get-RegraPorNomeColidente -Ifeo $b.Ifeo -Nome 'tar.exe', '[.exe' -PastaSistema $b.Sistema |
            Should -Be (Join-Path $b.Sistema 'tar.exe')
    }

    It 'limpa só valores de mitigação, preserva regras do usuário e valores alheios' {
        $n = Remove-RegraPorNome -Ifeo $b.Ifeo -Nome 'tar.exe', '[.exe', 'bash.exe' -Proteger 'bash.exe'
        $n | Should -Be 2
        (Get-ItemProperty -LiteralPath (Join-Path $b.Ifeo 'tar.exe')).PSObject.Properties['MitigationOptions'] | Should -BeNullOrEmpty
        (Get-ItemProperty -LiteralPath (Join-Path $b.Ifeo 'tar.exe')).Debugger | Should -Be 'x'
        (Get-ItemProperty -LiteralPath (Join-Path $b.Ifeo '[.exe')).PSObject.Properties['MitigationOptions'] | Should -BeNullOrEmpty
        (Get-ItemProperty -LiteralPath (Join-Path $b.Ifeo 'bash.exe')).MitigationOptions | Should -Be ([byte[]](1, 1))
        Get-RegraPorNomeColidente -Ifeo $b.Ifeo -Nome 'tar.exe', '[.exe' -PastaSistema $b.Sistema | Should -BeNullOrEmpty
    }
}

Describe 'Remove-RegraPorCaminho (desfazer)' {
    BeforeEach { $b = Initialize-Bancada; $exes = @(Get-ExecutavelMsys2 -Usr $b.Usr) }
    AfterEach { Remove-Item -LiteralPath $b.Raiz -Recurse -Force }

    It 'remove tudo o que criou e nada mais' {
        New-ChaveRegistro -Chave (Join-Path $b.Ifeo 'tar.exe')
        New-ItemProperty -LiteralPath (Join-Path $b.Ifeo 'tar.exe') -Name Debugger -PropertyType String -Value 'x' | Out-Null
        Set-RegraPorCaminho -Ifeo $b.Ifeo -Executavel $exes -MitigationOptions $script:Bytes
        Remove-RegraPorCaminho -Ifeo $b.Ifeo -Nome $exes.Name
        @(Get-ChildItem -LiteralPath $b.Ifeo).PSChildName | Should -Be 'tar.exe'
        (Get-ItemProperty -LiteralPath (Join-Path $b.Ifeo 'tar.exe')).Debugger | Should -Be 'x'
    }
}

Describe 'Get-NomeProtegido' {
    It 'lê os nomes do backup XML da Proteção contra Explorações' {
        $f = Join-Path ([IO.Path]::GetTempPath()) ("cps-bkp-" + [guid]::NewGuid() + '.xml')
        '<?xml version="1.0"?><MitigationPolicy><AppConfig Executable="a.exe"/><AppConfig Executable="[.exe"/></MitigationPolicy>' |
            Set-Content -LiteralPath $f -Encoding UTF8
        try { Get-NomeProtegido -BackupOriginal $f | Should -Be @('a.exe', '[.exe') }
        finally { Remove-Item -LiteralPath $f }
    }

    It 'sem backup, nada protegido' {
        @(Get-NomeProtegido).Count | Should -Be 0
    }
}

Describe 'Qualidade dos scripts' {
    It 'PSScriptAnalyzer sem avisos nem erros' -Skip:(-not (Get-Module -ListAvailable PSScriptAnalyzer)) {
        $alvos = Get-ChildItem -LiteralPath (Join-Path $PSScriptRoot '..') -Recurse -File | Where-Object { $_.Extension -in '.ps1', '.psm1' }
        # Nos *.Tests.ps1, variáveis do BeforeEach usadas nos It parecem 'não usadas' (falso positivo do Pester).
        $achados = $alvos | ForEach-Object {
            $excluir = if ($_.Name -like '*.Tests.ps1') { @('PSUseDeclaredVarsMoreThanAssignments') } else { @('-nenhuma-') }
            Invoke-ScriptAnalyzer -Path $_.FullName -Severity Warning, Error -ExcludeRule $excluir
        } |
            # Só os dois scripts interativos antigos (saída colorida para quem está olhando) podem
            # usar Write-Host; qualquer outro script que o use reprova.
            Where-Object { -not ($_.RuleName -eq 'PSAvoidUsingWriteHost' -and $_.ScriptName -in 'captura.ps1', 'verificar-vm.ps1') }
        $achados | ForEach-Object { "$($_.ScriptName):$($_.Line) $($_.RuleName) $($_.Message)" } | Should -BeNullOrEmpty
    }

    It 'arquivos .ps1/.psm1 em UTF-8 com BOM (o PowerShell 5.1 lê sem BOM como ANSI)' {
        $alvos = Get-ChildItem -LiteralPath (Join-Path $PSScriptRoot '..') -Recurse -File | Where-Object { $_.Extension -in '.ps1', '.psm1' }
        foreach ($a in $alvos) {
            $ini = [IO.File]::ReadAllBytes($a.FullName)[0..2]
            ($ini -join ',') | Should -Be '239,187,191' -Because $a.Name
        }
    }
}
