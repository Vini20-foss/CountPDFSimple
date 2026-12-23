# Documentação

| Documento | Para quem |
|---|---|
| [Manual](manual/src/SUMMARY.md) | quem vai usar, instalar, empacotar ou contribuir: guia do usuário, segurança, arquitetura, referência |
| [Segurança](seguranca.md) | quem quer entender, em linguagem simples, como o leitor protege o usuário e o que ainda é limite |
| [Guia de revisão (para IAs e revisores)](revisao-por-ia.md) | quem quer avaliar o projeto sem ler todo o código: invariantes, onde conferir, pontos frágeis e dados sensíveis |

O histórico detalhado do desenvolvimento (planos, diários e relatórios de cada etapa) não fica
mais nesta pasta; continua disponível no histórico do Git.

## Ler o manual

Direto no GitHub, a partir do [sumário](manual/src/SUMMARY.md), ou como site local:

```bash
cargo install --locked mdbook
mdbook serve docs/manual --open        # http://localhost:3000
make manual                            # compila e confere os links
```

## Convenções

- Português do Brasil, frases curtas, termos técnicos em `código` na primeira menção.
- Afirmações sobre segurança dizem como foram verificadas e não prometem mais do que isso.
- Capturas de tela vêm do leitor real (`scripts/capturas.sh`), nunca de montagem.
