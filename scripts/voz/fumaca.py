#!/usr/bin/env python3
"""Teste de fumaça do cps-voz INSTALADO: fala uma frase por idioma e confere o áudio.

Serve para conferir um pacote pronto (.deb, Arch, Flatpak, tarball) sem a interface: usa o
mesmo protocolo da GUI (crates/voz/src/protocolo.rs) por um socketpair SEQPACKET no fd 3, e o
áudio volta num memfd passado por SCM_RIGHTS. O cps-voz aplica o próprio confinamento
(higiene, Landlock, seccomp) antes de iniciar o motor, como no uso normal.

Uso: fumaca.py CPS_VOZ ESPEAK_NG_DATA [idioma ...]   (padrão: pt en)
Sai com 0 se cada idioma pedido devolver áudio plausível; 1 caso contrário.
Ex.: fumaca.py /usr/libexec/countpdfsimple/cps-voz /usr/share/countpdfsimple/voz/espeak-ng-data
"""
import array
import os
import socket
import struct
import subprocess
import sys

MAGICA, VERSAO, FALAR = 0x56, 1, 1
TAXA = 22050
IDIOMAS = {"pt": 1, "en": 2, "es": 3, "ru": 4, "zh": 5, "ar": 6, "hi": 7, "ko": 8, "ja": 9}
FRASES = {
    "pt": "Olá, este é um teste da voz interna.",
    "en": "Hello, this is a test of the built-in voice.",
    "es": "Hola, esta es una prueba de la voz interna.",
    "ru": "Привет, это проверка встроенного голоса.",
    "zh": "你好，这是内置语音的测试。",
    "ar": "مرحبا، هذا اختبار للصوت الداخلي.",
    "hi": "नमस्ते, यह आंतरिक आवाज़ का परीक्षण है।",
    "ko": "안녕하세요, 내장 음성 테스트입니다.",
    "ja": "こんにちは、内蔵音声のテストです。",
}
ERROS = {1: "pedido recusado", 2: "idioma não instalado", 3: "motor", 4: "áudio grande", 5: "interno"}


def falar(sock, idioma, texto):
    dados = texto.encode()
    sock.send(struct.pack("<BBBBH", MAGICA, VERSAO, FALAR, IDIOMAS[idioma], len(dados)) + dados)
    msg, fds, _, _ = socket.recv_fds(sock, 64, 1)
    try:
        if len(msg) != 8 or msg[0] != MAGICA or msg[1] != VERSAO:
            return f"resposta inválida: {msg!r}"
        tipo, codigo, amostras = msg[2], msg[3], struct.unpack("<I", msg[4:8])[0]
        if tipo == 2:
            return f"erro do cps-voz: {ERROS.get(codigo, codigo)}"
        if tipo != 1 or not fds:
            return "resposta de áudio sem memfd"
        tamanho = os.fstat(fds[0]).st_size
        pcm = os.pread(fds[0], tamanho, 0)
    finally:
        for fd in fds:
            os.close(fd)
    # PCM s16le mono: pelo menos 0,5 s e algum sinal (não só silêncio).
    if amostras < TAXA // 2:
        return f"áudio curto: {amostras} amostras"
    a = array.array("h")
    a.frombytes(pcm[: (len(pcm) // 2) * 2])
    pico = max((abs(x) for x in a), default=0)
    if pico < 1000:
        return f"áudio sem sinal (pico {pico})"
    return f"ok: {amostras / TAXA:.2f} s, pico {pico}"


def main():
    if len(sys.argv) < 3:
        print(__doc__, file=sys.stderr)
        return 2
    cps_voz, dados = sys.argv[1], os.path.realpath(sys.argv[2])
    idiomas = sys.argv[3:] or ["pt", "en"]
    pai, filho = socket.socketpair(socket.AF_UNIX, socket.SOCK_SEQPACKET)

    def no_filho():
        os.dup2(filho.fileno(), 3)  # dup2 deixa o fd 3 herdável

    proc = subprocess.Popen(
        [cps_voz, "--socket", "3", "--dados", dados],
        preexec_fn=no_filho,
        # close_fds roda DEPOIS do preexec_fn e fecharia o fd 3; a higiene do próprio cps-voz
        # fecha tudo acima de 3 antes de iniciar o motor.
        close_fds=False,
        env={},
    )
    filho.close()
    falhas = 0
    try:
        for idioma in idiomas:
            r = falar(pai, idioma, FRASES[idioma])
            ok = r.startswith("ok")
            falhas += not ok
            print(f"{'ok  ' if ok else 'FALHA'} {idioma}: {r}")
    finally:
        pai.close()
        try:
            proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            proc.kill()
    return 1 if falhas else 0


if __name__ == "__main__":
    sys.exit(main())
