## O que muda e por quê

<!-- Descreva a mudança e a motivação. Cite issues, riscos (R-NN) ou padrões (EP-CPS-NN). -->

## Como foi testado

<!-- Comandos rodados, distribuição e kernel. Para mudanças visuais, anexe capturas. -->

## Checklist

- [ ] `make check` passa (fmt, clippy, test, audit, deny, no-poppler)
- [ ] O confinamento **não** foi afrouxado (allowlist do seccomp, regras do Landlock, falha fechada)
- [ ] Mudanças na allowlist do seccomp: bitmap comparado antes e depois (`cargo test -p render --test comparacao`)
- [ ] Dados novos vindos do renderizador são validados na interface e têm teste
- [ ] Manual e `CHANGELOG.md` atualizados, se o comportamento visível mudou
- [ ] Um assunto coerente por commit, com o porquê na mensagem
