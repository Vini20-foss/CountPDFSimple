#include <espeak-ng/espeak_ng.h>
#include <stdio.h>
#include <string.h>
static long amostras = 0;
static int cb(short *wav, int n, espeak_EVENT *ev) { (void)wav; (void)ev; amostras += n; return 0; }
int main(int argc, char **argv) {
    espeak_ng_InitializePath(argv[1]);
    if (espeak_ng_Initialize(NULL) != ENS_OK) return 2;
    if (espeak_ng_InitializeOutput(ENOUTPUT_MODE_SYNCHRONOUS, 0, NULL) != ENS_OK) return 3;
    espeak_SetSynthCallback(cb);
    if (espeak_ng_SetVoiceByName(argv[2]) != ENS_OK) return 4;
    const char *t = argv[3];
    if (espeak_Synth(t, strlen(t) + 1, 0, POS_CHARACTER, 0, espeakCHARS_UTF8, NULL, NULL) != EE_OK) return 5;
    espeak_ng_Synchronize();
    fprintf(stderr, "amostras=%ld taxa=%d\n", amostras, espeak_ng_GetSampleRate());
    espeak_ng_Terminate();
    return 0;
}
