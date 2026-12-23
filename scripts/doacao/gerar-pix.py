#!/usr/bin/env python3
"""Gera o código Pix estático de doação e o QR Code mostrado em Sobre e na primeira abertura.

Uso (fora do build; precisa de `pip install "qrcode[png]"`):

    python3 scripts/doacao/gerar-pix.py

Escreve dados/doacao/pix-doacao.png e imprime o código "Pix copia e cola", que deve ser igual a
`doacao::PIX` em crates/gui/src/doacao.rs (o teste `codigo_pix_valido` confere chave e CRC).

Pix estático, sem valor fixo: quem doa escolhe o valor no app do banco. Chave aleatória: o
código não revela e-mail, telefone nem CPF. Formato: BR Code do Banco Central (EMV QRCPS-MPM).
"""
import os

import qrcode

CHAVE = "964c1623-a8cf-42b2-b596-fbd99cf09ec9"
NOME = "Vinchn Valentim Delgado"  # até 25 caracteres, sem acento
CIDADE = "Sao Paulo"  # até 15 caracteres, sem acento


def campo(tag: str, valor: str) -> str:
    return f"{tag}{len(valor):02d}{valor}"


def crc16(texto: str) -> str:
    """CRC-16/CCITT-FALSE, como pede o manual do BR Code."""
    c = 0xFFFF
    for b in texto.encode():
        c ^= b << 8
        for _ in range(8):
            c = ((c << 1) ^ 0x1021 if c & 0x8000 else c << 1) & 0xFFFF
    return f"{c:04X}"


def codigo() -> str:
    conta = campo("00", "br.gov.bcb.pix") + campo("01", CHAVE)
    p = (
        campo("00", "01")
        + campo("26", conta)
        + campo("52", "0000")
        + campo("53", "986")
        + campo("58", "BR")
        + campo("59", NOME)
        + campo("60", CIDADE)
        + campo("62", campo("05", "***"))
        + "6304"
    )
    return p + crc16(p)


if __name__ == "__main__":
    pix = codigo()
    raiz = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    q = qrcode.QRCode(error_correction=qrcode.constants.ERROR_CORRECT_M, box_size=8, border=4)
    q.add_data(pix)
    q.make(fit=True)
    q.make_image().save(os.path.join(raiz, "dados", "doacao", "pix-doacao.png"))
    print(pix)
