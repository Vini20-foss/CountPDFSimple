# Auditoria de segurança dos acréscimos de 12/12/2026

Escopo: o que entrou nesta rodada (Wayland/HiDPI, empacotamento e release, detecção própria de
JavaScript). Base: `ed78b98` (main) até o commit desta auditoria. Método: as oito camadas do guia do
mantenedor, com a classificação **PASS / FAIL / WARN / INCONCLUSIVO / NÃO TESTADO / NÃO SE
APLICA**. Nada é marcado PASS sem ter rodado: cada linha cita a ferramenta, a versão e a evidência.

## Resumo

| # | Camada | Resultado |
|---|---|---|
| 1 | Análise estática e revisão manual | PASS (com 2 correções feitas durante a auditoria) |
| 2 | Dependências e cadeia de suprimentos | PASS |
| 3 | Memória e comportamento indefinido | PASS no código novo; ASan NÃO SE APLICA ao processo confinado |
| 4 | Entradas hostis (fuzz, mutação, limites) | PASS |
| 5 | Concorrência | NÃO SE APLICA (Loom); NÃO TESTADO (Kani) |
| 6 | Lógica, permissões, caminhos, links simbólicos | **FAIL corrigido** (instalador) + WARN aceito (TOCTOU) |
| 7 | Robustez e esgotamento de recursos | **FAIL corrigido** (DoS quadrático no detector) |
| 8 | Build e distribuição | **FAIL corrigido** (.deb não reprodutível) + PASS no resto |

Três falhas reais foram encontradas e corrigidas nesta rodada, cada uma com teste de regressão.
Nenhuma delas afrouxou o confinamento.

## Achados

### A-1 · DoS quadrático no detector de JavaScript — FAIL → corrigido

- **Ferramenta:** revisão manual + harness `crates/render/examples/js_estresse.rs` (release,
  rustc 1.99).
- **Entrada:** 15 MiB de `stream\n` repetido (e variante `<<stream\n`).
- **Impacto:** `dicionario_antes` voltava até 64 KiB por ocorrência de `stream`: custo
  O(n × 64 KiB). Medido: **130,21 s** (15 MiB) e 93,49 s (variante). Num arquivo de 512 MiB, o
  renderizador ficaria preso até o `RLIMIT_CPU` (300 s) matá-lo. Falha fechada (nada vaza), mas um
  PDF hostil impediria a abertura do documento: negação de serviço local.
- **Correção:** orçamentos de trabalho em `render::javascript`:
  - janela de volta de 16 KiB por stream;
  - 64 MiB de volta somados no arquivo todo;
  - no máximo 1 milhão de palavras `stream` e 4096 object streams.

  **Orçamento esgotado conta como JavaScript.** Sem isso, bastaria gastar o orçamento com lixo
  para esconder o object stream com o script logo depois. Os nomes só são decodificados quando
  começam com `J` ou `#`.
- **Depois:** 30 ms nos mesmos 15 MiB. Em 256 MiB o pior caso é 2,90 s (`/J` repetido), o que
  projeta cerca de 6 s nos 512 MiB, o limite da GUI. Tabela completa abaixo.
- **Regressão:** testes `lixo_que_esgota_a_volta_avisa_em_vez_de_travar`,
  `bomba_de_compressao_esgota_o_orcamento_e_avisa` (a bomba agora esconde um ObjStm com script
  depois dela, e o aviso tem de aparecer) e `pdf_comum_com_muitos_streams_nao_dispara_o_orcamento`
  (20 mil content streams, sem falso positivo).
- **Registro:** EP-CPS-31.

| Entrada (release) | 16 MiB antes | 16 MiB depois | 256 MiB depois |
|---|---|---|---|
| `stream\n` repetido | 130,21 s | 30,7 ms | 125,8 ms |
| `<<stream\n` repetido | 93,49 s | 30,4 ms | 127,0 ms |
| `/a` repetido | 166 ms | 47,1 ms | 702,8 ms |
| `/J` repetido | 171 ms | 182,2 ms | 2,90 s |
| escapes `/#4A#53x` | 67 ms | 66,6 ms | 1,04 s |
| zeros | 18 ms | 18,1 ms | 309,8 ms |
| ObjStm mínimo repetido | 37 ms | 13,6 ms | 189,6 ms |
| `>` × 16 KiB + `stream` | (novo) | 27,0 ms | 180,4 ms |
| ObjStm com dados não zlib | (novo) | 13,7 ms | 197,8 ms |

### A-2 · `install.sh --remover` confiava no MANIFESTO — FAIL → corrigido

- **Ferramenta:** revisão manual; testes negativos em diretório temporário.
- **Entrada:** MANIFESTO com `../vitima`, `bin/../../vitima`, `/etc/passwd`, `share/a b`,
  `bin/$(id)`, `etc/x`, `bin/`, além de MANIFESTO vazio e link simbólico `share/x -> /etc/hostname`.
- **Impacto:** `sudo ./install.sh --remover` roda `rm -f "$prefixo/$linha"` para cada linha. Um
  pacote adulterado poderia apagar arquivos fora do prefixo, e um link simbólico no pacote copiaria
  um arquivo qualquer do sistema para `/usr/local/share`, legível por todos. O pacote vem do mesmo
  autor dos binários, então isto é defesa em profundidade, mas o custo é baixo.
- **Correção:**
  - cada linha precisa começar por `bin/`, `libexec/countpdfsimple/` ou `share/` e usar só
    `[A-Za-z0-9._/+-]`, sem `..`, `//` ou `/` final;
  - MANIFESTO ausente ou vazio aborta;
  - link simbólico no pacote é recusado.
- **Regressão:** os 7 manifestos hostis terminam com código 1 e mensagem; o arquivo-vítima ficou
  intacto; o caso válido `bin/cps` passa; o link simbólico é recusado e nada é copiado.

### A-3 · `.deb` não reprodutível — FAIL → corrigido

- **Ferramenta:** `scripts/empacotar.sh` duas vezes, `sha256sum`.
- **Impacto:** o tarball já saía idêntico, mas o `.deb` mudava a cada execução, porque o `dpkg-deb`
  carimba a hora atual quando `SOURCE_DATE_EPOCH` não está definida. Com isso, terceiros não
  conseguem conferir se o pacote publicado veio deste código.
- **Correção:** `SOURCE_DATE_EPOCH` passa a ser a data do último commit (`git log -1 --format=%ct`)
  e vale para o tar e para o dpkg-deb.
- **Regressão:** duas execuções seguidas dão `.tar.gz` e `.deb` byte a byte iguais.

### A-4 · verificação de links do manual dava PASS falso — FAIL de processo → corrigido

- **Ferramenta:** CI (job `manual`, run 48974337208) e `scripts/verificar_links_manual.py`.
- **Impacto:** `problemas.md` apontava para a âncora `#limitação-conhecida-ubuntu-2404`, que deixou
  de existir quando o R-36 foi fechado. O verificador local passou porque leu o HTML antigo em
  `target/manual`, sem rebuild. O CI, que reconstrói o manual, pegou o erro.
- **Correção:**
  - a linha foi trocada pelo caso que agora pode ocorrer: aviso num PDF sem script, por causa da
    detecção conservadora;
  - a página do manual explica o orçamento;
  - novo alvo `make manual`, que compila o manual e só então verifica os links. Assim o atalho
    local não lê mais HTML velho; o CI já fazia nessa ordem.
- **Registro:** EP-CPS-32.

### A-5 · janela entre checagem e uso no arquivo do usuário — WARN aceito

O renderizador recebe o fd do arquivo real, não uma cópia selada. Um processo **do mesmo
usuário** que reescreva o arquivo entre o detector e o poppler pode fazer o aviso falhar, e um
`truncate` concorrente gera SIGBUS no mapeamento (o renderizador morre: falha fechada). Não há
fronteira de privilégio: quem já escreve nos arquivos do usuário não ganha nada. O JavaScript nunca
é executado e o aviso é informativo. Sobre a fatia `&[u8]` sobre memória que outro processo pode
alterar: o detector só lê e verifica limites pelo comprimento, que não muda. O pior efeito
possível é um veredito errado. Registrado no R-40.

### A-6 · `install.sh --verificar` roda `ldd` como root — WARN aceito

O `ldd` pode executar o binário inspecionado. Aqui o binário inspecionado é o mesmo que o usuário
está prestes a instalar como root, então não há confiança nova envolvida. Documentado; nenhuma
mudança.

## Camadas, uma a uma

### 1. Análise estática e revisão manual

| Verificação | Resultado | Evidência |
|---|---|---|
| `cargo clippy --workspace --all-targets -D warnings` | PASS | clippy 0.1.99, rc 0 |
| `cargo fmt --check` | PASS | rustfmt 1.99 |
| shellcheck dos scripts novos (`empacotar.sh`, `pacote/install.sh`, `wayland/*.sh`, `ci-deps-wayland.sh`) | PASS depois de corrigir | shellcheck 0.11.0. Eram 6 avisos (SC2148, SC2012, SC2010, SC2034, SC1091); todos corrigidos, rc 0 |
| Revisão do `unsafe` novo (`javascript_no_arquivo`: `fstat`/`mmap`/`munmap`) | PASS | mapeamento privado só de leitura; tamanho limitado a 512 MiB; `munmap` exato; chamadas já na allowlist do seccomp |
| `render::javascript` sem `unsafe` | PASS | `#![forbid(unsafe_code)]` no módulo (adicionado nesta auditoria) |
| Injeção no `release.yml` | PASS | a tag entra por `env`, nunca interpolada no script; permissões por job; ações fixadas por SHA |
| Pedidos de tile da GUI dentro dos limites do protocolo | PASS | `escala_render` ≤ 32 ≤ `MAX_ESCALA` (64); tile ≤ `MAX_TILE_PX` |
| Telemetria `EscalaTela` | PASS | só um número (escala), sem caminho nem nome |
| semgrep | NÃO TESTADO | o registro de regras (semgrep.dev) está fora da rede permitida desta sessão; coberto parcialmente por clippy e revisão manual |

### 2. Dependências e cadeia de suprimentos

| Verificação | Resultado | Evidência |
|---|---|---|
| `cargo audit` | PASS | cargo-audit 0.23.0, 1641 avisos na base, 122 crates, 0 vulnerabilidades |
| `cargo deny check` | PASS | cargo-deny 0.22.3: advisories, bans, licenses e sources ok. Aviso inofensivo: `MPL-2.0` permitido sem uso |
| Dependências novas | PASS | só `miniz_oxide` 0.8.9 e `adler2` 2.0.1; cargo-geiger 0.14.0 mostra 0 `unsafe` usado e `forbid(unsafe_code)` nas duas (`:)`) |
| gitleaks no histórico | PASS | gitleaks 8.30.1 (checksum da release conferido): 25 commits, nenhum segredo |
| E-mail do mantenedor | PASS | não aparece no código; entrará só no build Windows, por pedido explícito |

### 3. Memória e comportamento indefinido

| Verificação | Resultado | Evidência |
|---|---|---|
| Miri nos testes do detector | PASS | miri nightly 2026-12-11: 6 testes, sem UB. Os testes de 16–80 MiB foram excluídos por tempo; são cobertos por ASan e release |
| ASan nos testes em processo | PASS | `-Zsanitizer=address`, nightly 1.102: render lib (12), protocolo (25), transporte (19) e outros, todos ok |
| ASan no renderizador confinado | NÃO SE APLICA | o runtime do ASan reserva cerca de 20 TB de memória virtual para o shadow, o que é incompatível com o `RLIMIT_AS` de 2 GiB (`out of memory: failed to allocate ... InternalMmapVector`). O limite não foi afrouxado. Esses testes rodam normalmente, sem ASan, em debug e release |
| Testes em release | PASS | `cargo test --workspace --release`: nenhuma falha |

### 4. Entradas hostis

| Verificação | Resultado | Evidência |
|---|---|---|
| cargo-fuzz, alvo `javascript` | PASS | cargo-fuzz 0.13.2, 300 s, 1.975.129 execuções, cobertura 669, corpus de 1207 entradas, 0 crash, 0 timeout, RSS máximo de 581 MB |
| Mutação aleatória (estilo proptest) | PASS | `mutacoes_aleatorias_nao_entram_em_panico`: 2 sementes × 3000 mutações |
| Limites e extremos | PASS | arquivo vazio, 0 bytes depois de `stream`, nomes de 32/33 bytes, `/JSX`, `/JavaScriptX`, `/XJS`, bomba de 80 MiB, 1 milhão + 1 streams |
| proptest como crate | NÃO TESTADO | substituído pelo LCG determinístico e pelo libFuzzer; sem dependência nova |

### 5. Concorrência

| Verificação | Resultado | Evidência |
|---|---|---|
| Loom | NÃO SE APLICA | o código novo não tem estado compartilhado entre threads: o detector é uma função pura, e a GUI faz a alinhação HiDPI no laço principal do GTK, em thread única |
| Kani | NÃO TESTADO | não instalado; as invariantes de orçamento são cobertas por testes de unidade e pelo fuzz |

### 6. Lógica, permissões, caminhos

| Verificação | Resultado | Evidência |
|---|---|---|
| Validação do MANIFESTO e links simbólicos no instalador | FAIL → corrigido | A-2 |
| Busca do renderizador relativa ao executável | PASS | sem setuid; `current_exe` resolve links; o prefixo relativo vem depois dos caminhos de compilação; `protected_hardlinks` no kernel |
| `.desktop` com caminho absoluto após instalar | PASS | `sed` só nas linhas `Exec=`/`TryExec=`, com o prefixo escolhido pelo próprio usuário |
| Janela entre checagem e uso no arquivo | WARN aceito | A-5 |
| Falso positivo por orçamento | WARN aceito | PDFs gigantes legítimos (mais de 4096 object streams ou mais de 64 MiB descomprimidos de ObjStm) recebem o aviso. O aviso não bloqueia a leitura; documentado no manual |

### 7. Robustez e esgotamento de recursos

| Verificação | Resultado | Evidência |
|---|---|---|
| Tempo do detector em entrada hostil | FAIL → corrigido | A-1 |
| Memória do detector | PASS | descompressão limitada a 64 MiB no total; o mmap de até 512 MiB é desfeito antes de o poppler abrir o arquivo; RSS do fuzz de 581 MB |
| Wayland: o teste funcional ainda passa depois das mudanças nos scripts | PASS | `scripts/wayland/funcional.sh` local (sway headless): 8/8, com e sem D-Bus |

### 8. Build e distribuição

| Verificação | Resultado | Evidência |
|---|---|---|
| Pacote reprodutível | FAIL → corrigido | A-3 |
| Binário reprodutível | PASS (mesma máquina, toolchain e caminho do código) | duas compilações limpas em `target/repro` e `target/repro2`: `cps` `2042a11f…` e `cps-render` `ceba4831…` idênticos. Uma primeira comparação deu `cps` diferente porque um dos lados tinha `CPS_LIBEXECDIR` do `empacotar.sh` embutido; esse erro de método foi corrigido. Reprodutibilidade entre máquinas diferentes: NÃO TESTADO |
| Menor privilégio no CI | PASS | `contents: read` por padrão; `contents: write`, `id-token` e `attestations` só no job `publicar` do release |
| Release só por tag, como rascunho | PASS | `gh release create --draft`; atestação Sigstore só em repositório público (R-39) |
| Sem `continue-on-error` ou `|| true` em teste de segurança | PASS | `grep` nos workflows |
| Pacotes sem `icon-theme.cache` | PASS | `empacotar.sh` não o gera; conferido no `dpkg-deb -c` |
| `make no-poppler` | PASS | `cps` não linka poppler |

## O que esta auditoria não cobre

- O port para Windows ainda não existe; terá auditoria própria.
- Bibliotecas do sistema (poppler, glib, cairo): fora do `cargo audit` (R-30).
- Arrasto, área de transferência e pinça no Wayland: sem ponteiro no sway headless (R-29).
