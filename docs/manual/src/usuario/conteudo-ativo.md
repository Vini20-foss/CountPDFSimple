# Conteúdo ativo

PDFs podem carregar mais do que páginas: scripts, arquivos anexos, formulários, mídia. O
CountPDFSimple **mostra as páginas e não executa nada**.

| Conteúdo | O que o leitor faz |
|---|---|
| JavaScript | não executa (não existe motor de JavaScript no programa); mostra um aviso |
| arquivos anexos | não abre nem extrai; mostra um aviso com a quantidade |
| ações de abrir programa ou outro arquivo (`Launch`, `GoToR`) | ignoradas: não há caminho no código que as execute |
| envio de formulário (`SubmitForm`) | ignorado; o formulário aparece só como imagem |
| mídia, 3D, Flash | não reproduzidos |
| links | ainda não são seguidos nesta versão |

O aviso serve para **informar**, não para proteger: mesmo que a detecção falhe, nada é executado.

## Limitação conhecida: Ubuntu 24.04

Com o poppler 24.02 (Ubuntu 24.04), JavaScript colocado na **ação de abertura** do documento
(`/OpenAction`) não é detectado, e o aviso não aparece nesse caso. O script continua sem ser
executado. Com poppler 25.03 ou mais novo (Debian 13, Arch) o aviso aparece. Detalhes no radar do
projeto (R-36).

Quando os links forem implementados, só serão seguidos links internos e `http(s)`/`mailto`, depois
de uma confirmação que mostra o endereço completo. Mais detalhes em
[Vetores de ataque em PDF](../seguranca/vetores.md).
