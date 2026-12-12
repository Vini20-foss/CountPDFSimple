# @v 1.0 · 2026-12-11
# @C 1.0 · 2026-12-11: gerador do ícone (verde = oficial; amarelo = alternativa guardada)
# Uso: python3 -I scripts/gerar_icone.py <pasta-saida>  → cps-verde.svg e cps-amarelo.svg
import sys
VARIANTES = {
  "verde": dict(tras="#0b5d3b", meio="#1f9d5c", frente1="#5fe39a", frente2="#22b86a",
                dobra="#b9f5d3", letra="#ffffff", sombra="#063b25", contorno="#0a4d31"),
  "amarelo": dict(tras="#b26b00", meio="#e5a50a", frente1="#ffe37a", frente2="#f5c211",
                  dobra="#fff4c2", letra="#3d2a00", sombra="#5c3a00", contorno="#8a5a00"),
}
def svg(v):
    c = VARIANTES[v]
    # Letras CPS como traços (independe de fontes); caixa y 62..86, centro x ~67.
    # Letras CPS como traços (independe de fontes). Caixa y 65..83, x 46..95, dentro da página
    # (34..106) com margem de 8+; centro óptico em x≈70.
    letras = (
      'M61.36,67.64 A9,9 0 1 0 61.36,80.36'               # C  (centro 55,74; r 9)
      ' M68,83 V65 H73 A5,5 0 0 1 73,75 H68'              # P  (haste x 68; bojo r 5)
      ' M93.9,67.25 A4.5,4.5 0 1 0 90,74 A4.5,4.5 0 1 1 86.1,80.75'  # S (centro x 90)
    )
    return f'''<?xml version="1.0" encoding="UTF-8"?>
<!-- @v 2.0 · 2026-12-11 · ícone CountPDFSimple ({v}): páginas sobrepostas + monograma CPS em traços -->
<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128" viewBox="0 0 128 128">
  <defs>
    <linearGradient id="frente" x1="0" y1="0" x2="0.35" y2="1">
      <stop offset="0" stop-color="{c['frente1']}"/>
      <stop offset="1" stop-color="{c['frente2']}"/>
    </linearGradient>
  </defs>
  <!-- sombra suave na base -->
  <ellipse cx="66" cy="117" rx="40" ry="5" fill="{c['sombra']}" opacity="0.25"/>
  <!-- páginas de trás, translúcidas: os tons se somam onde se cruzam -->
  <rect x="18" y="16" width="64" height="88" rx="10" fill="{c['tras']}" opacity="0.9"
        transform="rotate(-14 50 60)"/>
  <rect x="25" y="14" width="64" height="88" rx="10" fill="{c['meio']}" opacity="0.85"
        transform="rotate(-6 57 58)"/>
  <!-- página da frente com canto dobrado -->
  <path d="M44,18 H86 L106,38 V102 Q106,112 96,112 H44 Q34,112 34,102 V28 Q34,18 44,18 Z"
        fill="url(#frente)" stroke="{c['contorno']}" stroke-width="2" stroke-linejoin="round"/>
  <path d="M86,18 V31 Q86,38 93,38 H106 Z" fill="{c['dobra']}" stroke="{c['contorno']}"
        stroke-width="2" stroke-linejoin="round"/>
  <!-- linhas de texto do documento -->
  <rect x="44" y="34" width="30" height="5" rx="2.5" fill="{c['letra']}" opacity="0.55"/>
  <rect x="44" y="45" width="48" height="5" rx="2.5" fill="{c['letra']}" opacity="0.4"/>
  <!-- monograma CPS -->
  <path d="{letras}" fill="none" stroke="{c['letra']}" stroke-width="5"
        stroke-linecap="round" stroke-linejoin="round"/>
  <rect x="44" y="94" width="52" height="5" rx="2.5" fill="{c['letra']}" opacity="0.4"/>
</svg>
'''
import os
os.makedirs(sys.argv[1], exist_ok=True)
for v in VARIANTES:
    open(f"{sys.argv[1]}/cps-{v}.svg", "w").write(svg(v))
