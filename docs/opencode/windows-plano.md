# Port para Windows: plano

Pedido do mantenedor (12/12): build para Windows no mesmo repositório privado, testado no GitHub
Actions, com instalador simples e um log de diagnóstico que o usuário pode enviar por e-mail
quando algo quebrar. O log só cobre funções críticas que podem falhar conforme a versão e a
máquina, e não coleta **nada** do usuário. A postura de segurança do Linux vale igual.

## Princípio

O desenho não muda: GUI sem poppler e renderizador separado, confinado **antes** de ler qualquer
byte do PDF, com falha fechada. Mudam os mecanismos. Cada linha abaixo diz o que substitui o quê e
como o teste prova que funciona. Isto é o mesmo critério do CI-HANDOFF: teste de confinamento que
falha é achado, nunca motivo para afrouxar.

## Mapeamento por camada

| Linux (hoje) | Windows (proposto) | Prova no CI |
|---|---|---|
| Processo filho + `socketpair` | `CreateProcessW` com `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` (herda **só** as duas pontas do pipe) | sonda lista os handles herdados |
| `SCM_RIGHTS` (fd do PDF) | GUI abre o PDF e chama `DuplicateHandle` para o processo do renderizador, só com `GENERIC_READ`; o número viaja na mensagem | sonda tenta escrever no handle recebido: tem de falhar |
| `memfd` selado (bitmap, texto) | seção de memória anônima (`CreateFileMappingW` no pagefile). A GUI valida o tamanho e **copia** para memória própria antes de usar, sem janela entre checagem e uso | teste com renderizador malicioso que reescreve a seção depois de responder |
| Landlock (nenhum arquivo) | **AppContainer** sem capacidades: sem acesso a arquivos do usuário, rede ou registro de escrita | sondas: ler `%USERPROFILE%`, abrir socket, gravar em `%TEMP%` → negados |
| seccomp (`execve`, `mprotect` exec, `kill`) | *job object* com `ActiveProcessLimit=1` e `PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY` (sem filhos); políticas de mitigação: `ProhibitDynamicCode` (sem memória executável nova), `ExtensionPointDisable`, `ImageLoad` (sem DLL remota ou de baixo nível de integridade), `StrictHandleCheck` | sondas: `CreateProcess`, `VirtualAlloc(PAGE_EXECUTE_READWRITE)`, `OpenProcess` na GUI → negados |
| rlimits (AS 2 GiB, CPU 300 s, NOFILE 32) | limites do *job object*: `ProcessMemoryLimit` 2 GiB, `PerProcessUserTimeLimit` 300 s, `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` (o renderizador morre junto com a GUI) | sonda que aloca 3 GiB → morre |
| `PR_SET_NO_NEW_PRIVS`, higiene | token sem privilégios; ordem de DLLs com `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32 \| APPLICATION_DIR)` nos dois processos | inspeção do token na sonda |

A verificar cedo, antes de escrever o resto:
- se o poppler e o fontconfig do MSYS2 leem `C:\Windows\Fonts` de dentro do AppContainer;
- se alguma dependência (glib, cairo, pixman, freetype, poppler) pede memória executável nova
  sob `ProhibitDynamicCode`. Nenhuma deveria, mas só a sonda prova.

Nos dois casos a resposta vem da comparação de bitmap confinado × não confinado, a mesma que o
Linux já exige. Se algo exigir afrouxar, vira achado no radar, com causa investigada, e não vira
exceção silenciosa.

## Build e CI

- Toolchain: MSYS2 UCRT64 (`msys2/setup-msys2`, fixada por SHA) com `gtk4`, `libadwaita` e
  `poppler` do próprio MSYS2, e Rust `x86_64-pc-windows-gnu`. É o caminho documentado do gtk-rs
  para Windows.
- Job `windows` no `ci.yml`: compilar, rodar os testes portáveis (`protocolo`, `telemetria`,
  `render::javascript`), as sondas de confinamento do Windows e a comparação de bitmap. O
  `windows-latest` é Windows Server; um segundo job em `windows-11-arm` entra se esse runner
  estiver liberado para repositório privado (a confirmar no primeiro push).
- Pacote: pasta com `cps.exe`, `cps-render.exe` e as DLLs do MSYS2 que o `ldd` listar (copiadas
  pelo script, nunca à mão). Nada de `icon-theme.cache` (CI-HANDOFF).

## Instalador

- **Inno Setup**: assistente comum do Windows (avançar, avançar, concluir), instala por usuário em
  `%LOCALAPPDATA%\Programs\CountPDFSimple` **sem pedir administrador**, atalho no menu Iniciar,
  associação opcional com `.pdf` e desinstalador em "Aplicativos instalados". Alternativa: um
  `.zip` portátil.
- **Assinatura de código:** sem certificado, o SmartScreen mostra "O Windows protegeu o
  computador" nos primeiros downloads. Um certificado custa dinheiro e exige identidade
  verificada: **decisão do mantenedor**. Até lá, os arquivos são publicados com `SHA256SUMS`.

## Log de diagnóstico enviável

Separado da telemetria de uso (que registra nome de arquivo e fica só local). Regras:

- **Só eventos de funções críticas:**
  - versão e build do Windows (`RtlGetVersion`), arquitetura;
  - versões de GTK e poppler, renderizador do GTK escolhido, escala do monitor;
  - cada passo do confinamento, com ok ou código de erro (`GetLastError`/`HRESULT`);
  - início e fim do renderizador, código de saída;
  - erros do instalador.
- **Nunca:** nome ou caminho de arquivo (caminhos contêm o nome do usuário), nome do computador,
  nome do usuário, conteúdo do PDF, termos de busca, rede, identificadores de máquina.
- **Defesa em profundidade:** antes de gravar, um filtro substitui por `<…>` qualquer ocorrência
  de `%USERNAME%`, `%COMPUTERNAME%`, `%USERPROFILE%` e de letras de unidade seguidas de caminho.
  Teste de unidade com nomes acentuados e com espaços.
- **Arquivo local**, com rotação, em `%LOCALAPPDATA%\CountPDFSimple\diagnostico.log`.
- **Envio só por ação do usuário.** Botão "Relatar problema" (e uma página no fim do instalador
  se a instalação falhar):
  1. mostra o texto **inteiro** que será enviado, para o usuário ler;
  2. salva uma cópia na Área de Trabalho;
  3. abre o cliente de e-mail com `mailto:` para o endereço do mantenedor, já com assunto e
     instruções. O `mailto:` não anexa arquivos, então o usuário anexa a cópia salva (ou o texto
     vai no corpo, se for curto).

  Nada é enviado sozinho. O programa não abre conexão de rede nenhuma.
- O endereço de e-mail entra **só** no build Windows, por pedido explícito do mantenedor, e
  aparece na tela antes do envio.

## Etapas

1. **CI mínimo:** compilar os crates portáveis e a GUI no MSYS2; renderizador ainda sem
   confinamento, então nada é publicado.
2. **Transporte Windows:** pipe, `DuplicateHandle`, seção de memória com cópia validada, com os
   mesmos testes do protocolo.
3. **Confinamento Windows:** AppContainer, job object e mitigações, mais as sondas e a comparação
   de bitmap. **Só a partir daqui há binário utilizável.**
4. **Log de diagnóstico** com filtro e testes, e botão "Relatar problema".
5. **Instalador** Inno Setup, pacote e `release.yml` com Windows.
6. **Auditoria** nas oito camadas, como a de 12/12.

Nenhuma etapa publica binário antes da 3: renderizador sem confinamento não sai do CI.
