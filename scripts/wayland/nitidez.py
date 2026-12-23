#!/usr/bin/python3
"""Compara a página como aparece na tela com a renderização de referência na mesma escala.

Numa saída Wayland com escala S, um leitor nítido mostra a página com 1 pixel físico por pixel
renderizado: a captura (grim, em pixels físicos) deve bater com `cps-render --png 0 --escala S`.
Se a página foi renderizada em pixels lógicos e ampliada, ou desenhada fora da grade de pixels
físicos (meio pixel), o texto fica borrado e a diferença sobe.

Alinhamento: correlação cruzada (FFT) das máscaras de pixels escuros (texto), de modo que a
página pode estar em qualquer posição (centralizada, rolada, parcialmente coberta). A área
comparada é a parte da página visível na vista de rolagem: começa e termina onde o fundo ao
lado da página deixa de ter a cor do fundo (barra de título, barra de status).

Uso:
    nitidez.py captura.png referencia.png [--limite-psnr 40]
Imprime diferença média, PSNR e fração de pixels de borda; sai 1 se o PSNR ficar abaixo do limite.
"""
import argparse
import sys

import numpy as np
from PIL import Image


def mascara_escura(img):
    return (img.mean(axis=2) < 128).astype(np.float32)


def alinhar(cap, ref):
    """Deslocamento (dx, dy) tal que ref[y, x] ≈ cap[y + dy, x + dx]."""
    h = cap.shape[0] + ref.shape[0]
    w = cap.shape[1] + ref.shape[1]
    fc = np.fft.rfft2(mascara_escura(cap), s=(h, w))
    fr = np.fft.rfft2(mascara_escura(ref), s=(h, w))
    corr = np.fft.irfft2(fc * np.conj(fr), s=(h, w))
    dy, dx = np.unravel_index(int(np.argmax(corr)), corr.shape)
    if dy > cap.shape[0]:
        dy -= h
    if dx > cap.shape[1]:
        dx -= w
    return int(dx), int(dy), float(corr.max())


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("captura")
    ap.add_argument("referencia")
    ap.add_argument("--limite-psnr", type=float, default=40.0)
    a = ap.parse_args()

    cap = np.asarray(Image.open(a.captura).convert("RGB")).astype(float)
    ref = np.asarray(Image.open(a.referencia).convert("RGB")).astype(float)
    dx, dy, pico = alinhar(cap, ref)
    if pico < 500:
        print("página não encontrada na captura (pouco texto em comum com a referência)")
        return 1

    # Retângulo da página na captura, recortado à tela.
    cx0, cy0 = max(dx, 0), max(dy, 0)
    cx1 = min(dx + ref.shape[1], cap.shape[1])
    cy1 = min(dy + ref.shape[0], cap.shape[0])
    # Área visível na vista de rolagem: o fundo à esquerda da página tem cor uniforme; acima e
    # abaixo dela estão a barra de título e a de status.
    xf = cx0 - 8
    if xf >= 0:
        meio = (cy0 + cy1) // 2
        fundo = cap[meio, xf]
        y = meio
        while y > cy0 and np.abs(cap[y - 1, xf] - fundo).sum() <= 12:
            y -= 1
        topo = y
        y = meio
        while y < cy1 - 1 and np.abs(cap[y + 1, xf] - fundo).sum() <= 12:
            y += 1
        cy0, cy1 = topo, y + 1
    if cx1 - cx0 < 64 or cy1 - cy0 < 64:
        print("página quase fora da tela")
        return 1
    c = cap[cy0:cy1, cx0:cx1]
    r = ref[cy0 - dy:cy1 - dy, cx0 - dx:cx1 - dx]
    dif = np.abs(c - r).mean()
    mse = ((c - r) ** 2).mean()
    psnr = float("inf") if mse == 0 else 10 * np.log10(255.0 ** 2 / mse)
    cinza = lambda m: ((m.mean(axis=2) > 40) & (m.mean(axis=2) < 215)).mean()
    print(f"região {cx1 - cx0}x{cy1 - cy0} px em ({cx0},{cy0}); diferença média {dif:.2f}; "
          f"PSNR {psnr:.1f} dB; pixels de borda tela/ref {cinza(c):.4f}/{cinza(r):.4f}")
    if psnr < a.limite_psnr:
        print(f"FALHA: PSNR {psnr:.1f} dB < {a.limite_psnr} dB (texto não está nítido nesta escala)")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
