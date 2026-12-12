<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/gui_main__textura_memoria.md fixes: - deps: ../DOSSIER.md -->
## `textura_memoria` em crates/gui/src/main.rs (L588-L602)

**Purpose:** transformar os bytes copiados do memfd numa textura GTK. É o último passo antes
de exibir o bitmap; não valida nada, apenas embala.

**Inputs & Assumptions:**
- `dados` (`&[u8]`): cópia do mapeamento, já validada por `validar_bitmap`
  (`L604-L625`).
- `largura`, `altura`, `stride` (`u32`): da resposta validada; `stride == largura*4`.
- Pré-condição implícita: `dados.len() == stride*altura`; o chamador garante via validação e
  cópia.
- Implícita: formato `B8g8r8a8Premultiplied` corresponde ao `ARgb32` pré-multiplicado do
  cairo (`crates/render/src/servidor.rs:L54-L60`).

**Outputs & Effects:**
- `gtk::gdk::MemoryTexture` que referencia o `glib::Bytes` criado a partir de `dados`.
- `glib::Bytes::from(dados)` copia os bytes; há uma segunda cópia em relação ao `Vec` do
  chamador (`L594`).

**Block-by-Block:**

```rust
// L594-L601
let bytes = gtk::glib::Bytes::from(dados);
gtk::gdk::MemoryTexture::new(largura as i32, altura as i32,
    MemoryFormat::B8g8r8a8Premultiplied, &bytes, stride as usize)
```
- **What:** cria os bytes imutáveis e a textura.
- **Why here:** GTK precisa de um buffer estável e de formato declarado; não há validação de
  formato além do que foi assumido.
- **Assumes:** `largura`/`altura` cabem em `i32`; o teto de 16384 garante; `stride` é o
  espaçamento de linha real.
- **Establishes:** textura do tamanho declarado.
- **Depended on by:** `Slot::mostrar` (`L278-L292`), miniaturas (`L1364-L1368`) e o cache
  (`L1225-L1229`).

**Cross-Function Dependencies:**
- Callees: `glib::Bytes::from`, `MemoryTexture::new` (GTK).
- Callers: `ler_bitmap` → handler de `Tile` (`L1220-L1221`), `Miniatura`
  (`L1364-L1365`); teste `L2342-L2345`.
- Shared state: nenhum.
- Invariant coupling: a textura é inserida no cache com um tamanho contado à parte
  (`largura*altura*4` saturating, `L1222-L1224`); o custo real inclui a cópia do `Bytes`.

**Open Questions:**
- O formato é uma premissa compartilhada entre renderizador e GUI; um cairo em big-endian
  produziria outra ordem. Não há checagem de endianness no protocolo: `nothing found`.
- `dados` já é uma cópia (`to_vec` em `ler_bitmap`, `L624`); `Bytes::from` copia de novo. O
  pico de memória para um tile de 16384² (256 MiB) pode ser ~512 MiB antes de o `Vec` cair.
- A textura pode ser maior que o tile nominal; `Slot::mostrar` usa as dimensões da textura
  para o `size_request` (`L287-L290`), então um tile grande se sobrepõe aos vizinhos.
