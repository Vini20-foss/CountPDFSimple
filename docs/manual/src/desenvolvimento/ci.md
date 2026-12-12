# Integração contínua

O workflow `.github/workflows/ci.yml` roda a cada push e pull request. O objetivo é provar em
**ambientes reais** o que compilar e simular não provam: outros kernels, arquiteturas e versões de
biblioteca.

## Matriz

| Job | Executor | O que prova |
|---|---|---|
| `ubuntu-x86` | `ubuntu-24.04` | GTK/libadwaita perto dos mínimos (4.14/1.5) |
| `ubuntu-arm` | `ubuntu-24.04-arm` | aarch64 real: seccomp com os números de syscall do ARM |
| `debian13` | container `debian:trixie` | userland Debian 13 |
| `arch` | container `archlinux:latest` | bibliotecas mais novas |
| `flatpak (exploratório)` | `ubuntu-24.04` + GNOME SDK | confinamento dentro do sandbox do Flatpak |
| `audit + deny` | `ubuntu-24.04` | cadeia de suprimentos (RustSec, licenças, origens) |

Cada job Linux:

1. registra kernel, LSMs, ABI do Landlock, filtro seccomp herdado e versões
   (`scripts/ci-ambiente.sh`, também no resumo do job);
2. roda `fmt`, `clippy`, todos os testes, as sondas, os testes de confinamento e a comparação de
   bitmap;
3. confere o portão `no-poppler` e uma instalação com `PREFIX=/usr`, incluindo o caminho do
   renderizador gravado no `cps` e o `desktop-file-validate`;
4. se falhar, guarda os bitmaps divergentes como artefato.

## Regras do workflow

- Permissões só de leitura; nenhum segredo; ações fixadas por SHA; checkout sem credenciais
  persistidas.
- Sem `continue-on-error` e sem `|| true` em testes de segurança. Os passos usam `!cancelled()` só
  para que todos os portões rodem e apareçam no relatório; qualquer falha deixa o job vermelho.
- Os containers rodam **sem** `--security-opt seccomp=unconfined`: o filtro padrão do Docker não
  atrapalha o confinamento (EP-CPS-27).

## Estado atual

Os jobs `ubuntu-x86` e `ubuntu-arm` ficam vermelhos de propósito: o teste de detecção de
JavaScript falha com o poppler 24.02 (EP-CPS-24, R-36), e o teste não foi relaxado. O resultado
completo, job a job, está no relatório do CI (veja [Documentação de
engenharia](../apendices/engenharia.md#relatórios)).

## Rodar localmente o que o CI roda

```bash
sh scripts/ci-ambiente.sh
make fmt clippy test no-poppler
make install DESTDIR="$PWD/destdir" PREFIX=/usr
```
