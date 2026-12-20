# Documentação

| Onde | O quê | Para quem |
|---|---|---|
| [`manual/`](manual/src/SUMMARY.md) | **Manual do CountPDFSimple** (mdBook): uso, instalação, empacotamento, segurança, desenvolvimento, referência | todos |
| [`opencode/`](opencode/) | registros de engenharia: [radar de riscos](opencode/radar.md), [padrões de erro](opencode/error_patterns.md), [relatório do CI](opencode/ci-relatorio.md), diário, dossiê de auditoria | quem desenvolve |
| [`analise-linux-0.1.0.md`](analise-linux-0.1.0.md) | importação da 0.1.0 Windows: o que funciona, o que falta e o que não se aplica no Linux | quem desenvolve |
| [`opencode/plano-voz-camada2.md`](opencode/plano-voz-camada2.md) | plano da voz própria no Linux (espeak-ng confinado, idiomas baixados à parte) | quem desenvolve |
| [`fase0/`](fase0/RELATORIO.md) | verificação experimental inicial e protótipos | quem desenvolve |
| [`plano.md`](plano.md) | plano original por fases | histórico |
| [`CI-HANDOFF.md`](CI-HANDOFF.md) | passagem para o CI e o empacotamento | histórico |

## Ler o manual

Direto no GitHub, a partir do [sumário](manual/src/SUMMARY.md), ou como site local:

```bash
cargo install --locked mdbook
mdbook serve docs/manual --open        # http://localhost:3000
mdbook build docs/manual               # gera target/manual/
python3 scripts/verificar_links_manual.py
```

## Convenções

- Texto em português do Brasil, frases curtas, termos técnicos em `código` na primeira menção.
- Cada fato verificável cita a origem: teste, relatório do CI, `R-NN` (radar) ou `EP-CPS-NN`
  (padrões de erro).
- Capturas de tela vêm do leitor real (`scripts/capturas.sh`), nunca de montagem.
