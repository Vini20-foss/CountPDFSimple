<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/gui_main__ler_texto_selado.md fixes: - deps: ../DOSSIER.md -->
## `ler_texto_selado` em crates/gui/src/main.rs (L627-L646)

**Purpose:** receber o memfd de texto, conferir tamanho/selos, mapear, validar UTF-8 e
higienizar. É o caminho pelo qual texto do PDF entra na GUI e pode ir ao clipboard.

**Inputs & Assumptions:**
- `fd` (`OwnedFd`): fd anexado, não confiável.
- `declarado` (`u32`): `tamanho` da resposta, já ≤ 4 MiB pelo protocolo.
- Pré-condições verificadas: `metadata().len()` (`L629-L632`); `F_GET_SEALS`
  (`L636-L638`); `validar_texto_memfd` (`L639-L640`); `mmap` de leitura (`L641-L643`);
  UTF-8 + higienização (`L644-L646`).
- Implícita: o conteúdo é texto; a função não interpreta além de UTF-8.
- Nada garante que o texto corresponde à seleção do usuário; a correlação é por id em
  `tratar` (`L1246-L1250`).

**Outputs & Effects:**
- `Ok(String)` higienizado (pode ser vazio se todo o conteúdo for removido).
- `Err(String)` em `fstat`, selos, validação, mapeamento ou UTF-8 inválido.
- Efeitos: cópia de até 4 MiB; o fd é fechado no fim.

**Block-by-Block:**

```rust
// L628-L638
let arquivo = File::from(fd);
let tamanho_real = arquivo.metadata()?.len();
let owned = unsafe { OwnedFd::from_raw_fd(arquivo.into_raw_fd()) };
let mem = Memfd::de_fd(owned, tamanho_real as usize);
let selos = mem.selos()?;
```
- **What:** descobre tamanho e selos reais.
- **Why here:** o tamanho declarado é só uma alegação; o `fstat` é a verdade.
- **Assumes:** o fd é regular/memfd e tem metadata.
- **Establishes:** `Memfd` com tamanho real e selos lidos.
- **Depended on by:** a validação.

```rust
// L639-L646
validacao::validar_texto_memfd(declarado, selos, tamanho_real)?;
let mapa = mem.mapear_para_leitura()?;
validacao::higienizar_texto_copiado(mapa.as_slice())
```
- **What:** valida e converte em `String` limpo.
- **Why here:** a validação antes do mapa impede ler conteúdo mutável; a higienização é a
  última barreira antes do clipboard.
- **Assumes:** `validar_texto_memfd` compara declarado com real; a higienização cobre
  controles/bidi.
- **Establishes:** `String` válido e filtrado.
- **Depended on by:** `tratar` (`L1265-L1285`) e `copiar_selecao` (`L871`).

**Cross-Function Dependencies:**
- Callees `validacao::{validar_texto_memfd,higienizar_texto_copiado}`,
  `Memfd::{de_fd,selos,mapear_para_leitura}`.
- Callers: handler de `TextoSelecionado` (`L1265`).
- Shared state: nenhum; o fd é consumido.
- Invariant coupling: `declarado` é o `tamanho` da resposta e o mesmo passado ao validador;
  o tamanho real vem do kernel.

**Open Questions:**
- O texto higienizado pode ficar menor que o declarado; a GUI reporta `chars` do resultado
  (`L1267`), não bytes.
- Se `higienizar` falhar por UTF-8, o fd já foi mapeado e copiado; o erro é reportado sem
  exibir nada.
- Não há verificação de que o texto é da página/seleção correta além do id; ver `tratar`.
