# Solução de problemas

| Sintoma | Causa provável | O que fazer |
|---|---|---|
| "cps-render não encontrado" | o `cps` foi movido sem o renderizador | reinstale com `make install`; a mensagem lista onde ele procurou |
| `cps: command not found` | `~/.local/bin` fora do `PATH` | use `~/.local/bin/cps` ou o menu de aplicativos |
| a janela não abre | já existe uma janela aberta | a segunda chamada só traz a primeira para a frente |
| "documento recusado (código 1)" | PDF corrompido ou com senha | senhas ainda não são suportadas |
| "arquivo de N bytes excede o limite" | arquivo acima de 512 MiB | limite fixo desta versão |
| o renderizador não sobe (`confinamento: …` na saída de erro) | kernel sem Landlock ABI ≥ 4 ou sem seccomp | veja [Requisitos](../sistema/requisitos.md); o leitor não abre documentos sem confinamento, de propósito |
| área em branco durante o zoom | ladrilho ainda a caminho | aguarde ou role um pouco |
| `Ctrl+C` diz "sem seleção" | nada selecionado | arraste com o botão esquerdo sobre o texto (modo mão desligado) |
| a busca não destaca nada | termo acima de 256 bytes ou sem ocorrências | confira o resumo abaixo do campo de busca |
| aviso de JavaScript num PDF sem script | detecção conservadora: erra para o lado do aviso | o documento abre normalmente; veja [Conteúdo ativo](conteudo-ativo.md#como-o-javascript-é-detectado) |
| fonte da interface monoespaçada | configuração global do GTK (`gtk-font-name`) | não é do leitor |
| ícone não aparece no menu do KDE Plasma | o Plasma só relê pastas de ícones ao iniciar | saia e entre na sessão |

## Informações úteis para relatar um problema

```bash
uname -r
cat /sys/kernel/security/lsm
pkg-config --modversion gtk4 libadwaita-1 poppler-glib
```

E, se possível, as últimas linhas de `~/.local/state/CountPDFSimple/telemetria.jsonl`, que não
contêm conteúdo do documento.
