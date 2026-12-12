<!-- @v:1.0 @h:cps1 @t:dominio @s:ativo @c:docs/GUIA.md fixes: - deps: docs/ARQUITETURA.md, docs/PROCESSO.md -->
# CountPDFSimple — guia de uso

Versão 0.1.0 · estado em 11/12/2026: leitura, zoom, painel, ladrilhos, seleção/cópia, busca, instalação de usuário.
Projeto em `/home/error/opencode/CountPDFSimple`.

## 1. Requisitos

- Linux x86_64 ou aarch64 com Landlock (ABI ≥ 4, kernel 6.7+; aqui 10) e seccomp. O renderizador pede
  ao Landlock só os direitos que a ABI do kernel conhece.
- GTK ≥ 4.12, libadwaita ≥ 1.5, poppler-glib ≥ 21.12, cairo, fontconfig (Debian 13: 4.18/1.7/25.03).
- Rust ≥ 1.99 (edition 2024) para compilar; no Debian 13, o `rustc` do trixie-backports.

A instalação é no escopo do usuário (`~/.local`, sem root). Pacotes para Debian/Arch ainda não existem.

## 2. Instalar, compilar e abrir

Instalação no escopo do usuário (sem root), com `.desktop`, ícone e PDF padrão:

```bash
cd /home/error/opencode/CountPDFSimple
make install
xdg-mime default org.countpdfsimple.CPS.desktop application/pdf
```

Isso cria `~/.local/bin/cps`, `~/.local/libexec/countpdfsimple/cps-render`,
`~/.local/share/applications/org.countpdfsimple.CPS.desktop` e o ícone. O `cps` procura o
renderizador ao lado de si, no libexec gravado na compilação (`CPS_LIBEXECDIR`; o `make install` usa
`$(PREFIX)/libexec/countpdfsimple`, e pacotes usam `/usr/libexec/countpdfsimple` ou, no Flatpak,
`/app/libexec/countpdfsimple`), em `~/.local/libexec` e em `/usr/local/libexec`, nessa ordem.

- Abrir do gerenciador de arquivos ou `xdg-open arquivo.pdf` usa o PDF padrão.
- `~/.local/bin` pode não estar no `PATH` do terminal; use o caminho completo ou chame pelo menu.
- Reverter o padrão: `xdg-mime default org.pwmt.zathura-pdf-poppler.desktop application/pdf`.
- Remover a instalação: `make uninstall`.

Também é possível rodar sem instalar:

```bash
cargo build --release
./target/release/cps documento.pdf
```

O `cps` procura o `cps-render` **ao lado dele** (`target/release/cps-render`). Se o binário não
existir, a janela mostra “cps-render não encontrado”.

Formas de abrir um documento:

1. passar o caminho na linha de comando (acima);
2. botão **Abrir** no topo;
3. `Ctrl+O`.

Não há arrastar-e-soltar nem associação de arquivo do sistema nesta versão. A aplicação é de
instância única: uma segunda chamada ativa a janela já aberta.

O arquivo nunca é entregue por caminho ao renderizador: a GUI abre o descritor e o envia por
`SCM_RIGHTS`. PDFs com senha ainda **não** são suportados (o renderizador recusa e a GUI informa o
código do erro).

## 3. Navegação e rolagem contínua

As páginas ficam **empilhadas na mesma rolagem**. Rolar com a roda do mouse, com as setas
`↑`/`↓` ou arrastando com o botão esquerdo; `PgUp`/`PgDn` rolam uma tela. A página que estiver no
centro da janela vira a “página atual” no rodapé e no painel.

- **Campo `pág.`** no topo: clique, digite o número e `Enter`. O número existente é selecionado a
  cada clique, então digitar substitui. O salto rola até a página.
- **Setas** `←`/`→`: página anterior/próxima (salto).
- **`Home`/`End`**: primeira/última página.
- **Botões** de anterior/próxima no topo.
- **Painel lateral**: miniaturas numeradas; clicar numa miniatura rola até a página.

O rodapé mostra `página atual / total`.

## 4. Painel lateral

- Abrir/fechar: ícone à esquerda de “Abrir”, `Ctrl+B` ou `F9`.
- Cada miniatura é pedida **só quando a linha fica visível**; o painel lista até 2 000 páginas.
- A miniatura selecionada recebe a borda azul do `ListBox`; a página **exibida** recebe uma barra
  azul à esquerda (os dois destaques são distintos).

## 5. Zoom e deslocamento

O zoom **amplia o conteúdo** (re-renderiza na escala nova), não apenas estica uma imagem. Quando a
página fica maior que a janela, aparecem barras de rolagem.

- Botões `−` / `+` no topo.
- `Ctrl++` / `Ctrl+-`.
- `Ctrl` + roda do mouse.
- Botão “ajustar à largura”.
- **Arrastar com o botão esquerdo** sobre a página move o documento ampliado (cursor de mão).
- Faixa de zoom: 25% a 800%.

A visualização é feita em **ladrilhos de 512×512**: só o que está visível (mais uma margem) é
renderizado, e os ladrilhos ficam num cache em memória (LRU, teto de 192 MiB).

## 6. Atalhos

| Atalho | Ação |
|---|---|
| `Ctrl+O` | abrir PDF |
| `Ctrl+B` / `F9` | painel lateral |
| `Ctrl+F` | abrir painel e focar a busca |
| `Ctrl+C` | copiar texto selecionado |
| `Esc` | limpar seleção |
| `Ctrl++` / `Ctrl+-` | zoom |
| `Ctrl` + roda | zoom |
| `↑` / `↓` | rolar o documento |
| roda do mouse | rolar o documento |
| arrastar botão esquerdo | selecionar texto (modo mão desligado) |
| `Shift` + arrastar, modo mão ou botão do meio | mover documento |
| `←` / `→` | página anterior/próxima |
| `PgUp` / `PgDn` | rolar uma tela |
| `Home` / `End` | primeira/última página |
| botão direito | menu: Copiar / Limpar seleção |

Quando o foco está no campo de página, setas e `Home`/`End` editam o campo; o restante dos atalhos
continua funcionando. O menu “Atalhos” no canto direito repete esta lista.

## 7. Selecionar, copiar e buscar texto

### Selecionar

- Com o **modo mão desligado** (padrão), arraste com o **botão esquerdo** sobre o texto: um
  retângulo azul acompanha o gesto.
- Ao soltar, o texto da área é extraído pelo renderizador e validado (memfd selado + UTF-8);
  o rodapé mostra um resumo.
- `Esc` limpa a seleção. Um clique simples (sem arrastar) também limpa.

### Copiar

- `Ctrl+C`, o botão de copiar no topo, ou **botão direito → Copiar**.
- Se você apertar antes do texto chegar, a cópia acontece automaticamente quando ele chegar.
- O texto vai higienizado: caracteres de controle e overrides bidirecionais são removidos antes
  de tocar a área de transferência.

### Mover a página (quando a seleção está ativa)

- Segure `Shift` e arraste com o botão esquerdo, **ou**
- ative o **modo mão** (ícone de mouse no topo), **ou**
- arraste com o **botão do meio** — sempre move o documento.
- Com o modo mão ativado, o botão esquerdo volta a mover; desative para selecionar de novo.

### Busca textual

- Abra o painel lateral (`Ctrl+B`, `F9` ou o ícone) e digite no campo **Buscar no PDF…** no topo.
- A busca dispara ao digitar (pausa de 250 ms) ou com `Enter`; o ícone ✕ limpa.
- Páginas que contêm o termo ficam com **destaque âmbar** no menu lateral — diferente do destaque
  azul da página aberta — e o rótulo da miniatura mostra `pág. N • X achado(s)`.
- Clique numa página destacada para rolar até ela; na página, as ocorrências ganham retângulo
  âmbar sobre o texto.
- A busca é sem acentos/diacríticos e cobre uma página por pedido (cancelável: uma busca nova
  descarta a anterior). O termo nunca é gravado em disco.

## 8. Conteúdo ativo (JavaScript, anexos, mídia)

O leitor **não executa JavaScript** e não abre anexos. Ao abrir um documento com JavaScript ou
anexos embutidos, aparece um banner de aviso e nada é executado. Links ainda não são seguidos nesta
versão; quando forem, só página interna e `http(s)`/`mailto` com confirmação.

## 9. Limites e segurança

- Mensagem de protocolo: até 64 KiB; pixels sempre em memfd selado.
- Bitmap: até 16 384 px por lado e 256 MiB; páginas até 100 000; anexos até 10 000.
- Arquivo: até 512 MiB.
- O renderizador roda com Landlock (só lê fontes/fontconfig/poppler-data), sem rede, sem `exec`,
  sem `ptrace`, sem mudar permissões/dono/datas de arquivos (`chmod` & cia. negados no seccomp), com
  ambiente limpo (só `HOME`, locale, `XDG_*_HOME`, `FONTCONFIG_*`), rlimits e `PDEATHSIG`. O processo que interpreta o PDF não tem acesso a GPU.
- Página com lado acima de 16 384 pt não é renderizável: o pedido volta como erro de geometria e a
  busca devolve “resposta acima do teto” (código 6) sem derrubar o renderizador.
- Fuzz: decodificador (134 M execuções) e renderizador (833 mil) sem crash. O ASan não roda neste
  kernel (ASLR alto), então a campanha cobre pânico/SIGSEGV/timeout, não corrupção silenciosa.
- **Ainda não trate PDF de origem desconhecida como rotina sem cautela**: o confinamento limita o dano
  e o corpus hostil passa, mas a campanha contínua (libFuzzer com ASan) ainda falta.

Fechar a janela encerra o renderizador junto. Se o renderizador morrer, a GUI informa e a próxima
ação tenta abrir de novo.

## 10. Testes pesados

Campanhas longas (fuzz, corpus grande, mutação) **não** rodam no disco do sistema. Use o executor:

```bash
scripts/pesado.sh cargo +nightly fuzz run -s none decodificador -- -max_total_time=600
```

- aplica teto de memória (6 GiB, swap 0), CPU (400%), tarefas (512) e E/S (12 MB/s) via cgroup;
- um comando pesado por vez (`flock`);
- TMPDIR em `/run/media/error/Backup/Experimentos/countpdfsimple-tmp` (disco separado; recusa se
  estiver no mesmo dispositivo do projeto);
- offline por padrão (`CPS_NET=1` libera rede).
- Ajustes por `CPS_MEM`, `CPS_CPU`, `CPS_JOBS`, `CPS_IO_WRITE_MB`, `CPS_TMPDIR` etc.

## 11. Ferramentas de segurança

| Ferramenta | Para quê | Como |
|---|---|---|
| `cargo-audit` | vulnerabilidades conhecidas (RustSec) | `make audit` (`make security` roda audit + deny) |
| `cargo-deny` | licenças, fontes, avisos, duplicatas | `make deny` |
| `cargo-geiger` | inventário de `unsafe` (não é portão: sai 2 quando há unsafe) | `make unsafe-audit` |
| `cargo-mutants` | testes que realmente detectam bugs | `make mutants` |
| `cargo-fuzz` (libFuzzer) | pânico/crash em entrada hostil | `make fuzz` (via `pesado.sh`) |
| `miri` (nightly) | comportamento indefinido em Rust sem FFI | `make miri` (14 testes; proptests filtrados) |
| `clippy` / `rustfmt` | lints e formato | `make check` |

Componentes instalados em todos os toolchains: `clippy`, `rustfmt`, `llvm-tools-preview`, `rust-src`;
`miri` no nightly. Fuzz e corpus pesado só via `scripts/pesado.sh`, com TMPDIR no disco separado.

## 12. Telemetria local (modo sombra)

O aplicativo registra **o que você fez** — eventos, contagens e latências — para permitir avaliar o uso
real depois. Onde:

```bash
cat ~/.local/state/CountPDFSimple/telemetria.jsonl
```

- Arquivo local (`0600`, pasta `0700`), uma linha JSON por evento, sem rede; rotação/truncagem
  acima de ~2 MiB.
- **Nunca** registra conteúdo: nem o texto selecionado, nem o termo de busca, nem bytes do PDF,
  nem caminho completo. Só nome base do arquivo, tamanhos, páginas, durações e códigos de erro.
- Desligar: `CPS_TELEMETRIA=0` (nenhum arquivo é criado).

## 13. Problemas comuns

| Sintoma | Causa provável |
|---|---|
| “cps-render não encontrado” | binário movido sem o renderizador; reinstale com `make install` |
| `cps: command not found` no terminal | `~/.local/bin` fora do `PATH`; use `~/.local/bin/cps` |
| janela não abre | já existe uma instância (a segunda só ativa a primeira) |
| “documento recusado (código 1)” | PDF corrompido ou protegido por senha (ainda não suportado) |
| imagem em branco no zoom | ladrilho ainda chegando; aguarde ou role para forçar |
| `Ctrl+C` "sem seleção" | arraste primeiro com o botão esquerdo sobre o texto (modo mão desligado) |
| busca não destaca | termo muito longo (>256 B) ou documento sem ocorrências; veja o resumo no painel |
| telemetria sem arquivo | `CPS_TELEMETRIA=0` ativo, ou pasta de estado sem permissão |
| tipografia monoespaçada | configuração global do GTK (`gtk-font-name`), não é do leitor |
