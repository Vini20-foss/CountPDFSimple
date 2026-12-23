# Primeiros passos

## Abrir um documento

![Tela inicial, sem documento aberto](../imagens/windows/inicio.png)

Há várias formas:

1. pelo botão **Abrir PDF** da tela inicial ou **Abrir** no topo da janela;
2. com `Ctrl+O`;
3. no Explorador de Arquivos, botão direito num PDF → **Abrir com → CountPDFSimple** (ou duplo
   clique, se ele for o seu leitor padrão);
4. pela linha de comando: `cps documento.pdf`.

No Linux, com o CountPDFSimple como leitor padrão, `xdg-open documento.pdf` também funciona.

A aplicação é de **instância única**: abrir de novo apenas traz a janela existente para a frente.
Arrastar e soltar arquivos ainda não é suportado.

## A janela

![Janela do leitor com a página aberta](../imagens/windows/leitor.png)

| Área | Conteúdo |
|---|---|
| barra superior, esquerda | painel lateral, **Abrir**, copiar, modo mão |
| barra superior, centro | nome do arquivo, campo de página |
| barra superior, direita | apresentar, imprimir, **Aparência**, menu ☰, ajuste à largura, zoom, página anterior/próxima |
| centro | as páginas, empilhadas numa única rolagem |
| rodapé | página atual / total e mensagens curtas |

## O que acontece ao abrir

1. A interface abre o arquivo e obtém um **descritor**.
2. Ela inicia um renderizador novo, que se confina **antes** de receber o documento.
3. O descritor é enviado ao renderizador, que responde com o número de páginas e com o que achou de
   conteúdo ativo (JavaScript, anexos).
4. As páginas chegam em ladrilhos, conforme aparecem na tela.

Fechar a janela encerra o renderizador. Se ele morrer no meio do uso, a interface avisa e a próxima
ação abre um renderizador novo.

### PDFs com senha

Se o documento exige senha para abrir, aparece o diálogo **Documento protegido**. Digite a senha e
pressione Enter (o ícone de olho mostra o que foi digitado). Senha errada: o diálogo volta, até
cinco vezes; **Cancelar** desiste. Documentos que têm só senha de **dono** (que restringe imprimir
ou copiar) abrem direto, sem pedir nada. Ao **Imprimir** ou **Apresentar** um documento protegido,
a senha é pedida de novo na hora; ela não fica guardada enquanto o documento está aberto.

A senha nunca é gravada em disco, não entra na telemetria nem no **Relatar problema**, e é apagada
da memória assim que deixa de ser necessária. Detalhes em
[Segurança](https://github.com/Vini20-foss/CountPDFSimple/blob/main/docs/seguranca.md#210-senha-de-pdf).

## Doar

Na primeira vez que o leitor abre, uma janela pede: **Doe qualquer valor para nos ajudar**. Ela
aparece uma vez só; depois, a mesma doação fica em ☰ → **Sobre**, junto do nome, da versão e do
botão **Licença e créditos**.

A doação é por **Pix** (pagamento instantâneo do Brasil), sem valor fixo:

- aponte a câmera do app do seu banco para o QR Code; **ou**
- use **Copiar chave** e pague com a chave aleatória `964c1623-a8cf-42b2-b596-fbd99cf09ec9`; **ou**
- use **Copiar Pix copia e cola** e cole o código no app do banco.

O leitor não acessa a rede para isso: o QR Code é uma imagem dentro do próprio programa, e quem
faz o pagamento é o app do seu banco, que mostra o nome de quem recebe antes de você confirmar.
A chave é aleatória: o código não contém e-mail, telefone nem CPF.
