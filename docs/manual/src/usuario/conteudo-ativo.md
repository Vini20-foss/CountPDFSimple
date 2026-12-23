# Conteúdo ativo

PDFs podem carregar mais do que páginas: scripts, arquivos anexos, formulários, mídia. O
CountPDFSimple **mostra as páginas e não executa nada**.

| Conteúdo | O que o leitor faz |
|---|---|
| JavaScript | não executa (não existe motor de JavaScript no programa); mostra um aviso |
| arquivos anexos (na lista do documento ou presos a anotações) | não abre, não extrai e não salva; mostra um aviso |
| ações de abrir programa ou outro arquivo (`Launch`, `GoToR`) | ignoradas: não há caminho no código que as execute |
| envio de formulário (`SubmitForm`) | ignorado; o formulário aparece só como imagem |
| vídeo, áudio, 3D, Flash | não reproduzidos; mostra um aviso |
| links | ainda não são seguidos nesta versão |

O aviso serve para **informar**, não para proteger: mesmo que a detecção falhe, nada é executado.

A faixa diz, com educação, que por segurança o recurso não está disponível no momento. O botão
**Saiba mais** explica o motivo: anexos podem esconder programas (.exe, .cmd, .vbs, .ps1)
com nome de documento, e vídeos embutidos são um caminho conhecido para explorar tocadores de
mídia. Se você não tem certeza da origem do arquivo, não o abra em outros programas para "ver o
anexo": é exatamente o que um PDF malicioso espera que aconteça.

## Como o JavaScript é detectado

O renderizador confere o documento de duas formas: pela biblioteca poppler e por um detector
próprio, que procura as marcas de JavaScript também nos trechos comprimidos e com nomes
disfarçados. Por isso o aviso aparece da mesma forma em qualquer distribuição, inclusive no Ubuntu
24.04. O detector erra para o lado do aviso: em casos raros pode avisar sem haver script de fato.
Um desses casos é intencional. Se o arquivo exigir trabalho demais para ser analisado, por exemplo
milhões de trechos comprimidos ou dados que descomprimem para dezenas de megabytes, a análise para
no limite e o documento é tratado como se tivesse script. Sem isso, um arquivo hostil poderia
esgotar o limite com lixo e esconder o script depois dele. O aviso não bloqueia a leitura: o
documento abre normalmente.

Quando os links forem implementados, só serão seguidos links internos e `http(s)`/`mailto`, depois
de uma confirmação que mostra o endereço completo. Mais detalhes em
[Vetores de ataque em PDF](../seguranca/vetores.md).
