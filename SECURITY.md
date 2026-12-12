# Política de segurança

## Versões com suporte

O projeto ainda não tem versão lançada. Correções de segurança vão para o branch `main`.

| Versão | Suporte |
|---|---|
| `main` | sim |
| 0.1.0 (não lançada) | via `main` |

## Como relatar uma vulnerabilidade

**Não abra issue pública** para falhas de segurança.

- Enquanto o repositório for privado, fale diretamente com o mantenedor (Vini20-foss) por um canal
  privado.
- Quando o repositório for público, use o relatório privado do GitHub: aba **Security →
  Report a vulnerability**.

Inclua, se possível:

- a versão (commit) e a distribuição, com a saída de `uname -r` e
  `pkg-config --modversion gtk4 libadwaita-1 poppler-glib`;
- um PDF ou passos mínimos que reproduzam o problema;
- o que você conseguiu fazer **além** do esperado (ler um arquivo, abrir rede, executar código,
  travar a interface…).

Você deve receber uma confirmação em até 7 dias. Pedimos que não divulgue a falha antes da
correção ou de 90 dias, o que vier primeiro.

## O que está no escopo

Interessam em especial:

- qualquer forma de o `cps-render` **sair do confinamento**: ler ou escrever arquivos fora das
  fontes, abrir rede, executar programas, sinalizar outros processos;
- qualquer forma de dados vindos do renderizador **comprometerem a interface** (`cps`): memória,
  área de transferência, execução;
- falhas na validação de memfd, protocolo ou tetos;
- conteúdo ativo (JavaScript, anexos, ações) que chegue a ser executado ou aberto.

Falhas de memória dentro do poppler, cairo ou FreeType que **ficam contidas** no renderizador são
bem-vindas, mas a correção depende dessas bibliotecas: relate também ao projeto correspondente.

## Fora do escopo

- Aviso de conteúdo ativo ausente em PDF **criptografado** cujo JavaScript esteja só dentro de
  object streams cifrados, quando o poppler da distribuição também não o detecta. O aviso é
  informativo: nada é executado.
- Ataques que exijam acesso prévio à conta do usuário (o renderizador roda com o mesmo usuário).
- O modo de depuração `cps-render --png`, que **não** aplica confinamento e não é usado pela
  interface.

## Modelo de ameaças

Veja [Modelo de segurança](docs/manual/src/seguranca/modelo.md) e
[Vetores de ataque em PDF](docs/manual/src/seguranca/vetores.md).
