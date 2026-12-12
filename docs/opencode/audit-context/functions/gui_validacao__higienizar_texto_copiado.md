<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/audit-context/functions/gui_validacao__higienizar_texto_copiado.md fixes: - deps: ../DOSSIER.md -->
## `higienizar_texto_copiado` em crates/gui/src/validacao.rs (L40-L50)

**Purpose:** transformar os bytes do memfd num `String` seguro para a área de transferência,
removendo controles e controles bidirecionais. É a última validação antes de o texto do PDF
sair do domínio do renderizador.

**Inputs & Assumptions:**
- `bytes` (`&[u8]`): conteúdo do memfd de texto, até 4 MiB, não confiável.
- Pré-condição verificada: UTF-8 válido (`L41`).
- Implícita: remover controles é suficiente para o uso pretendido (copiar/colar).
- Implícita: a lista de bidi é a faixa `U+202A..=U+202E` e `U+2066..=U+2069` (`L45`).
- `nothing found` para: neutralizar zero-width (`U+200B`..`U+200D`, `U+2060`), BOM
  (`U+FEFF`), combining marks ou homoglifos; a função não trata esses casos.

**Outputs & Effects:**
- `Ok(String)` filtrado; `Err(Utf8)` se os bytes não forem UTF-8.
- Remove caracteres de controle C0/C1, exceto `\n`, `\r`, `\t`; remove os controles bidi
  listados.
- Não normaliza Unicode, não limita tamanho (já veio limitado), não altera o restante.

**Block-by-Block:**

```rust
// L41
let bruto = std::str::from_utf8(bytes).map_err(|_| ErroTexto::Utf8)?;
```
- **What:** valida UTF-8.
- **Why here:** `String` exige; sem isso o `chars()` seria inválido.
- **Assumes:** o produtor cortou em fronteira de caractere
  (`crates/render/src/servidor.rs:L379-L380`); a checagem é a rede de segurança.
- **Establishes:** `&str` válido.
- **Depended on by:** o filtro.

```rust
// L42-L48
let limpo: String = bruto.chars().filter(|&c| {
    let bidi = matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
    !bidi && (!c.is_control() || matches!(c, '\n' | '\r' | '\t'))
}).collect();
```
- **What:** mantém só caracteres não controles (com três exceções) e não bidi.
- **Why here:** evita que sequências de terminal/ANSI e overrides de direção sejam colados
  adiante como se fossem texto.
- **Assumes:** `char::is_control` cobre C0/C1; a faixa bidi é a relevante para spoofing de
  ordem visual.
- **Establishes:** texto sem controles e sem os overrides listados.
- **Depended on by:** `copiar_selecao` (`crates/gui/src/main.rs:L871`) e a exibição de
  resumo (`L1268-L1272`).

**Cross-Function Dependencies:**
- Callers: `ler_texto_selado` (`crates/gui/src/main.rs:L644-L646`).
- Callees: `std::str::from_utf8`.
- Shared state: nenhum.
- Invariant coupling: o texto higienizado é o que vai para `texto_selecionado` e para o
  clipboard; a contagem de caracteres é feita depois (`crates/gui/src/main.rs:L1267`).

**Open Questions:**
- O teste `L176-L186` mostra que `ESC` é removido mas o resto da sequência ANSI (`[31m`)
  permanece como texto. É o comportamento desejado?
- Zero-width e BOM não são removidos; podem afetar busca/cópia. Não há requisito escrito.
- O filtro não limita o número de caracteres; o limite de 4 MiB é de bytes.
