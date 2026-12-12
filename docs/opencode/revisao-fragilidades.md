<!-- @v:1.0 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/revisao-fragilidades.md fixes: - deps: docs/opencode/audit-context/DOSSIER.md, docs/opencode/radar.md -->
# Revisão de fragilidades — CountPDFSimple (11/12/2026)

Varredura do dossiê de auditoria, radar, padrões de erro e resultados de fuzz/mutação.
Cada ponto recebe uma classe:

- **CORRIGIDO** — mudança em código/teste nesta rodada, com evidência.
- **CORRIGÍVEL AGORA** — dá para fechar sem depender de terceiros; esforço conhecido.
- **DEPENDE DE AMBIENTE/TERCEIROS** — precisa de kernel, hardware, corpus externo ou correção
  upstream; não se resolve só neste repositório.
- **ACEITO / INALCANÇÁVEL** — consequência do modelo de ameaça ou do que o usuário-controla;
  mitigado, não eliminável.

## 1. Corrigido nesta rodada

| Ponto | Antes | Depois | Evidência |
|---|---|---|---|
| Retângulo de busca > 16 384 pt derrubava o renderizador | `codificar_resposta` falhava → `?` encerrava `servir` | resposta inválida vira `Erro` 6; só erro de transporte encerra | PDF 20 000×20 000; `render_erro 6`, processo vivo; teste em `render --bins` |
| `Resposta::Erro` não limpava pendências | spinner preso, 32 tiles, busca em “Buscando…” | limpa por `id` (tile, slot, tamanho, miniatura, seleção) e contabiliza busca | e2e com página gigante: resumo fecha; `make check` |
| Fd extra em um `cmsg` vazava; `MSG_CTRUNC` ignorado | só o primeiro fd lido | mantém o primeiro, fecha os demais; truncamento é erro | testes `fds_extras…` e `controle_truncado…` |
| `Tile`/`Miniatura` aceitavam 16 384 de lado | consumidor só reimpunha `MAX_LADO_PX` | teto de 1 024 no protocolo; miniatura alta cabe em 1 024 | testes de resposta e de fronteira |
| Landlock sem prova de que o fs ficou restrito (R-24) | só o `Err` de `aplicar()` era olhado | sonda pós-`restrict_self`: caminho proibido tem de dar `EACCES`, senão o renderizador não sobe | teste negativo com `fork` + 4 testes de sonda; GUI renderiza |
| `RulesetAttr` de 24 bytes em ABI 4/5 (R-25) | tamanho fixo com `scoped` | tamanho = 16 bytes em ABI < 6, 24 em ABI ≥ 6 | não exercitado em ABI 4/5 (ver §3) |
| `prctl`/`setenv` falhavam em silêncio (R-26) | retorno ignorado (fail-open) | falha agora aborta o confinamento | `make check`; GUI e sondas verdes |
| `MAX_TEXTO == MAX_MENSAGEM` (R-07) | senha no teto não cabia no quadro | `MAX_TEXTO = MAX_MENSAGEM - 1024`; teste codifica no teto | teste `limites_coerentes` + novo caso |

## 1b. Segunda rodada (avaliação externa, 11/12)

| Ponto | Antes | Depois | Evidência |
|---|---|---|---|
| `chmod` no seccomp (Landlock não cobre metadados) | renderizador mudava modo de arquivo do usuário | família de metadados fora da allowlist + sonda | 0600→0777 antes; `EPERM` depois; hashes iguais |
| memfd: tamanho lido antes dos selos | janela de SIGBUS na GUI | `Memfd::de_fd_recebido` | teste de contrato (corrida não reproduzida) |
| ambiente herdado pelo renderizador | tokens/sockets da sessão visíveis | `env_clear` + allowlist | teste no processo real |
| Landlock com bits fixos da ABI 10 (R-25 ampliado) | EINVAL previsto em ABI 4–8 | `direitos_fs(abi)` | ABI 4–9 simuladas neste kernel; kernel antigo real pendente |
| literais de x86_64 | `O_DIRECTORY` errado no ARM; números fixos | constantes da `libc`, `cfg` | teste dourado x86_64; clippy aarch64 |

## 2. Corrigível agora (sem terceiros), ainda aberto

| Ponto | Por que não foi feito agora | Custo/risco |
|---|---|---|
| R-02 allowlist do seccomp não é mínima (14 syscalls não observadas) | exige traçar corpus amplo e distinguir uso por biblioteca | médio; reduz superfície, mas pode quebrar render de PDFs raros |
| R-05 corpus só com PDFs do sistema | corpus pdf.js/OSS-Fuzz vem da rede e precisa de autorização | baixo para baixar, alto para triar |
| R-10 renderizador descoberto sem hash | trocar `cps-render` exige a mesma conta do usuário; hash quebra atualização | baixo valor; aceitável em instalação de usuário |
| R-03 resíduo: renderizador comprometido ainda pode negar serviço | é consequência do isolamento; mitigação atual limita memória por resposta | correção só reduziria, não eliminaria |
| Fontes ausentes ⇒ `regras_leitura == 0` | sonda já prova que o fs está negado; falhar startup puniria sistemas sem fontes | decidir política (falhar x degradar) |

## 3. Depende de ambiente ou terceiros

| Ponto | Dependência | Consequência atual |
|---|---|---|
| ASan no fuzz | ASLR do kernel (`vm.mmap_rnd_bits`); `setarch -R` não contornou | campanha cobre pânico/SIGSEGV/timeout, **não** corrupção silenciosa |
| Landlock ABI 4/5 | kernel 6.7–6.11 para testar o tamanho de 16 bytes | código condicionado por ABI, sem prova em kernel antigo |
| CVEs do poppler/fontconfig/glib | upstream e distro | isolamento limita o impacto; `cargo-audit` não cobre biblioteca do sistema |
| Comportamento do fontconfig/poppler-data | host | render pode degradar sem erro claro |
| Leitor de tela/contraste medido | ambiente gráfico e ferramenta | só inspeção de código e capturas |
| Wayland vs X11 | servidor gráfico | testes de interação foram em X11; uso diário em Wayland é o alvo |

## 4. Aceito / inalcançável por desenho

| Ponto | Por quê |
|---|---|
| Renderizador comprometido derruba a si mesmo ou nega serviço (H5) | worker serial + `id` divergente mata o filho: fail-closed. Não há ressincronização, por decisão |
| PDF hostil explorar falha do poppler | o parser roda em processo confinado; não se promete “PDF seguro”, e sim dano limitado |
| Usuário substituir `cps`/`cps-render` | mesma conta e mesmo domínio de confiança; hash não protege contra o dono |
| Kernel comprometido | fora de escopo |
| GPU | decisão: rasterização só em CPU; remove essa superfície |
| Vazamento por timing/cache entre documentos | não modelado; um documento por processo, sem reuso entre PDFs |

## 5. Limites da própria revisão

- Fuzz sem sanitizer de memória; mutação cobre o protocolo, não o parser.
- Sondas provam negações conhecidas, não a completude do seccomp.
- Testes de GUI são capturas e automação X11; não substituem uso real em Wayland.
- O dossiê descreve o código; qualquer mudança posterior exige re-ancorar as citações.

## 6. Próximo passo recomendado

1. Rodar a suíte em Wayland real e em execução real de Debian 13, kernel 6.8–6.12 e aarch64 (R-35).
2. Decidir a política para `regras_leitura == 0` (falhar ou degradar com aviso).
3. Ampliar corpus de PDFs (com autorização de rede) e repetir fuzz com ASan em ambiente de ASLR
   reduzido.
