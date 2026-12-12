<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/render_servidor__memfd_texto.md fixes: - deps: ../DOSSIER.md -->
## `memfd_texto` em crates/render/src/servidor.rs (L103-L114)

**Purpose:** colocar bytes de texto selecionado num memfd selado. É o único caminho de texto
do renderizador para a GUI.

**Inputs & Assumptions:**
- `bytes` (`&[u8]`): fatia UTF-8 do texto selecionado, já cortada em fronteira de caractere e
  ≤ `MAX_TEXTO_SELECIONADO_BYTES` (`L379-L380`).
- Pré-condição implícita: `bytes` não é vazio; o chamador só chama quando `!fatia.is_empty()`
  (`L381-L389`).
- Implícita: o texto é UTF-8 válido porque veio de `String` (`L375-L378`).
- Implícita: `bytes.len()` cabe em `usize` e em `off_t` (≤ 4 MiB).

**Outputs & Effects:**
- `Ok(Memfd)` com exatamente `bytes.len()` bytes, selado.
- `Err` de criação/mapeamento/selo; `Err(other)` se o mapeamento não permitir escrita
  (`L107-L109`).
- Não interpreta o texto; só copia.

**Block-by-Block:**

```rust
// L104-L111
let mem = Memfd::criar(c"texto", bytes.len())?;
let mut mapeamento = mem.mapear_para_escrita()?;
let destino = mapeamento.as_mut_slice()
    .ok_or_else(|| io::Error::other("mapeamento de texto sem escrita"))?;
destino.copy_from_slice(bytes);
```
- **What:** cria, mapeia e copia os bytes.
- **Why here:** o mapeamento é derivado do memfd; a cópia é a única escrita.
- **Assumes:** `destino.len() == bytes.len()`; `Memfd::criar` usou o mesmo `len`, então
  `copy_from_slice` não entra em pânico.
- **Establishes:** conteúdo idêntico ao texto selecionado.
- **Depended on by:** `selar` e a resposta `TextoSelecionado`.

```rust
// L112-L113
mem.selar()?;
Ok(mem)
```
- **What:** sela e devolve.
- **Why here:** o mapeamento sai de escopo no fim do bloco, então não há escrita viva.
- **Assumes:** `Mapeamento` é dropado antes do `selar` (fim do bloco interno, `L105-L111`).
- **Establishes:** texto imutável.
- **Depended on by:** a validação da GUI (`crates/gui/src/validacao.rs:L25-L36`).

**Cross-Function Dependencies:**
- Callers: braço `SelecionarTexto` (`L389-L395`).
- Callees: `Memfd::criar`/`mapear_para_escrita`/`selar`.
- Shared state: nenhum.
- Invariant coupling: o tamanho declarado na resposta é `fatia.len() as u32` (`L401`); a GUI
  compara com o `fstat` (`crates/gui/src/main.rs:L627-L645`).

**Open Questions:**
- `copy_from_slice` entraria em pânico se os comprimentos divergissem; hoje não divergem,
  mas a garantia é local (`bytes.len()` passado duas vezes). Um chamador futuro que usasse
  `Memfd::de_fd` com `len` diferente quebraria a premissa.
- O texto não é normalizado nem revalidado como UTF-8 aqui; a origem é `String`, então o
  contrato é do chamador.
