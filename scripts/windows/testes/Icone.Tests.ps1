BeforeAll {
    Import-Module (Join-Path $PSScriptRoot '..\Icone.psm1') -Force
}

Describe 'ConvertTo-DibIcone' {
    It 'grava cabeçalho, linhas de baixo para cima e máscara zerada' {
        # 2x2: linha de cima azul opaco, linha de baixo vermelho meio transparente.
        $bgra = [byte[]](255, 0, 0, 255, 255, 0, 0, 255, 0, 0, 255, 128, 0, 0, 255, 128)
        $dib = ConvertTo-DibIcone -Largura 2 -Altura 2 -Bgra $bgra
        $r = New-Object IO.BinaryReader(New-Object IO.MemoryStream(, $dib))
        $r.ReadUInt32() | Should -Be 40
        $r.ReadInt32() | Should -Be 2
        $r.ReadInt32() | Should -Be 4          # altura dobrada (cor + máscara)
        $r.ReadUInt16() | Should -Be 1
        $r.ReadUInt16() | Should -Be 32
        $null = $r.ReadBytes(24)
        $r.ReadBytes(8) | Should -Be ([byte[]](0, 0, 255, 128, 0, 0, 255, 128))   # baixo primeiro
        $r.ReadBytes(8) | Should -Be ([byte[]](255, 0, 0, 255, 255, 0, 0, 255))
        $r.ReadBytes(8) | Should -Be ([byte[]](0, 0, 0, 0, 0, 0, 0, 0))           # 2 linhas x 4
        $dib.Length | Should -Be (40 + 16 + 8)
    }

    It 'recusa pixels que não batem com o tamanho' {
        { ConvertTo-DibIcone -Largura 2 -Altura 2 -Bgra ([byte[]](1, 2, 3)) } |
            Should -Throw '*não batem*'
        { ConvertTo-DibIcone -Largura 300 -Altura 2 -Bgra ([byte[]](1)) } |
            Should -Throw '*tamanho inválido*'
    }
}

Describe 'ConvertTo-Ico' {
    It 'monta cabeçalho, entradas e dados na ordem certa' {
        $a = [byte[]](1..12)
        $b = [byte[]](1..20)
        $ico = ConvertTo-Ico -Imagens @(
            [pscustomobject]@{ Lado = 16; Dados = $a },
            [pscustomobject]@{ Lado = 256; Dados = $b })
        $r = New-Object IO.BinaryReader(New-Object IO.MemoryStream(, $ico))
        $r.ReadUInt16() | Should -Be 0
        $r.ReadUInt16() | Should -Be 1
        $r.ReadUInt16() | Should -Be 2
        $r.ReadByte() | Should -Be 16; $r.ReadByte() | Should -Be 16
        $null = $r.ReadBytes(2); $r.ReadUInt16() | Should -Be 1; $r.ReadUInt16() | Should -Be 32
        $r.ReadUInt32() | Should -Be $a.Length; $r.ReadUInt32() | Should -Be (6 + 32)
        $r.ReadByte() | Should -Be 0; $r.ReadByte() | Should -Be 0     # 256 vira 0
        $null = $r.ReadBytes(6)
        $r.ReadUInt32() | Should -Be $b.Length; $r.ReadUInt32() | Should -Be (6 + 32 + $a.Length)
        $ico.Length | Should -Be (6 + 32 + $a.Length + $b.Length)
    }

    It 'recusa lado fora de 1..256' {
        { ConvertTo-Ico -Imagens @([pscustomobject]@{ Lado = 512; Dados = [byte[]](1..9) }) } |
            Should -Throw '*lado inválido*'
    }
}
