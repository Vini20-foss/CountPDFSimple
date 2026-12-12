<!-- @v:0.1 @h:cps1 @t:dominio @s:ativo @c:docs/seguranca-pdf.md fixes: - deps: docs/plano.md -->
# Segurança de conteúdo PDF — vetores e mitigações

Este documento mapeia o que um PDF pode tentar fazer **fora da renderização** e como o
CountPDFSimple neutraliza cada classe. Regra central: **não reescrevemos o PDF**. "Sanitizar" os
bytes não é fronteira de segurança — o parser continua parseando o arquivo, e um reescritor nosso
seria mais superfície de ataque. A fronteira é: semântica neutralizada + parser isolado + dados
validados + limites.

## Classes de ataque

| # | Vetor | O que é | Mitigação | Status |
|---|---|---|---|---|
| 1 | JavaScript (`/OpenAction`, `/AA`, `/Names/JavaScript`, ações de formulário) | script que um leitor poderia executar | o pipeline **não tem motor JS**; poppler-glib não executa ao renderizar; `has_javascript()` detecta e a GUI avisa | implementado (detecção + aviso) |
| 2 | `Launch` / `GoToR` / `SubmitForm` / `ImportData` / `ResetForm` | executar programa, abrir outro arquivo, enviar dados, resetar campos | nenhuma dessas ações é implementada; link não é seguido na v1 | implementado por ausência de caminho |
| 3 | URI (`http(s)`, `mailto`, `file:`, `javascript:`) | abrir destino externo | quando links entrarem: só `http(s)`/`mailto`, com diálogo mostrando a URL; aberto pelo portal OpenURI; `file:`/`javascript:`/desconhecido ignorados | planejado (links na fase 4/6) |
| 4 | Anexos embutidos / Portfolio | arquivo escondido no PDF | `n_attachments()` detecta, GUI avisa, nada é aberto; extração só na fase 6 por "Salvar como" explícito | implementado (detecção + aviso) |
| 5 | RichMedia / Movie / Sound / 3D / Flash legado | mídia com player embutido | nada disso é renderizado ou executado; sem plugin, sem Flash | implementado por ausência de caminho |
| 6 | XFA / AcroForm | formulário com cálculos e submit | v1 não preenche nem submete; apenas a aparência estática é rasterizada | implementado por escopo; detecção dedicada pendente |
| 7 | External stream / FileSpec (`F`, `UF`, `FS`) | ler arquivo do sistema durante a renderização | Landlock só permite fontes/poppler-data; qualquer outro caminho falha e o renderizador não abre o documento | implementado |
| 8 | Imagens (JPX/JBIG2/CCITT/predictors) | corrupção de memória ou bomba de descompressão no decodificador | corrupção fica contida no processo isolado; bombas batem em `RLIMIT_AS`, teto de pixels (16384), teto de bitmap (256 MiB) e timeout de 10 s | implementado; fuzz na fase 7 |
| 9 | Fontes embutidas (FreeType) | corrupção de memória no rasterizador | roda dentro do renderizador confinado; fontes do sistema só leitura | implementado; fuzz na fase 7 |
| 10 | Texto/metadados maliciosos | markup, control chars, homoglifos, URLs disfarçadas | texto é dado, nunca markup; UTF-8 e tamanho validados no contrato; GUI não interpreta; links mostram URL completa antes de abrir | implementado (contrato) |
| 11 | Objetos malformados, recursão, páginas em excesso | travar/consumir memória | tetos do contrato, rlimits, timeout; falha encerra o renderizador e a GUI oferece reabrir | implementado |
| 12 | Assinaturas digitais | falsa sensação de autenticidade | v1 não verifica assinatura e não afirma que o documento é autêntico | fora de escopo (v1) |

## Onde cada camada atua

```text
PDF hostil
   │  bytes
   ▼
[ renderizador ]  Landlock (só fontes/poppler-data)  ·  seccomp (sem socket/exec/ptrace)
   │              higiene (nondumpable, PDEATHSIG, rlimits, chdir /)
   │              poppler/cairo/FreeType  ← corrupção de memória fica aqui
   ▼  protocolo (frames ≤ 64 KiB, campos validados, ids casados)
[ GUI ]           bitmap: selos do memfd + tamanho + stride + dimensões
   │              ações: nenhuma é executada; anexos não abrem; links sob allowlist
   ▼
usuário
```

A detecção (`javascript`, `anexos`) serve para **avisar o usuário**, não como barreira: mesmo que a
detecção falhe, não existe caminho no código que execute JavaScript ou abra anexo.

## O que ainda falta

- Classificar o **tipo de ação** de cada link/anotação. A API de alto nível do poppler-rs não expõe
  `PopplerAction.action_type`; exige FFI mínima em `poppler-sys` no renderizador (radar R-14).
- Detectar **XFA** e mídia por anotação para avisar (hoje são ignorados sem aviso).
- Fuzz do decodificador do protocolo e do renderizador com corpus hostil (fase 7). O confinamento
  limita o dano, mas não substitui testar o motor.
- Nunca prometer "PDF limpo": o arquivo continua sendo entrada não confiável em toda abertura.
