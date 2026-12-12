<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/transporte_lib__Memfd_selar.md fixes: - deps: ../DOSSIER.md -->
## `Memfd::selar` em crates/transporte/src/lib.rs (L254-L261)

**Purpose:** aplicar os quatro selos que tornam o conteúdo imutável antes de entregá-lo à GUI.
É o que permite ao consumidor confiar que o tamanho e os bytes não mudam depois da checagem.

**Inputs & Assumptions:**
- `self` (`&Memfd`): fd criado com `MFD_ALLOW_SEALING` (`L184`).
- Pré-condição implícita: não há mapeamento gravável vivo. `F_SEAL_WRITE` falha com `EBUSY`
  se houver; o produtor derruba a superfície antes de selar e comenta isso
  (`crates/render/src/servidor.rs:L90`, `L98-L99`).
- Pré-condição implícita: o tamanho já é o final (`ftruncate` em `L193`).
- Nada verifica que os selos foram aplicados; `selar` só retorna o resultado do `fcntl`.

**Outputs & Effects:**
- `Ok(())` se `F_ADD_SEALS` aceitou `SHRINK|GROW|WRITE|SEAL`.
- `Err` do `fcntl` (p.ex. `EBUSY`, `EPERM`).
- Efeito: fd não pode mais encolher, crescer, ser escrito nem receber novos selos
  (`L162`).

**Block-by-Block:**

```rust
// L254-L261
let rc = unsafe { libc::fcntl(fd, libc::F_ADD_SEALS, SELOS) };
if rc != 0 { return Err(io::Error::last_os_error()); }
Ok(())
```
- **What:** aplica a máscara de quatro selos de uma vez.
- **Why here:** é a última operação antes de `enviar`; qualquer escrita posterior precisa ser
  impossível.
- **Assumes:** o fd é um memfd selável e não há mapeamento `PROT_WRITE` vivo.
- **Establishes:** conteúdo e tamanho imutáveis; `F_SEAL_SEAL` impede que o próprio produtor
  adicione selos depois.
- **Depended on by:** `validar_bitmap`/`validar_texto_memfd` na GUI
  (`crates/gui/src/validacao.rs:L72-L74`, `L32-L34`) e o mapeamento somente leitura.

**Cross-Function Dependencies:**
- Callees: `fcntl(F_ADD_SEALS)`.
- Callers: `bitmap` (`crates/render/src/servidor.rs:L99`), `bitmap_tile` (`L72`),
  `memfd_texto` (`L112`).
- Shared state: selos do inode.
- Invariant coupling: `SELOS_BITMAP` é o mesmo valor (`L327`); o consumidor exige superset
  (`r & exigidos == exigidos`, `L323`), então selos extras não quebram a checagem.

**Open Questions:**
- `F_SEAL_FUTURE_WRITE` não é usado; os quatro selos já impedem escrita por qualquer
  mapeamento novo, mas um mapeamento gravável pré-existente teria feito o `F_SEAL_WRITE`
  falhar. O código depende de o `cairo::ImageSurface` ser derrubado antes (`L90-L99`); se
  não for, `selar` retorna erro e a resposta vira `ERRO_BITMAP`.
- Não há verificação pós-selo (`selos()` é chamado só no consumidor e nos testes). A premissa
  “selou” é o retorno zero do `fcntl`.
