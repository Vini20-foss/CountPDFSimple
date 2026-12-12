# Privacidade e telemetria local

O CountPDFSimple **não usa rede**. Para permitir avaliar o uso real, ele mantém um registro
**local** de eventos ("modo sombra"): ações, contagens e tempos.

```bash
cat ~/.local/state/CountPDFSimple/telemetria.jsonl
```

| Registra | Nunca registra |
|---|---|
| nome base do arquivo (sem a pasta) | o caminho completo |
| tamanho, número de páginas | bytes do PDF |
| durações (abrir, renderizar, buscar) | texto selecionado ou copiado |
| códigos de erro | o termo de busca |

- O arquivo é criado com permissão `0600`, numa pasta `0700`, uma linha JSON por evento.
- Acima de cerca de 2 MiB ele é rotacionado.
- Nada é enviado a lugar nenhum.

## Desligar

```bash
CPS_TELEMETRIA=0 cps documento.pdf
```

Com `CPS_TELEMETRIA=0`, nenhum arquivo é criado. Para desligar de vez, exporte a variável no
perfil da sua sessão.
