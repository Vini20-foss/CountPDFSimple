# Processo, decisões e problemas

Como o projeto foi pensado, por que cada escolha foi feita e o que se aprendeu no caminho.

## 1. De onde veio

A pergunta que originou o projeto foi: **e se o código que interpreta o PDF nunca
compartilhasse processo com a interface?** Leitores comuns, mesmo os que usam *sandbox*,
costumam manter o interpretador no mesmo processo da janela. O CountPDFSimple nasceu para testar
essa separação na prática e, depois, virou um leitor de uso diário, com foco em acessibilidade e
interface simples.

## 2. Princípios

1. **Assumir o pior:** o renderizador pode estar comprometido; a interface trata tudo que chega
   dele como suspeito.
2. **Menor superfície:** o processo do PDF não tem rede, não executa nada, não escreve arquivo e
   não usa a GPU.
3. **Provar, não presumir:** cada barreira tem sonda ou teste. "Compilou" e "renderizou" não
   bastam.
4. **Falhar fechado:** se uma barreira não puder ser aplicada, o documento não é aberto.
5. **Não inventar segurança:** reescrever o PDF não protege; o que protege é isolar quem o lê e
   conferir o que sai.
6. **Acessível por padrão:** idiomas, temas, ajuste de visão e leitura em voz alta fazem parte
   do produto, não são extras.

## 3. Etapas

| Etapa | O que entregou |
|---|---|
| Protótipos | provou que o poppler desenha a partir de um arquivo já aberto e que as trancas do Linux não alteram o resultado |
| Renderizador e protocolo | processo separado, mensagens com limites, imagens em memória lacrada |
| Confinamento | trancas do Linux com sondas de fuga e comparação de imagem com e sem tranca |
| Uso diário | rolagem contínua, zoom, miniaturas, seleção, busca, instalação, aviso de conteúdo ativo |
| Auditorias e compatibilidade | revisão por camadas, correções com teste, CI em várias distribuições e no ARM |
| Windows | AppContainer, instalador, temas, impressão, apresentação, 9 idiomas, leitura em voz alta |
| Voz interna e pacotes | voz própria confinada no Linux, pacotes `.deb`, Arch e Flatpak |

## 4. Decisões e por quê

| Decisão | Alternativas | Motivo |
|---|---|---|
| **poppler** | PDFium, MuPDF | está nos repositórios das distribuições (atualiza com o sistema), GPL compatível, `poppler_document_new_from_fd` existe; PDFium exigiria binário de terceiros/compilação gigante; MuPDF é AGPL |
| **GTK4 + libadwaita** | GTK4+breeze-gtk, Qt/cxx-qt | libadwaita é consistente e comum nas distribuições; breeze-gtk exigiria pacote extra; Qt com bindings Rust menos maduros |
| **poppler-rs 0.26** | FFI própria | a crate expõe `Document::from_fd`; a FFI própria ficou só como protótipo de validação |
| **binário separado, não `fork()`** | fork do processo da GUI | memória limpa, caminho fixo de exec, flags diferentes e possibilidade de confinar antes de qualquer estado herdado |
| **só o fd, nunca o caminho** | passar caminho e confiar no Landlock | o Landlock não interfere em fd já aberto; o renderizador não precisa de resolução de caminho do PDF |
| **memfd selado** | socket com pixels, shm aberto | fronteira de mensagem + imutabilidade conferida por `F_GET_SEALS` antes de mapear |
| **seccomp BPF próprio** | `seccompiler`, `libseccomp` | um programa BPF pequeno e testável evitou dependência e permitiu filtros de argumento (`clone`, `mmap`, `mprotect`) |
| **não reescrever o PDF** | sanitizador de bytes | reescrever não elimina o risco do parser e cria superfície nova; a defesa é isolar + validar + limitar |
| **sem GPU na rasterização** | Skia/PDFium GPU, shaders | medição mostrou custo dominado por re-render, não CPU; GPU daria acesso a `/dev/dri` e driver ao processo do PDF |
| **abrir com aviso** | recusar PDF com conteúdo ativo | nada executa; bloquear não aumentaria a segurança e prejudicaria PDFs legítimos com JS |
| **FSIZE 512 MiB, não 0** | 0 (o mais restritivo) | memfd é arquivo regular em tmpfs; `ftruncate` obedeceria a 0 e quebraria toda renderização |

## 5. Problemas que ensinaram algo

| Sintoma | Causa | O que mudou |
|---|---|---|
| Teste de "aprendizado" do seccomp dava falso sucesso | o modo de descoberta devolve o número da chamada, não um erro | descoberta e lista final separadas; a final nega com erro explícito |
| Fontes sumiam com as trancas ligadas | a lista do seccomp não tinha `access`/`readlink` e a falha parecia "arquivo inexistente" | chamadas incluídas e testes comparando a imagem com e sem tranca |
| O renderizador conseguia mudar permissões de arquivos | o Landlock não controla `chmod` e ele estava na lista | removido e coberto por sonda |
| Renderizador não subiria em kernels mais antigos | o Landlock recebia direitos que o kernel não conhece | direitos escolhidos pela versão do kernel |
| PDF hostil travava a detecção de JavaScript por minutos | custo quadrático com entrada repetitiva | orçamentos de trabalho; orçamento esgotado conta como aviso |
| No Windows, o renderizador via a tela e o teclado | ele dividia a estação de janelas com o usuário | estação e desktop próprios |
| A pré-visualização de impressão gastava 1 GB com um PDF hostil | sem teto de memória por página | tetos e renderizador encerrado ao cancelar |
| Em sessão Wayland, a janela também abria o X11 | variáveis de ambiente herdadas | o leitor se desliga do X11 quando há Wayland |

## 6. O que diferencia este leitor

| Produto | Como renderiza | Isolamento | Conteúdo ativo | Observação |
|---|---|---|---|---|
| **CountPDFSimple** | poppler em **processo separado**, recebe só o arquivo aberto, devolve memória lacrada | Linux: Landlock + seccomp; Windows: AppContainer LPAC + job; sem rede, execução ou GPU; a interface valida tudo | sem motor JS; JS/anexos detectados e inertes; mapa de vetores | minimalista, GPL, sem rede; ainda sem links, sumário e senha |
| **zathura + zathura-sandbox** | poppler no mesmo processo da UI, seccomp | seccomp (sandbox do próprio zathura) | sem JS | leve e maduro; interface e parser compartilham processo |
| **Okular** | poppler na aplicação KDE | sem isolamento de processo dedicado | pode ter plugins/JS conforme build | rico em recursos, superfície grande |
| **Evince** | poppler no processo da aplicação | sandbox de aplicativo (Flatpak) ou nenhum | sem JS | integrado ao GNOME |
| **Chrome/PDFium** | PDFium em processo isolado, sandbox do Chromium | muito forte, fuzzado no OSS-Fuzz | **tem** motor JS e GPU | referência de robustez, mas é um navegador inteiro |
| **Firefox pdf.js** | renderizador em JS dentro do navegador | sandbox do navegador | JS do PDF **não** é executado | portátil, mas rasterização em JS e menos fiel em PDFs complexos |

O diferencial não é “ter mais recursos”: é **reduzir o que o parser pode alcançar** e **provar isso**.
O processo do PDF não conhece caminho de arquivo, não abre socket, não executa, não escreve e não vê
GPU; a interface só recebe bitmaps com selo e tamanho conferidos. A comparação é de desenho, não de
maturidade: leitores e navegadores grandes têm anos de uso e auditorias que este projeto ainda
não tem.

## 7. Limites e próximos passos

Os limites conhecidos estão em [Modelo de segurança](../seguranca/modelo.md#limites-conhecidos).
Os próximos recursos planejados são links (classificados antes de qualquer ação), sumário e PDFs
com senha.
