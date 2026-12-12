# Modelo de segurança

## Premissa

**Todo PDF é entrada hostil**, e o interpretador (poppler, cairo, FreeType) pode ter falhas. O
objetivo não é provar que o interpretador é seguro, e sim garantir que uma falha nele **não alcance
nada que importe**.

O renderizador é tratado como possivelmente comprometido: a interface valida tudo que vem dele.

## Camadas

```text
PDF hostil
   │  só o descritor (SCM_RIGHTS), nunca o caminho
   ▼
cps-render
   ├─ higiene    fds fechados, cwd /, ambiente limpo,
   │             NoNewPrivs, nondumpable, rlimits
   ├─ Landlock   lê só fontes e dados do poppler;
   │             sem escrita, sem rede, sem sinais para fora
   ├─ seccomp    allowlist de syscalls;
   │             exec, socket, ptrace, mount… matam o processo
   └─ poppler / cairo / FreeType
                 uma corrupção de memória fica contida aqui
   │
   │  protocolo: quadros ≤ 64 KiB, campos validados, ids casados
   │  pixels e texto: memfd selado (o emissor não altera mais)
   ▼
cps
   ├─ valida selos, tamanho, stride e dimensões antes de mapear
   └─ higieniza o texto antes da área de transferência
   ▼
usuário
```

O confinamento é aplicado **antes** do primeiro byte do documento e é **fechado em caso de
falha**: se Landlock ou seccomp não puderem ser aplicados, o renderizador não abre o documento.
Detalhes de implementação em [Arquitetura, seção 6](../desenvolvimento/arquitetura.md).

## O que o renderizador não consegue fazer

Cada item é provado por uma **sonda de fuga**: o próprio `cps-render` tenta a ação depois de se
confinar, num processo separado, e o teste exige que ela falhe.

| Tentativa | Resultado exigido | Sonda |
|---|---|---|
| abrir `/etc/passwd` | negada | `passwd` |
| listar `/home` | negada | `home` |
| criar arquivo em `/tmp` | negada | `tmp` |
| mudar permissões de um arquivo do usuário (`chmod`) | negada, modo inalterado | `chmod` |
| tornar memória executável (`mprotect` com `PROT_EXEC`) | negada | `mprotect` |
| enviar sinal ao processo pai | negado | `kill` |
| executar programa (`execve`, `execveat` em memfd) | processo morto (SIGSYS) | `exec`, `memfd_exec` |
| criar socket de rede | processo morto (SIGSYS) | `socket` |

Duas sondas conferem o lado oposto, que o confinamento não ficou largo nem estreito demais:

| Verificação | Exigido | Sonda |
|---|---|---|
| diretório de trabalho e limites de recursos | cwd `/`; `RLIMIT_AS`, `CPU`, `FSIZE`, `NOFILE`, `CORE` nos valores definidos | `higiene` |
| fontes do sistema | **legíveis** (`/etc/fonts/fonts.conf`, `/usr/share/fonts`) | `fontes` |

Além das sondas, um teste compara a página renderizada **com** e **sem** confinamento e exige
igualdade byte a byte. Isso pega o caso oposto: o confinamento bloqueando algo necessário (como
fontes) e degradando o resultado em silêncio.

## Tetos

| Item | Limite |
|---|---|
| mensagem de protocolo | 64 KiB |
| lado do bitmap | 16 384 px |
| bitmap | 256 MiB |
| arquivo | 512 MiB |
| páginas | 100 000 |
| anexos contados | 10 000 |
| texto selecionado | 4 MiB |
| achados de busca por página | 256 |
| memória do renderizador (`RLIMIT_AS`) | 2 GiB |
| CPU do renderizador | 300 s |

Página acima do teto volta como erro de geometria, sem derrubar o renderizador.

## Limites conhecidos

- **Fuzz sem AddressSanitizer.** O decodificador de protocolo (134 milhões de execuções) e o
  renderizador (833 mil) rodaram sem crash, mas o ASan não iniciou no kernel da máquina de
  desenvolvimento. A campanha cobre pânico, SIGSEGV e travamento, não corrupção silenciosa.
- **Metadados do sistema de arquivos.** `stat`/`access`/`readlink` continuam permitidos: um
  renderizador comprometido descobre se um caminho existe e seu tamanho, mas não lê o conteúdo e
  não tem rede para enviar nada (R-31).
- **Bibliotecas do sistema.** Falhas no poppler, fontconfig ou glib da distribuição são corrigidas
  pela distribuição; o isolamento limita o impacto, não o elimina (R-30).
- **Detecção de conteúdo ativo** combina o poppler com um detector próprio, que funciona em
  qualquer versão. Em PDF criptografado, a parte comprimida e cifrada só é vista pelo poppler. A
  detecção só avisa: não há caminho que execute JavaScript ou abra anexos.

Para relatar uma vulnerabilidade, veja o `SECURITY.md` na raiz do repositório.
