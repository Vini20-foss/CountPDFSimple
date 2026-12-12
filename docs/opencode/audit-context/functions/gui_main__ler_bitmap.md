<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/gui_main__ler_bitmap.md fixes: - deps: ../DOSSIER.md -->
## `ler_bitmap` em crates/gui/src/main.rs (L604-L625)

**Purpose:** receber o fd de um bitmap, conferir tamanho/selos, mapear e copiar os bytes. É
o caminho pelo qual pixels do renderizador entram na GUI.

**Inputs & Assumptions:**
- `fd` (`OwnedFd`): fd anexado à resposta, não confiável.
- `largura`, `altura`, `stride` (`u32`): da resposta; já validados pelo protocolo
  (`crates/protocolo/src/lib.rs:L365-L398`).
- Pré-condições verificadas: `metadata().len()` obtido (`L611-L614`); `F_GET_SEALS`
  (`L618`); `validar_bitmap` (`L619-L620`); `mmap` de leitura (`L621-L623`).
- Implícita: o fd é um objeto mapeável com tamanho estável; selos impedem mudança.
- Implícita: `tamanho` cabe em `usize` (64-bit).

**Outputs & Effects:**
- `Ok((Vec<u8>, u64))` com cópia do conteúdo e o tamanho real.
- `Err(String)` em `fstat`, selos, validação ou mapeamento; o fd é fechado ao sair por drop.
- Efeitos: cópia de até 256 MiB na memória da GUI.

**Block-by-Block:**

```rust
// L610-L617
let arquivo = std::fs::File::from(fd);
let tamanho = arquivo.metadata()?.len();
let owned = unsafe { OwnedFd::from_raw_fd(arquivo.into_raw_fd()) };
let mem = transporte::Memfd::de_fd(owned, tamanho as usize);
```
- **What:** descobre o tamanho real e reembala o fd como `Memfd`.
- **Why here:** o tamanho declarado não é confiável; `fstat` é a fonte de verdade.
- **Assumes:** `File::from`/`into_raw_fd` não fecham nem duplicam o fd no meio; o fd é
  regular/memfd para ter `metadata`.
- **Establishes:** `Memfd` com `len` real, ainda não validado.
- **Depended on by:** a validação.

```rust
// L618-L624
let selos = mem.selos()?;
validacao::validar_bitmap(largura, altura, stride, selos, tamanho)?;
let mapa = mem.mapear_para_leitura()?;
Ok((mapa.as_slice().to_vec(), tamanho))
```
- **What:** valida selos + tamanho/stride/dimensões, mapeia e copia.
- **Why here:** a ordem impede mapear um fd que não é imutável/tamanho esperado.
- **Assumes:** `selos()` falha em fd não selável; `validar_bitmap` cobre o resto.
- **Establishes:** `Vec` de exatamente `tamanho` bytes, pronto para a textura.
- **Depended on by:** `textura_memoria` (`L1221`, `L1365`).

**Cross-Function Dependencies:**
- Callees `Memfd::de_fd`, `Memfd::selos`, `Memfd::mapear_para_leitura`,
  `validacao::validar_bitmap`.
- Callers: handlers de `Tile` (`L1220`) e `Miniatura` (`L1364`).
- Shared state: nenhum; o fd é consumido.
- Invariant coupling: `tamanho` é o mesmo passado a `validar_bitmap` e usado para
  `Memfd.len`; a textura usa as dimensões da mensagem, não `tamanho`.

**Open Questions:**
- O `Vec` e a cópia interna de `glib::Bytes` duplicam o bitmap (ver `textura_memoria`). Para
  o teto de 256 MiB, o pico é relevante; não há limite agregado na GUI além do cache.
- Se `metadata()` de um fd não regular retornar tamanho 0, `validar_bitmap` rejeita por
  `tamanho != esperado`; o erro é genérico.
- Não verifica que o fd corresponde à página/tile pedidos; só o id no nível do worker.
