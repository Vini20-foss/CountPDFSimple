<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/confinamento_lib__landlock.md fixes: - deps: ../DOSSIER.md -->
## `landlock` em crates/confinamento/src/lib.rs (L366-L441)

**Purpose:** restringir o acesso do renderizador ao sistema de arquivos a leitura das fontes.
É a camada que limita o dano de um parser comprometido a caminhos de fonte.

**Inputs & Assumptions:**
- Nenhum parâmetro; lê `HOME` do ambiente (`L398`).
- Pré-condições verificadas: ABI ≥ 4 (`L376-L378`); criação do ruleset (`L386-L396`);
  `NO_NEW_PRIVS` (`L423-L427`); `restrict_self` (`L434-L439`).
- Implícita: kernel x86_64 com Landlock; máscara `FS_TODOS` cobre todos os direitos que o
  kernel conhece na ABI 10 (`L37`).
- Implícita: `RulesetAttr` com três campos e tamanho fixo é aceito pela ABI em uso
  (`L159-L164`, `L386-L392`). Só `scoped` é condicionado a ABI ≥ 6 (`L379`).
- Implícita: caminhos de fonte existem; `NotFound` é ignorado (`L411-L419`).
- Assumida: `open(O_PATH|O_CLOEXEC|O_DIRECTORY)` funciona antes do `restrict_self`.

**Outputs & Effects:**
- `Ok((abi, regras))`, onde `regras` é o número de diretórios efetivamente adicionados.
- `Err` em ABI < 4, falha de criação, regra com erro diferente de `NotFound`, falha de
  `NO_NEW_PRIVS` ou de `restrict_self`.
- Efeitos: processo não pode mais abrir caminhos fora das regras; direitos não concedidos
  ficam negados por padrão.

**Block-by-Block:**

```rust
// L368-L384
let abi = syscall(SYS_LANDLOCK_CREATE_RULESET, null, 0, VERSION);
if abi < 4 { return Err(...); }
let scoped = if abi >= 6 { 0b11 } else { 0 };
let attr = RulesetAttr { handled_access_fs: FS_TODOS, handled_access_net: 0b11, scoped };
```
- **What:** consulta o ABI e monta os atributos.
- **Why here:** a versão determina quais campos existem; `FS_TODOS` garante que direitos
  desconhecidos não fiquem implicitamente permitidos.
- **Assumes:** `handled_access_fs = (1<<17)-1` corresponde a todos os bits da ABI 10
  (`L37`, teste `L522-L534`); `handled_access_net = 0b11` sem regras de rede nega rede.
- **Establishes:** política “tudo de fs é tratado; só leitura é concedida”.
- **Depended on by:** `adicionar_regra` e `restrict_self`.

```rust
// L386-L396
let ruleset = syscall(SYS_LANDLOCK_CREATE_RULESET, &attr, size_of::<RulesetAttr>(), 0);
```
- **What:** cria o ruleset.
- **Why here:** precisa existir antes de receber regras.
- **Assumes:** o kernel aceita o tamanho de 24 bytes; ver a questão aberta sobre ABI 4/5.
- **Establishes:** fd de ruleset.
- **Depended on by:** regras e `restrict_self`.

```rust
// L398-L420
let home = env::var("HOME").unwrap_or_default();
let mut dirs = vec!["/usr/share/fonts", "/etc/fonts",
                    "/usr/share/fontconfig", "/usr/share/poppler"];
if !home.is_empty() { dirs.push(home/.cache/fontconfig); dirs.push(home/.config/fontconfig); }
for dir in &dirs {
    match adicionar_regra(ruleset, dir) {
        Ok(()) => regras += 1,
        Err(e) if e.kind() == NotFound => {}
        Err(e) => { close(ruleset); return Err(...); }
    }
}
```
- **What:** concede leitura de arquivo/diretório nos caminhos de fonte.
- **Why here:** poppler/cairo/fontconfig precisam desses arquivos; negar tudo degradaria o
  render (EP-CPS-03).
- **Assumes:** a lista é completa para qualquer configuração de fontes do usuário; caminhos
  ausentes podem ser ignorados sem prejuízo.
- **Establishes:** conjunto de caminhos legíveis; pode ser vazio.
- **Depended on by:** `restrict_self` e a capacidade de renderizar texto.

```rust
// L422-L440
prctl(PR_SET_NO_NEW_PRIVS, 1, ...)?;
let flags = if abi >= 7 { LANDLOCK_RESTRICT_SELF_LOG_NEW_EXEC_ON } else { 0 };
syscall(SYS_LANDLOCK_RESTRICT_SELF, ruleset, flags);
close(ruleset);
```
- **What:** ativa a política para o processo.
- **Why here:** `NO_NEW_PRIVS` é pré-requisito para `restrict_self` sem privilégio; o flag de
  log só existe em ABI ≥ 7.
- **Assumes:** o processo não tem privilégio que dispense NNP; a chamada não precisa de
  thread sync (Landlock é por thread — **não** há `TSYNC`).
- **Establishes:** a partir daqui, abertura de caminho é filtrada; fds já abertos continuam
  válidos.
- **Depended on by:** todo o parse do PDF e a leitura de fontes.

**Cross-Function Dependencies:**
- Callee `adicionar_regra` (`L336-L364`), que abre cada diretório com
  `O_PATH|O_CLOEXEC|O_DIRECTORY` e adiciona `READ_FILE|READ_DIR`
  (`L34`, `L38`, `L344-L347`).
- Callers: `aplicar` (`L468`).
- Shared state: política de segurança da thread principal; `seccomp` vem depois.
- Invariant coupling: sem `TSYNC`, uma thread criada antes herdaria ou não a política?
  Landlock é por thread, e a política é herdada por threads filhas criadas depois; nada
  garante que não exista thread antes (`nothing found`).

**Open Questions:**
- ABI 4/5 e `sizeof(RulesetAttr)`: se o kernel rejeitar o campo desconhecido com `E2BIG`, o
  renderizador não sobe nesses kernels. Não há teste nem fallback.
- `regras_leitura` pode ser 0 sem erro. Não há requisito mínimo nem sonda de que um caminho
  proibido é negado.
- Landlock não cobre o fd do PDF recebido por `SCM_RIGHTS` (não é aberto pelo processo) nem
  fds herdados. A premissa é que isso é intencional.
- `HOME` é lido do ambiente **depois** do `chdir`, mas antes de `restrict_self`; se o pai
  passou um `HOME` falso, as regras apontam para caminhos arbitrários. O valor não é
  validado.
- `handled_access_net` sem regras: a intenção é negar rede, mas o efeito depende da ABI
  suportar o campo; não há verificação de que a rede foi negada.
