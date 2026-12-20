# Como contribuir

Obrigado pelo interesse. Este projeto tem uma promessa central: **o código que interpreta o PDF
fica isolado e não pode fazer nada além de desenhar**. Toda contribuição é avaliada primeiro por
esse critério.

## Antes de começar

- **Falha de segurança?** Não abra issue pública: siga o [`SECURITY.md`](SECURITY.md).
- **Bug ou ideia?** Abra uma issue usando um dos modelos.
- **Mudança grande** (nova camada de confinamento, mudança de protocolo, nova dependência)? Abra
  uma issue para discutir antes de escrever o código.

Leia também a [Arquitetura](docs/manual/src/desenvolvimento/arquitetura.md) e o
[Modelo de segurança](docs/manual/src/seguranca/modelo.md).

## Ambiente

```bash
# Debian 13 / Ubuntu 24.04+
sudo apt install build-essential pkg-config libgtk-4-dev libadwaita-1-dev \
    libpoppler-glib-dev libcairo2-dev librsvg2-bin desktop-file-utils
rustup toolchain install 1.99 -c clippy,rustfmt
cargo install --locked cargo-audit cargo-deny
```

Detalhes e o equivalente para Arch em
[Compilar e testar](docs/manual/src/desenvolvimento/compilar-e-testar.md).

## Portões de qualidade

Todo commit precisa passar em:

```bash
make check      # fmt, clippy -D warnings, test, audit, deny, no-poppler
```

O CI roda os mesmos portões em Ubuntu (x86_64 e aarch64), Debian 13 e Arch, mais as sondas de fuga
e a comparação de bitmap confinado x livre.

## Regras não negociáveis

1. **Nunca afrouxe o confinamento para um teste passar**: allowlist do seccomp, regras do
   Landlock e falha fechada ficam como estão. Teste de confinamento que falha é **achado**: investigue a causa e
   registre-o nos limites conhecidos de [`docs/seguranca.md`](docs/seguranca.md) e em
   [`docs/revisao-por-ia.md`](docs/revisao-por-ia.md).
2. **Ao mexer na allowlist do seccomp**, compare o bitmap renderizado sob confinamento antes e
   depois, na mesma máquina (`cargo test -p render --test comparacao`). "Não travou" não basta.
3. **Sem `continue-on-error` nem `|| true`** em testes de segurança, no CI ou em scripts.
4. **O `cps` não pode linkar poppler** (`make no-poppler`).
5. **A interface trata o renderizador como hostil**: qualquer dado novo vindo dele precisa de
   validação na interface (tamanho, tipo, limites) e de teste.
6. **Nova dependência** precisa passar no `cargo deny` e ser justificada no pull request.

## Commits

- **Uma mudança coerente por commit**, com mensagem que explica **o porquê**, não só o quê.
- Mensagens em português, com o assunto no formato `área: descrição curta` (por exemplo,
  `render: teste compara bitmap confinado com o sem confinamento`). Áreas usadas: `gui`, `render`,
  `confinamento`, `protocolo`, `transporte`, `telemetria`, `ci`, `docs`.
- Se a mudança corrige um limite conhecido, diga qual na mensagem, em palavras.

## Documentação

Atualize no mesmo pull request:

| Se você mudou… | Atualize |
|---|---|
| comportamento visível ao usuário | o capítulo correspondente do [manual](docs/manual/src/SUMMARY.md) e o [`CHANGELOG.md`](CHANGELOG.md) |
| confinamento, protocolo ou limites | [Arquitetura](docs/manual/src/desenvolvimento/arquitetura.md) e [Modelo de segurança](docs/manual/src/seguranca/modelo.md) |
| um risco ou limite conhecido | [`docs/seguranca.md`](docs/seguranca.md) (seção 4) e [`docs/revisao-por-ia.md`](docs/revisao-por-ia.md) (seção 6) |
| a interface (aparência) | as capturas, com `scripts/capturas.sh` |

Para conferir o manual localmente:

```bash
mdbook build docs/manual && python3 scripts/verificar_links_manual.py
```

## Pull requests

1. Crie um branch a partir do `main`.
2. Rode `make check`.
3. Preencha o modelo de pull request, incluindo como testou.
4. Espere o CI. Toda falha precisa ser resolvida ou explicada; teste de segurança nunca é
   relaxado para ficar verde.

Ao contribuir, você concorda em licenciar sua contribuição sob a
[GPL-3.0-or-later](LICENSE) e em seguir o [Código de Conduta](CODE_OF_CONDUCT.md).
