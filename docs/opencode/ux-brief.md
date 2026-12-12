<!-- @v:1.0 @h:cps1 @t:dominio @s:ativo @c:docs/opencode/ux-brief.md fixes: - deps: docs/manual/src/SUMMARY.md -->
# UX Brief — leitor CountPDFSimple

## Produto

- **O que é:** leitor de PDF desktop (GTK4/libadwaita) com renderizador poppler isolado.
- **Público:** usuário Linux/KDE que lê PDFs técnicos no dia a dia; valoriza confinamento e previsibilidade.
- **Trabalho principal:** abrir → ler/rolar/zoom → encontrar (busca/miniaturas) → selecionar e copiar.
- **Sucesso:** abrir um PDF em segundos, navegar sem travar, achar um termo e copiar um trecho sem surpresa.

## Telas e fluxos

| Tela | Objetivo | Entrada | Saída | Estados |
|---|---|---|---|---|
| Janela vazia | iniciar | abrir app | escolher arquivo | vazio |
| Leitor | ler/navegar | PDF aberto | página, zoom, seleção | loading (preparando página), sucesso, erro de renderizador |
| Painel lateral | buscar e pular | Ctrl+B/Ctrl+F, busca | navegação/destaques | vazio (sem termo), buscando, com achados, sem achados |
| Menu contextual | copiar | botão direito | texto no clipboard | sem seleção / com seleção |

## Conteúdo real

- Nome do arquivo, "página N de M", contagens de achados, mensagens de erro do renderizador.
- Placeholders: nenhum lorem; textos em português.

## Marca e tokens

- Cores: acento azul `#3584e4` (página atual/seleção) e âmbar `#f5c211` (achados).
- Fonte: do sistema (libadwaita); não sobrescrever.
- Componentes: `adw::HeaderBar`, `adw::Banner`, `adw::StatusPage`, `ListBox`.
- O que **não** mudar: tema do sistema, atalhos existentes, isolamento do renderizador.

## Acessibilidade

- Rótulos acessíveis nos campos (página e busca), tooltips nos botões de ícone.
- Foco visível e ordem de tabulação; nada de foco em área de página inteira.
- Contraste: texto sobre fundo claro/escuro do tema; destaques são fundo, não texto.

## Critério de aceitação

- Abrir com PDF e sem PDF; estados vazio, carregando e erro visíveis.
- Controles sem documento ficam desabilitados (sem ação silenciosa).
- Nenhum layout shift ao alternar spinner; nada de texto cortado em 1000×800.
- Evidência: capturas antes/depois e `make check`.
