<!-- @v:1.0 @h:cps1 @t:dominio @s:ativo @c:docs/manual/src/apendices/processo.md fixes: - deps: docs/manual/src/desenvolvimento/arquitetura.md, docs/manual/src/seguranca/vetores.md -->
# Processo, decisões e problemas

## 1. De onde veio

O sistema ficou sem leitor de PDF decente: Okular e a pilha VLC/Phonon foram removidos (EP-094); o
leitor passou a ser o `zathura-sandbox`, que morria ao abrir PDF pelo gerenciador de arquivos por
causa de `getcwd` no filtro seccomp (EP-095), resolvido com `env --chdir=/ PWD=/`.

A insatisfação não era só o bug: o zathura confina o processo que também desenha a interface, e o
poppler continua no mesmo processo da janela. A pergunta que originou o projeto foi: **e se o parser
de PDF nunca compartilhasse processo com a interface?** Desse “e se” saiu o plano (R-76) e, depois,
este leitor.

## 2. Princípios que guiaram o desenho

1. **Assumir o pior**: o renderizador pode estar comprometido. A GUI trata tudo que chega como
   entrada não confiável.
2. **Menor superfície**: o processo do PDF não tem rede, não executa nada, não escreve arquivo e não
   fala com a GPU; só recebe um descriptor.
3. **Provar, não presumir**: cada camada ganhou sonda, teste de integração ou mutação. “Compilou” e
   “renderizou” não bastam.
4. **Falhar fechado**: se Landlock ou seccomp não aplicam, o renderizador não abre documento.
5. **Não inventar segurança**: sanitizar bytes do PDF não é fronteira; o que protege é isolar o
   parser e validar a saída.

## 3. Linha do tempo (evidências)

| Fase | Entrega | Evidência que fechou |
|---|---|---|
| 0 | protótipos descartáveis | poppler renderiza com o arquivo **apagado** antes do `new_from_fd`; Landlock ABI 10 aceita todos os direitos; `FcInit` depois do confinamento com bitmap idêntico; userns/netns vazio; allowlist seccomp de 36 syscalls |
| 1 | `cps-render --png` | PNG byte-idêntico ao protótipo FFI (mesmo SHA-256); 46 mutantes mortos |
| 2a | protocolo + transporte + janela | fd por `SCM_RIGHTS`, memfd selado, truncamento detectado; janela libadwaita |
| 2b | renderizador em modo protocolo | teste sobe o binário real, entrega o PDF por fd, confere stride e selos |
| 2c | GUI consome o protocolo | página exibida e navegável; validação de bitmap antes de mapear |
| 3 | confinamento | 8 sondas de fuga bloqueadas; PDF real renderizado **sob** Landlock+seccomp; renderizador morre com a GUI (`PDEATHSIG`) |
| 4a | zoom, atalhos, ir-para-página | 381% verificado; arrasto com botão esquerdo |
| 4b | painel de miniaturas | miniaturas sob demanda, seleção + destaque da página exibida, rodapé `atual / total` |
| 4c | base de desempenho e ladrilhos | assíncrono sem travar; cache LRU; tiles 512×512 verificados a 100/156/244/381% |
| 4d | **rolagem contínua** | páginas empilhadas, roda/setas, salto para página 30, zoom 156% e indicador acompanhando a viewport |
| 4e | **seleção/cópia, busca e telemetria** | texto em memfd selado, `Ctrl+C`/menu, busca com destaque âmbar e telemetria local sem conteúdo |
| Tier A | **uso diário** | `LICENSE` GPLv3, `make install` (usuário), PDF padrão via `gio mime`, instância única, watchdog de renderizador e corpus hostil |
| Auditoria 11/12 | **fronteira e confinamento** | resposta fora do teto não derruba o servidor; `Erro` limpa pendências; fds extras fechados; sonda de negação do Landlock; `chmod` negado (sonda); selos lidos antes do tamanho; ambiente limpo |
| Compat. 11/12 | **Debian 13 / Ubuntu 24.04 / aarch64** | direitos do Landlock por ABI (ABI 4–9 simuladas neste kernel); constantes por arquitetura com teste dourado em x86_64; GTK ≥ 4.12 / libadwaita ≥ 1.5 por compilação; execução real pendente (R-35) |

## 4. Decisões e por quê

| Decisão | Alternativas | Motivo |
|---|---|---|
| **poppler** | PDFium, MuPDF | está nos repos (atualiza pelo pacman), GPL compatível, `poppler_document_new_from_fd` existe; PDFium exigiria binário de terceiros/compilação gigante; MuPDF é AGPL |
| **GTK4 + libadwaita** | GTK4+breeze-gtk, Qt/cxx-qt | libadwaita já instalado e consistente; breeze-gtk exigiria pacote extra; Qt com bindings Rust menos maduros |
| **poppler-rs 0.26** | FFI própria | a crate expõe `Document::from_fd`; a FFI própria ficou só como protótipo de validação |
| **binário separado, não `fork()`** | fork do processo da GUI | memória limpa, caminho fixo de exec, flags diferentes e possibilidade de confinar antes de qualquer estado herdado |
| **só o fd, nunca o caminho** | passar caminho e confiar no Landlock | o Landlock não interfere em fd já aberto; o renderizador não precisa de resolução de caminho do PDF |
| **memfd selado** | socket com pixels, shm aberto | fronteira de mensagem + imutabilidade conferida por `F_GET_SEALS` antes de mapear |
| **seccomp BPF próprio** | `seccompiler`, `libseccomp` | o plano previa `seccompiler`; na prática um programa BPF pequeno e testável evitou dependência e permitiu filtros de argumento (`clone`, `mmap`, `mprotect`) |
| **não reescrever o PDF** | sanitizador de bytes | reescrever não elimina o risco do parser e cria superfície nova; a defesa é isolar + validar + limitar |
| **sem GPU na rasterização** | Skia/PDFium GPU, shaders | medição mostrou custo dominado por re-render, não CPU; GPU daria acesso a `/dev/dri` e driver ao processo do PDF |
| **abrir com aviso** (política escolhida) | recusar PDF com conteúdo ativo | nada executa; bloquear não aumentaria a segurança e prejudicaria PDFs legítimos com JS |
| **FSIZE 512 MiB, não 0** | 0 (como no plano) | memfd é arquivo regular em tmpfs; `ftruncate` obedeceria a 0 e quebraria toda renderização |

## 5. Problemas encontrados e como foram resolvidos

| Sintoma | Causa | Correção |
|---|---|---|
| Extensões não instalavam no Brave confinado | Landlock negando REFER por omissão | tratar **todos** os direitos de fs (herdado do EP-093) |
| `getcwd` matava o zathura | PWD divergente do diretório atual | `chdir("/")` + `PWD=/` (EP-095) |
| seccomp “aprendizado” dava falso sucesso | `SECCOMP_RET_TRAP` retorna o **número** da syscall, não `-ENOSYS` | TRAP só para descobrir uso; lista final nega com `EPERM` |
| Fontconfig não achava `fonts.conf` sob confinamento | allowlist sem `access`/`readlink`; falha virava “arquivo não existe” | incluir as duas e comparar **hash do bitmap** nos testes |
| Bitmap diferente sob Landlock | cache/tema de fontes | `FcInit` depois do `restrict_self` + regras de leitura corretas |
| `RLIMIT_FSIZE=0` quebraria render | memfd em tmpfs conta como arquivo regular | limite 512 MiB |
| 10 avisos RustSec “unsound” | `postcard` puxava `heapless 0.7` pela feature padrão | `default-features = false` + `use-std`; árvore limpa |
| App abortava ao abrir PDF | `RefCell` reentrante: `borrow_mut` + método que faz `borrow` | atualizar rótulo direto; regra no `error_patterns` |
| “This application can not open files” | `GApplication` interpretando argumento posicional | capturar o PDF antes e `run_with_args(&[])` |
| Página podia voltar errada | resposta antiga casava com `id` ainda atual | todo pedido (mesmo cache hit) gera `id` novo |
| Campo de página concatenava “1”+”30” | seleção ao focar não vence o clique | selecionar no `idle` a cada clique |
| Página minúscula ao lado do painel | `ScrolledWindow` sem `hexpand` no `GtkBox` | `hexpand(true)` + captura visual |
| Automação fechava a janela | clique por coordenada acertou o botão de fechar da decoração | atalho dedicado (`Ctrl+B`), conferir processo vivo, encerrar ferramentas |
| `xdotool key --window` ignorado | evento sintético (`XSendEvent`) | XTEST/foco real; captura só da janela |
| Renderizador confinado mudava permissão de arquivo do usuário | Landlock não controla `chmod`/`chown`/`utime`/`xattr` e `chmod` estava na allowlist | removido; teste da família de metadados + sonda (EP-CPS-17) |
| Janela de SIGBUS na GUI | tamanho do memfd lido antes dos selos | `Memfd::de_fd_recebido`: selos → tamanho (EP-CPS-18) |
| Renderizador via o ambiente inteiro da GUI | `Command` herdava env | `env_clear` + allowlist, testado no processo real |
| Renderizador não subiria em Debian 13/Ubuntu 24.04 | Landlock recebia bits que a ABI do kernel não conhece → `EINVAL` | `direitos_fs(abi)` (EP-CPS-19) |
| Flag errado no ARM | literal octal de x86_64 (`O_DIRECTORY`) vira `O_DIRECT` no aarch64 | constantes da `libc` (EP-CPS-20) |

## 6. O que diferencia este leitor

| Produto | Como renderiza | Isolamento | Conteúdo ativo | Observação |
|---|---|---|---|---|
| **CountPDFSimple** | poppler em **processo separado**, fd-only, memfd selado | Landlock (direitos por ABI, ≥ 4) + seccomp + rlimits + ambiente limpo + sem rede/exec/GPU; GUI valida tudo | sem motor JS; JS/anexos detectados e inertes; mapa de vetores | minimalista, GPL, offline; sem links/sumário/senha/impressão; fuzz sem ASan |
| **zathura + zathura-sandbox** | poppler no mesmo processo da UI, seccomp | seccomp (sandbox do próprio zathura) | sem JS | leve e maduro; interface e parser compartilham processo |
| **Okular** | poppler na aplicação KDE | sem isolamento de processo dedicado | pode ter plugins/JS conforme build | rico em recursos, superfície grande |
| **Evince** | poppler no processo da aplicação | sandbox de aplicativo (Flatpak) ou nenhum | sem JS | integrado ao GNOME |
| **Chrome/PDFium** | PDFium em processo isolado, sandbox do Chromium | muito forte, fuzzado no OSS-Fuzz | **tem** motor JS e GPU | referência de robustez, mas é um navegador inteiro |
| **Firefox pdf.js** | renderizador em JS dentro do navegador | sandbox do navegador | JS do PDF **não** é executado | portátil, mas rasterização em JS e menos fiel em PDFs complexos |

O diferencial não é “ter mais recursos”: é **reduzir o que o parser pode alcançar** e **provar isso**.
O processo do PDF não conhece caminho de arquivo, não abre socket, não executa, não escreve e não vê
GPU; a interface só recebe bitmaps com selo e tamanho conferidos. Isso é mais forte que o sandbox
típico de leitor nativo e mais enxuto que o sandbox de um navegador.

## 7. Limitações honestas

- Fuzz feito (decodificador 134 M, renderizador 833 mil execuções) mas **sem ASan** (ASLR do kernel):
  cobre pânico/SIGSEGV/timeout, não corrupção silenciosa. Corpus de PDFs ainda pequeno (R-05).
- Sem links, sumário, impressão, formulários, senha, assinatura digital e extração de anexos.
- Compatibilidade com Debian 13, Ubuntu 24.04 e aarch64 provada só por compilação e simulação (R-35).
- O renderizador ainda enumera metadados do sistema de arquivos (existência/tamanho/datas), sem rede
  para exfiltrar (R-31).
- Painel lista até 2 000 páginas; zoom 25–800%; uma janela por vez (instância única).
- Rasterização em CPU por decisão de segurança; páginas enormes podem custar caro (falta medir corpus).
- Instalação só no escopo do usuário (`make install`); sem pacote `.deb`/Arch/Flatpak.

## 8. Próximos passos (roteiro de 11/12/2026)

1. Validar a compatibilidade em execução real: userland Debian 13, kernel 6.8–6.12 e aarch64 (R-35),
   por CI (GitHub Actions) ou VM local — decisão do usuário pendente.
2. Links e sumário, com classificação de ações (R-14).
3. Impressão: páginas rasterizadas pelo renderizador (300 dpi) + `GtkPrintOperation`; o PDF nunca vai
   ao CUPS (seus filtros interpretariam o arquivo fora do confinamento).
4. Exportação sanitizada (opcional): "salvar cópia sem conteúdo ativo" e/ou "converter em PDF de
   imagens" em processo confinado. Sanitizar **não** é camada de proteção da visualização.
5. Pacotes Debian/Arch; Flatpak avaliado depois de testar Landlock/seccomp dentro dele (pode não exigir
   variante menos segura).
6. Extra: mídia (RichMedia) só em processo confinado próprio ou como extração com aviso.
