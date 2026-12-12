# Requisitos e compatibilidade

## Requisitos

| Componente | Mínimo | Por quê |
|---|---|---|
| Arquitetura | x86_64 ou aarch64 | o filtro seccomp é revisado por arquitetura; outras não compilam |
| Kernel | Landlock ABI ≥ 4 (Linux 6.7+) e seccomp | o renderizador se recusa a abrir documentos sem confinamento |
| GTK | 4.12 | `load_from_string` |
| libadwaita | 1.5 | `AlertDialog`, `AboutDialog` |
| poppler-glib | 21.12 | abrir documento por descritor (`from_fd`) |
| cairo, fontconfig | qualquer versão atual | rasterização e fontes |
| Rust (para compilar) | 1.99, edition 2024 | |

Para conferir o seu sistema:

```bash
uname -r                                  # versão do kernel
cat /sys/kernel/security/lsm              # deve conter "landlock"
pkg-config --modversion gtk4 libadwaita-1 poppler-glib
```

O renderizador pede ao Landlock **só os direitos que a ABI do kernel conhece**, então kernels com
ABI 4 a 8 também são aceitos.

## Distribuições testadas

Testadas em execução real pelo CI (GitHub Actions); a tabela vem do
[relatório do CI](../apendices/engenharia.md#relatórios).

| Ambiente | GTK / libadwaita / poppler | Resultado |
|---|---|---|
| Ubuntu 24.04, x86_64 | 4.14 / 1.5 / 24.02 | funciona; aviso de JavaScript incompleto (R-36) |
| Ubuntu 24.04, aarch64 | 4.14 / 1.5 / 24.02 | funciona; aviso de JavaScript incompleto (R-36) |
| Debian 13 (trixie) | 4.18 / 1.7 / 25.03 | funciona |
| Arch Linux | 4.24 / 1.10 / 26.11 | funciona |
| Flatpak, GNOME 51 (exploratório) | 4.24 / 1.10 / 26.11 | confinamento funciona dentro do sandbox |

Em todos os ambientes as sondas de fuga foram bloqueadas e a página renderizada com confinamento
saiu idêntica, byte a byte, à renderizada sem confinamento.

## O que ainda não foi verificado

- **Kernel com Landlock antigo real (ABI 4–6).** Os executores do GitHub usam kernel 7.0 (ABI 8);
  as ABIs mais antigas só foram testadas por simulação.
- **Wayland: arrastar para selecionar e copiar, e gesto de pinça**, além de uso diário em GNOME e
  KDE e de leitores de tela. O resto do Wayland é testado no CI (veja abaixo).

## Wayland e telas HiDPI

O Wayland é o alvo principal no Linux. A janela é nativa (`xdg_shell`, sem Xwayland) e o
`app_id` é `org.countpdfsimple.CPS`, igual ao arquivo `.desktop`, com ou sem D-Bus de sessão.

Em telas HiDPI e com escala fracionária (125 %, 150 %, 175 %, 200 %), a página é renderizada
direto na resolução física do monitor e alinhada à grade de pixels, então o texto fica tão nítido
quanto no próprio `cps-render`. Isso continua valendo depois de rolar e quando a janela vai para um
monitor de outra escala: a página é refeita na nova densidade, não esticada. No X11 a escala é
inteira (`GDK_SCALE`) e passa pelo mesmo código, mas não foi medida.

| Escala | Antes | Agora |
|---|---|---|
| 1 | 58 dB | 57–58 dB |
| 1,25 | 23 dB | 53–55 dB |
| 1,5 | 26 dB | 54–56 dB |
| 1,75 | — | 53 dB |
| 2 | 23 dB | 61 dB |

PSNR da captura de tela contra a referência na mesma escala, no sway, com os renderizadores do
GTK cairo, ngl e gl. Acima de ~45 dB a diferença é invisível; abaixo de 30 dB o texto fica
visivelmente borrado.

**Limitação de qualquer compositor:** se o tamanho da janela em pixels lógicos vezes a escala não
dá um número inteiro (por exemplo, uma tela de 1920 px a 175 %), o compositor reamostra a janela
inteira, e o texto perde um pouco de nitidez em todos os aplicativos.
