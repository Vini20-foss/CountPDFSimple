#!/usr/bin/python3
"""Gera o PDF de exemplo (3 páginas A4) usado nas capturas de tela da documentação.

O conteúdo é ilustrativo: não são resultados medidos do projeto. Uso:
    python3 scripts/capturas_pdf.py   (grava exemplo.pdf no diretório corrente)
Requer python3-gi, python3-gi-cairo, gir1.2-pango-1.0 e as fontes DejaVu e URW base35.
"""
import cairo, gi
gi.require_version('Pango','1.0'); gi.require_version('PangoCairo','1.0')
from gi.repository import Pango, PangoCairo
W,H=595,842
s=cairo.PDFSurface('exemplo.pdf',W,H)
c=cairo.Context(s)
paginas=[
("Relatório técnico","Isolamento de processos em leitores de documentos",
 ["O código que interpreta um formato complexo é a maior superfície de ataque de um leitor. "
  "Separar a interface do interpretador permite aplicar ao segundo processo um conjunto mínimo de permissões.",
  "Neste relatório comparamos três camadas complementares: Landlock, que restringe o acesso ao sistema de arquivos; "
  "seccomp, que filtra chamadas de sistema; e a validação dos dados que voltam à interface.",
  "Cada camada é testada com sondas de fuga: tentativas deliberadas de ler arquivos do usuário, abrir conexões de rede "
  "ou executar outros programas a partir do processo confinado."]),
("1. Método","",
 ["As páginas são renderizadas em ladrilhos de 512 × 512 pixels e entregues em memória compartilhada selada, "
  "que o emissor não pode mais alterar depois de enviada.",
  "Medimos o tempo de renderização por página em quatro distribuições Linux e em duas arquiteturas, x86_64 e aarch64.",
  "A mesma página foi renderizada com e sem confinamento; os bitmaps foram comparados byte a byte."]),
("2. Resultados","",
 ["Em todas as execuções os bitmaps confinados foram idênticos aos de referência.",
  "Nenhuma sonda de fuga obteve sucesso: leitura de /etc/passwd, escrita em /tmp, criação de sockets e chamadas exec "
  "foram negadas ou encerraram o processo.",
  "O custo do confinamento ficou abaixo do ruído de medição."]),
]
for titulo,sub,pars in paginas:
    c.set_source_rgb(1,1,1); c.paint()
    c.set_source_rgb(0.15,0.35,0.75); c.rectangle(0,0,W,8); c.fill()
    y=70
    for texto,fonte,cor in [(titulo,"DejaVu Sans Bold 24",(0.1,0.1,0.1)),(sub,"DejaVu Sans 14",(0.35,0.35,0.35))]:
        if not texto: continue
        l=PangoCairo.create_layout(c); l.set_font_description(Pango.FontDescription(fonte)); l.set_width((W-120)*Pango.SCALE)
        l.set_text(texto,-1); c.set_source_rgb(*cor); c.move_to(60,y); PangoCairo.show_layout(c,l); y+=l.get_pixel_size()[1]+14
    y+=10
    for p in pars:
        l=PangoCairo.create_layout(c); l.set_font_description(Pango.FontDescription("Nimbus Roman 12")); l.set_width((W-120)*Pango.SCALE)
        l.set_justify(True); l.set_spacing(4*Pango.SCALE); l.set_text(p,-1); c.set_source_rgb(0.1,0.1,0.1); c.move_to(60,y); PangoCairo.show_layout(c,l); y+=l.get_pixel_size()[1]+14
    if titulo=="2. Resultados":
        # gráfico de barras simples
        x0,yb=90,y+200
        for i,(nome,v) in enumerate([("Ubuntu",0.62),("Debian",0.58),("Arch",0.55),("ARM",0.71)]):
            c.set_source_rgb(0.15,0.35,0.75); c.rectangle(x0+i*110,yb-v*180,60,v*180); c.fill()
            l=PangoCairo.create_layout(c); l.set_font_description(Pango.FontDescription("DejaVu Sans 10")); l.set_text(nome,-1)
            c.set_source_rgb(0.2,0.2,0.2); c.move_to(x0+i*110,yb+6); PangoCairo.show_layout(c,l)
    l=PangoCairo.create_layout(c); l.set_font_description(Pango.FontDescription("DejaVu Sans 9")); l.set_text(f"{paginas.index((titulo,sub,pars))+1}",-1)
    c.set_source_rgb(0.5,0.5,0.5); c.move_to(W/2,H-40); PangoCairo.show_layout(c,l)
    c.show_page()
s.finish(); print("ok")
