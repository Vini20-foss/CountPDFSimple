<!-- @v:1.0 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/ux-audit.md fixes: - deps: docs/opencode/ux-brief.md -->
# Auditoria UX — estado em 11/12/2026

Evidência: código em `crates/gui/src/main.rs` e capturas da sessão de teste
(`/tmp/opencode/cps-painel2.png`, `sel-widget2.png`, `busca-final2.png`, `watchdog.png`).

## Acessibilidade

- [x] Contraste de texto: tema padrão do libadwaita; texto sobre fundo claro e escuro. **PASS**
- [ ] Foco visível e ordem lógica: o overlay da página estava focável (tab parava numa área invisível). **FAIL**
- [ ] Labels em inputs: campos usam só placeholder. **FAIL** (corrigido com rótulo acessível)
- [x] Teclado alcança ações principais (Ctrl+O/B/F/C, setas, PgUp/PgDn). **PASS**
- [x] Erros aparecem no rodapé com causa e ação implícita (reabrir). **PASS**

## Layout

- [x] Sem overflow horizontal em 1000×800; página rola. **PASS**
- [x] Fonte do corpo ≥ 14 px (tema). **PASS**
- [x] Alvos de mouse padrão do GTK (~34 px); desktop, não toque. **N/A para 44 px**
- [x] Painel lateral quebra para modo oculto em janela estreita? Não testado em 375 px (desktop). **NÃO VERIFICADO**

## Formulários e feedback

- [ ] Estado de envio/carregamento: só texto "renderizando…", sem indicador. **FAIL**
- [x] Erro claro: "renderizador encerrou … reabra o documento". **PASS**
- [x] Sem perda de dados em erro (documento pode ser reaberto). **PASS**

## Navegação e estados

- [ ] Empty state: área vazia sem CTA. **FAIL**
- [x] Estado atual visível (página + rodapé + miniatura azul). **PASS**
- [x] Loading sem layout shift? Texto no rodapé, sem spinner; leve shift. **FAIL**
- [x] Error state com ação (mensagem + Abrir no topo). **PASS** (CTA dedicado pendente)

## Conteúdo e confiança

- [x] Copy real, sem lorem. **PASS**
- [x] CTA principal claro ("Abrir"). **PASS**
- [x] Sem "AI slop". **PASS**

## Síntese

- **Score: 72/100**
- **Críticos:** nenhum de segurança; UX: foco invisível na página.
- **Altos:** empty state sem CTA; ausência de spinner de carregamento; controles de zoom ativos sem documento.
- **O que não foi verificado:** 375/768 px (app desktop), leitor de tela real, contraste medido em todos os temas.
- **Próximo passo mínimo:** estado vazio com "Abrir PDF", spinner no rodapé, desabilitar zoom sem documento,
  remover foco do overlay e dar rótulos acessíveis aos campos.

## Incremento 1 — implementado em 11/12/2026

Evidência: `/tmp/opencode/ux-vazio2.png` (estado vazio), `ux-titulo2.png` (leitor com
nome do arquivo na barra), código em `crates/gui/src/main.rs`.

| Achado | Correção | Estado |
|---|---|---|
| Foco invisível no overlay da página | `set_focusable(false)` | corrigido |
| Campos sem rótulo (só placeholder) | `update_property(Label(...))` em página e busca | corrigido |
| Empty state sem CTA | `adw::StatusPage` com “Abrir PDF”, pilha vazio/leitor | corrigido |
| Sem indicador de carregamento | `gtk::Spinner` no rodapé ligado a tiles/tamanhos pendentes | corrigido |
| Zoom ativo sem documento | zoom −/+/ajustar ficam insensíveis sem documento | corrigido |
| Janela sempre “CountPDFSimple” | título = nome do arquivo (truncado pela barra) | corrigido |
| “—” no rodapé vazio | rótulo de página vazio quando não há documento | corrigido |

Pendente de verificação visual: spinner em carregamento real é rápido demais nos PDFs
de teste (página pronta < 150 ms); a lógica é exercitada pelo estado pendente, não por
captura. Falta testar com leitor de tela real e medir contraste dos destaques.
