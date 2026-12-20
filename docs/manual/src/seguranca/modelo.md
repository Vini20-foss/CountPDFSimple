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

## No Flatpak

O Flatpak mantém o mesmo desenho, com o sandbox do Flatpak por fora e o confinamento do
renderizador (Landlock + seccomp) por dentro:

- **Permissões:** `--share=ipc`, `--socket=wayland`, `--socket=fallback-x11`,
  `--socket=pulseaudio` e `--device=dri`. Sem rede e sem `--filesystem`: os PDFs chegam pelo
  portal. O runtime não traz `speech-dispatcher` nem socket dele, então a leitura em voz alta
  usa a voz interna (`cps-voz`, confinado como o renderizador) com pt/en e extras manuais.
- **Wayland tem prioridade; X11 é só fallback.** Medido dentro do sandbox numa sessão Wayland:
  `WAYLAND_DISPLAY=wayland-1`, `DISPLAY` vazio e `/tmp/.X11-unix` vazio/ausente. Sem
  `WAYLAND_DISPLAY` (sessão X11 pura): `DISPLAY=:0` e `/tmp/.X11-unix/X0` presentes. O
  `--socket=fallback-x11` do Flatpak só expõe o X11 quando não há Wayland.
- **Defesa em profundidade:** no Linux o `cps` aplica o isolamento `EP-CPS-62`
  (`isolar_do_x11`): com `WAYLAND_DISPLAY` presente, remove `DISPLAY`/`XAUTHORITY` e fixa
  `GDK_BACKEND=wayland` antes de qualquer thread (desliga com `CPS_PERMITIR_X11=1`). Isso impede
  o ICD Vulkan da NVIDIA de abrir X11 no Wayland nativo e também cobre o Flatpak se o socket X11
  algum dia estiver exposto por engano.

## No Windows

No Windows o renderizador não se confina sozinho: a interface o cria **já preso**. Ele nasce
como AppContainer menos privilegiado (LPAC), sem nenhuma capacidade, e roda numa estação de
janelas e num desktop só dele. Também ficam valendo:

- job object com um processo, 2 GiB de memória e 300 s de CPU;
- proibição de processos filhos;
- mitigações (ASLR forçado, sem código dinâmico, DLLs só do sistema primeiro);
- herança só dos pipes.

O PDF chega como handle só de leitura, e os bitmaps voltam como seções de memória. A interface
recusa uma seção só reservada ou apoiada em arquivo antes de ler.

A interface também não abre *named pipes* nem dispositivos como se fossem PDF. A abertura usa
QoS anônimo, para que quem estiver do outro lado não consiga se passar pelo usuário.

| Tentativa | Resultado exigido | Sonda |
|---|---|---|
| ler arquivo do usuário / gravar na pasta dele | negada | `ler`, `escrever` |
| conectar na rede, inclusive no loopback | negada | `rede` |
| abrir `\\servidor\…` (SMB) e `\\servidor@porta\…` (WebDAV) | nenhuma conexão chega | `unc` |
| criar processo / abrir o processo da interface | negada | `exec`, `pai` |
| memória gravável e executável / acima de 2 GiB | negada | `codigo`, `memoria` |
| copiar a tela do usuário | negada (WinSta0 e `Default` inacessíveis) | `tela` |
| gancho de teclado global | negado | `gancho` |
| ler títulos de janelas e a área de transferência | negada | `janelas`, `area` |
| ler o registro do usuário (`HKCU`) | negada | `registro` |

Além das sondas, `crates/render/tests/hostil_windows.rs` gera 36 PDFs maliciosos ou
corrompidos e os entrega ao renderizador confinado pelo protocolo real, com escutas em
`127.0.0.1` (HTTP/WebDAV e, quando livre, a 445 do SMB). Os casos incluem:

- ações `GoToR`/`GoToE`/`Launch`/`URI`/`SubmitForm` para `\\servidor` e WebDAV;
- JavaScript, streams, imagens e fontes externas;
- bomba de 1 GiB;
- JBIG2, CCITT, JPEG, JPEG 2000 e TrueType com cabeçalhos mentirosos;
- padrões de ladrilho no limite, recursão, xref em ciclo e criptografia absurda.

O teste exige que:

- nenhuma conexão aconteça;
- todo bitmap caiba nos tetos;
- encerrar o renderizador destrave quem espera a resposta.

O que não dá para fechar no Windows: o bloqueio das chamadas ao win32k, porque GLib e cairo
precisam de `user32`. A estação e o desktop próprios cobrem o mais grave do que ele evitaria.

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
- **Recursão no poppler.** Uma fonte Type3 que chama a si mesma derruba o renderizador (R-45). O
  processo morto é o confinado; a interface avisa e oferece reabrir.
- **Detecção de conteúdo ativo** combina o poppler com um detector próprio, que funciona em
  qualquer versão. Em PDF criptografado, a parte comprimida e cifrada só é vista pelo poppler. A
  detecção só avisa: não há caminho que execute JavaScript ou abra anexos.

Para relatar uma vulnerabilidade, veja o `SECURITY.md` na raiz do repositório.
