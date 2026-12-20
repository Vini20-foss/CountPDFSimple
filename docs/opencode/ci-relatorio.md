<!-- @v:0.1 @h:cps1 @t:ci-relatorio @s:ativo @c:docs/opencode/ci-relatorio.md deps: docs/CI-HANDOFF.md, .github/workflows/ci.yml -->
# Relatório do CI — execução real (12/12/2026)

> **Nota de 19/12/2026:** este é um relatório histórico das execuções de 12/12. Depois dele o
> `R-36` foi fechado com o detector próprio de JavaScript (EP-CPS-24 do branch, que não deve ser
> confundido com o EP-CPS-62, o isolamento X11), o manifesto Flatpak foi adicionado e o branch Windows/voz
> evoluiu; ver `journal.md`, `radar.md` e `.github/workflows/`.

Workflow: `.github/workflows/ci.yml`. Runs de referência: 48914745529 (1º), 48915410516 (2º, com a
correção do teste de ARM), 48916171303 (3º, com o Flatpak completo e audit/deny). Ambiente registrado
por `scripts/ci-ambiente.sh` em cada job. Rust 1.99.1 em todos.

## Por job

| Job | Userland | Kernel | Landlock ABI | Seccomp externo | GTK / adw / poppler | Sondas | Comparação bitmap | Resultado |
|---|---|---|---|---|---|---|---|---|
| ubuntu-x86 | Ubuntu 24.04.5 | 7.0.0-1018-aws | 8 | não | 4.14.5 / 1.5.0 / 24.02.0 | 5/5 ok | igual (5718 px de texto) | vermelho: só EP-CPS-24 (JavaScript) |
| ubuntu-arm (aarch64) | Ubuntu 24.04.5 | 7.0.0-1020-azure | 8 | não | 4.14.5 / 1.5.0 / 24.02.0 | 5/5 ok | igual (5718) | vermelho: EP-CPS-24; EP-CPS-25 corrigido no 2º run |
| debian13 (container) | Debian 13 | 7.0.0-1018-aws | 8 | sim (Docker padrão) | 4.18.6 / 1.7.6 / 25.03.0 | 5/5 ok | igual (5718) | verde |
| arch (container) | Arch | 7.0.0-1018-aws | 8 | sim (Docker padrão) | 4.24.2 / 1.10.0 / 26.11.0 | 5/5 ok | igual (5718) | verde |
| flatpak (exploratório) | GNOME 51 runtime | 7.0.0-1020-azure | 8 | sim (Flatpak) + NoNewPrivs | 4.24.2 / 1.10.0 / 26.11.0* | 5/5 ok | igual (5713) | verde |
| audit + deny | — | — | — | — | — | — | — | verde |

\* o GNOME SDK 51 não traz poppler-glib; o job compila o poppler 26.11.0 dentro do SDK
(`sha256 41c32680160addf5a8dd7a830e4869c01e9f6bee1abb91e44fabd1ba9d7828fb`, registrado no log).

LSMs nos executores (VM): `lockdown,capability,landlock,yama,apparmor,bpf,ima,evm`. Nos containers e
no Flatpak o securityfs não está montado; a ABI é medida pela própria syscall.

Nos quatro jobs Linux: fmt, clippy, instalação com `PREFIX=/usr` (com `cps-render` em
`/usr/libexec/countpdfsimple` e esse caminho gravado no `cps`, tarefa 1), `desktop-file-validate` e
o portão no-poppler passaram.

## O que divergiu e por quê

1. **JavaScript em `/OpenAction` não detectado com poppler 24.02** (Ubuntu x86 e ARM) — EP-CPS-24,
   R-36. Reproduzido fora do confinamento com `pdfinfo -js`; não é efeito do Landlock/seccomp.
   Passa com 25.03 (Debian) e 26.11 (Arch, Flatpak). O teste não foi alterado: o job fica vermelho
   até a decisão do R-36.
2. **Teste dourado de `AUDIT_ARCH` só valia em x86_64** — EP-CPS-25. Primeiro run real em aarch64
   acusou; o filtro estava correto (sondas e comparação passaram). Corrigido com valor por arquitetura.
3. **Nenhum kernel antigo** — EP-CPS-26. Executores hospedados usam kernel 7.0 (ABI 8). O objetivo
   2 do CI-HANDOFF continua aberto (R-35 b).

## Hipóteses do CI-HANDOFF

| Hipótese | Resultado |
|---|---|
| ARM pode não estar disponível em repositório privado | **Falsa** aqui: `ubuntu-24.04-arm` atendeu o job. |
| Seccomp padrão do Docker bloquearia `landlock_*`/`seccomp` | **Falsa**: containers rodam sem `seccomp=unconfined` e passam (EP-CPS-27). |
| Flatpak-builder exigiria container `--privileged` | Contornado: o job roda na VM do executor com `flatpak run`; nada privilegiado. |
| Ubuntu 24.04 ≈ GTK 4.14 / libadwaita 1.5 | **Confirmado**: 4.14.5 / 1.5.0 (mínimos do projeto: 4.12 / 1.5). |
| Ubuntu 24.04 ≈ Landlock ABI 4–6 | **Falso no executor hospedado**: kernel 7.0, ABI 8 (EP-CPS-26). |

## Flatpak (objetivo 4)

Landlock + seccomp do renderizador **funcionam dentro do sandbox do Flatpak** (bwrap + filtro seccomp
do Flatpak + NoNewPrivs herdado): sondas de fuga, ABIs 4–8 simuladas, protocolo e comparação de bitmap
passam. Não é preciso variante menos segura. Pendências para empacotar:
- o manifesto tem de compilar o poppler (o SDK não traz);
- o Flatpak expõe as fontes do host em `/run/host/fonts`, fora das regras do Landlock. Helvetica e
  Times resolveram para fontes do runtime (TeX Gyre), então a comparação não exercitou esse caminho.
  Um PDF que peça uma fonte só existente no host pode renderizar sem texto em silêncio (R-37, a testar
  antes de decidir qualquer regra).

## Bitmap confinado x livre

`crates/render/tests/comparacao.rs` compara a mesma página com texto nos dois modos, na mesma máquina.
Igual em todos os jobs, inclusive aarch64: a libc ARM não chamou nada fora da allowlist que mudasse o
render (EP-CPS-03). Controle negativo local: tirar `/usr/share/fonts` das regras do Landlock deixa a
página confinada sem texto (0 contra 5710 px) e o teste falha.
