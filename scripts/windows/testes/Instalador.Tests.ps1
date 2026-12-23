BeforeAll {
    Import-Module (Join-Path $PSScriptRoot '..\Instalador.psm1') -Force
}

Describe 'Get-VersaoDoCargo' {
    It 'lê a versão do [workspace.package] e ignora a de outras seções' {
        $t = "[package]`nversion = `"9.9.9`"`n`n[workspace.package]`nedition = `"2024`"`nversion = `"0.1.0`"`n"
        Get-VersaoDoCargo -Texto $t | Should -Be '0.1.0'
    }
    It 'aceita sufixo de pré-lançamento e recusa versão malformada' {
        Get-VersaoDoCargo -Texto "[workspace.package]`r`nversion = `"1.2.3-rc.1`"" | Should -Be '1.2.3-rc.1'
        { Get-VersaoDoCargo -Texto "[workspace.package]`nversion = `"1.2; calc`"" } | Should -Throw
        { Get-VersaoDoCargo -Texto "[package]`nversion = `"1.0.0`"" } | Should -Throw
    }
}

Describe 'Format-LinhaDeHash' {
    It 'grava no formato do sha384sum, em minúsculas' {
        Format-LinhaDeHash -Hash 'ABC123' -Nome 'CountPDFSimple-0.1.0-instalador-x64.exe' |
            Should -Be 'abc123 *CountPDFSimple-0.1.0-instalador-x64.exe'
    }
    It 'recusa hash não hexadecimal e nome com caminho ou quebra de linha' {
        { Format-LinhaDeHash -Hash 'xyz' -Nome 'a.exe' } | Should -Throw '*hash inválido*'
        { Format-LinhaDeHash -Hash 'ab' -Nome 'pasta\a.exe' } | Should -Throw '*separador*'
        { Format-LinhaDeHash -Hash 'ab' -Nome "a.exe`nff *b.exe" } | Should -Throw '*separador*'
    }
}

Describe 'Find-Iscc' {
    It 'usa o informado, senão o primeiro candidato que existe' {
        $a = Join-Path $TestDrive 'a\ISCC.exe'; $b = Join-Path $TestDrive 'b\ISCC.exe'
        New-Item -ItemType File -Path $b -Force | Out-Null
        Find-Iscc -Candidatos @($a, $b) | Should -Be $b
        Find-Iscc -Informado $b | Should -Be $b
    }
    It 'falha com mensagem útil quando não acha' {
        { Find-Iscc -Candidatos @((Join-Path $TestDrive 'nada.exe')) } | Should -Throw '*winget install*'
        { Find-Iscc -Informado (Join-Path $TestDrive 'nada.exe') } | Should -Throw '*não encontrado*'
    }
}

Describe 'Compare-Manifesto' {
    BeforeAll {
        $p = Join-Path $TestDrive 'instalado [x]'
        New-Item -ItemType Directory -Path (Join-Path $p 'bin') -Force | Out-Null
        [IO.File]::WriteAllText((Join-Path $p 'bin\a.dll'), 'aaa')
        [IO.File]::WriteAllText((Join-Path $p 'LEIA.txt'), 'bbb')
        function Get-Hash384([string]$s) {
            $sha = [Security.Cryptography.SHA384]::Create()
            -join ($sha.ComputeHash([Text.Encoding]::UTF8.GetBytes($s)) | ForEach-Object { $_.ToString('x2') })
        }
        $script:ha = Get-Hash384 'aaa'; $script:hb = Get-Hash384 'bbb'
    }
    It 'pasta idêntica ao manifesto não tem diferenças' {
        Compare-Manifesto -Pasta $p -Linhas @("$ha  bin/a.dll", "$hb  LEIA.txt") | Should -BeNullOrEmpty
    }
    It 'acha arquivo alterado, faltando e sobrando' {
        $r = Compare-Manifesto -Pasta $p -Linhas @("$hb  bin/a.dll", "$hb  falta.dll")
        ($r | Where-Object Caminho -EQ 'bin\a.dll').Situacao | Should -Be 'alterado'
        ($r | Where-Object Caminho -EQ 'falta.dll').Situacao | Should -Be 'faltando'
        ($r | Where-Object Caminho -EQ 'LEIA.txt').Situacao | Should -Be 'sobrando'
    }
    It 'recusa manifesto malformado' {
        { Compare-Manifesto -Pasta $p -Linhas @('isso não é hash') } | Should -Throw '*inválida*'
    }
}
