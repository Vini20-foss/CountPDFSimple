# Solução de problemas

| Sintoma | Causa provável | O que fazer |
|---|---|---|
| "cps-render não encontrado" | o `cps` foi movido sem o renderizador | reinstale com `make install`; a mensagem lista onde ele procurou |
| `cps: command not found` | `~/.local/bin` fora do `PATH` | use `~/.local/bin/cps` ou o menu de aplicativos |
| a primeira abertura depois de instalar ou atualizar demora alguns segundos | o Windows verifica os arquivos novos e prepara o renderizador isolado | é normal e acontece uma vez; veja [Instalação](instalacao.md#a-primeira-abertura-demora-alguns-segundos) |
| "o renderizador não respondeu em 60 s" na primeira abertura | computador muito ocupado durante essa preparação | abra o documento de novo |
| a janela não abre | já existe uma janela aberta | a segunda chamada só traz a primeira para a frente (Linux) |
| Windows: abrir um PDF com o leitor já aberto abre outra janela | a instância única do GTK depende do D-Bus, que o Windows não tem | é esperado; cada janela tem o próprio renderizador confinado |
| "documento recusado (código 1)" | PDF corrompido | tente outra cópia do arquivo |
| a janela some ou fica preta na captura ou no compartilhamento de tela (Windows) | o olho está mostrando a senha, e o leitor se esconde das capturas | feche o olho ou o pedido de senha |
| "Uma das proteções da senha não pôde ser ligada" (Windows) | o Windows ou outro programa recusou a proteção; a senha funciona, mas menos protegida | feche programas desconhecidos e tente de novo; se repetir, use **Relatar problema** |
| "senha incorreta" depois de várias tentativas | cinco senhas erradas seguidas | abra o documento de novo; confira maiúsculas e o teclado (o ícone de olho mostra o que foi digitado) |
| "arquivo de N bytes excede o limite" | arquivo acima de 512 MiB | limite fixo desta versão |
| o renderizador não sobe (`confinamento: …` na saída de erro) | kernel sem Landlock ABI ≥ 4 ou sem seccomp | veja [Requisitos](../sistema/requisitos.md); o leitor não abre documentos sem confinamento, de propósito |
| área em branco durante o zoom | ladrilho ainda a caminho | aguarde ou role um pouco |
| `Ctrl+C` diz "sem seleção" | nada selecionado | arraste com o botão esquerdo sobre o texto (modo mão desligado) |
| a busca não destaca nada | termo acima de 256 bytes ou sem ocorrências | confira o resumo abaixo do campo de busca |
| aviso de JavaScript num PDF sem script | detecção conservadora: erra para o lado do aviso | o documento abre normalmente; veja [Conteúdo ativo](conteudo-ativo.md#como-o-javascript-é-detectado) |
| fonte da interface monoespaçada | configuração global do GTK (`gtk-font-name`) | não é do leitor |
| ícone não aparece no menu do KDE Plasma | o Plasma só relê pastas de ícones ao iniciar | saia e entre na sessão |
| Linux: "nenhuma voz do sistema encontrada" ao ler em voz alta | speech-dispatcher ou voz não instalados, autospawn desligado ou `SPEECHD_ADDRESS` de rede | instale e teste com `spd-say`, veja [Ler em voz alta no Linux](selecao-e-busca.md#no-linux) |
| Linux: "leitura concluída" sem som | o speech-dispatcher roda, mas sem módulo de voz ou sem saída de áudio | `spd-say "teste"` deve soar; instale `speech-dispatcher-espeak-ng` (ou `espeak-ng` no Arch) |

## Relatar problema

Quando algo dá errado, aparece **Relatar problema** ao lado da mensagem de erro, no rodapé. O
mesmo item fica no menu, a qualquer hora. O leitor:

1. testa o próprio confinamento (sobe o renderizador isolado e espera ele se conferir);
2. monta um relatório com a versão, o sistema, o GTK e a libadwaita, o tema e a escala da tela,
   o resultado do teste, a última mensagem de erro e os últimos eventos da telemetria;
3. mostra o texto **exato** que vai sair, com os botões **Copiar texto** e **Abrir no GitHub**.

![Diálogo Relatar problema com o relatório que vai para o GitHub](../imagens/windows/relatar-problema.png)

"Abrir no GitHub" abre no navegador uma issue nova já preenchida; basta clicar em *Create*. O
leitor não envia nada sozinho e continua sem rede. É preciso ter conta no GitHub; sem ela, use
"Copiar texto" e mande o relatório por outro meio.

O relatório é público e nunca leva conteúdo, nome ou caminho do documento: caminhos, nome de
usuário e nome do computador viram `<caminho>`, `<usuário>` e `<computador>`, e todo texto
livre dos eventos vira `<omitido>`.

## Informações úteis para relatar um problema à mão

```bash
uname -r
cat /sys/kernel/security/lsm
pkg-config --modversion gtk4 libadwaita-1 poppler-glib
```

E, se possível, as últimas linhas de `~/.local/state/CountPDFSimple/telemetria.jsonl` (no Windows,
`%LOCALAPPDATA%\CountPDFSimple\telemetria.jsonl`), que não contêm conteúdo do documento.
