//! Lado da GUI: recebe o memfd de áudio do `cps-voz` e monta o WAV que o GTK toca.
//!
//! A GUI só confia no que conferiu: os quatro selos (sem eles o tamanho pode mudar depois da
//! checagem), tamanho igual a `amostras × 2` e o teto de [`MAX_AMOSTRAS`]. Os bytes são copiados
//! para memória da GUI antes de qualquer uso; o cabeçalho WAV é escrito aqui, nunca vem de fora.

use std::os::fd::OwnedFd;

use crate::protocolo::{MAX_AMOSTRAS, TAXA};

/// Copia o PCM s16le de um memfd recebido, depois de conferir selos e tamanho.
pub fn receber_pcm(fd: OwnedFd, amostras: u32) -> Result<Vec<u8>, String> {
    if amostras == 0 || amostras > MAX_AMOSTRAS {
        return Err(format!("quantidade de amostras inválida: {amostras}"));
    }
    let (memfd, selos) =
        transporte::Memfd::de_fd_recebido(fd).map_err(|e| format!("memfd do áudio: {e}"))?;
    let exigidos = transporte::SELOS_BITMAP;
    if selos & exigidos != exigidos {
        return Err("memfd do áudio sem os selos exigidos".into());
    }
    let esperado = amostras as usize * 2;
    if memfd.tamanho() != esperado {
        return Err(format!(
            "memfd do áudio com {} bytes, esperado {esperado}",
            memfd.tamanho()
        ));
    }
    let mapa = memfd
        .mapear_para_leitura()
        .map_err(|e| format!("mapear áudio: {e}"))?;
    Ok(mapa.as_slice().to_vec())
}

/// WAV PCM 16 bits mono a [`TAXA`] Hz com o `pcm` dado (cabeçalho de 44 bytes).
pub fn wav(pcm: &[u8]) -> Vec<u8> {
    let dados = pcm.len() as u32;
    let mut v = Vec::with_capacity(44 + pcm.len());
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(36 + dados).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes()); // tamanho do bloco fmt
    v.extend_from_slice(&1u16.to_le_bytes()); // PCM
    v.extend_from_slice(&1u16.to_le_bytes()); // mono
    v.extend_from_slice(&TAXA.to_le_bytes());
    v.extend_from_slice(&(TAXA * 2).to_le_bytes()); // bytes por segundo
    v.extend_from_slice(&2u16.to_le_bytes()); // alinhamento do bloco
    v.extend_from_slice(&16u16.to_le_bytes()); // bits por amostra
    v.extend_from_slice(b"data");
    v.extend_from_slice(&dados.to_le_bytes());
    v.extend_from_slice(pcm);
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::fd::{AsFd, AsRawFd};

    fn memfd_com(bytes: &[u8], selar: bool) -> OwnedFd {
        let m = transporte::Memfd::criar(c"teste-audio", bytes.len()).unwrap();
        {
            let mut mapa = m.mapear_para_escrita().unwrap();
            mapa.as_mut_slice().unwrap().copy_from_slice(bytes);
        }
        if selar {
            m.selar().unwrap();
        }
        m.fd().as_fd().try_clone_to_owned().unwrap()
    }

    #[test]
    fn aceita_memfd_selado_com_tamanho_certo() {
        let pcm: Vec<u8> = (0..200u8).collect();
        let fd = memfd_com(&pcm, true);
        assert_eq!(receber_pcm(fd, 100).unwrap(), pcm);
    }

    #[test]
    fn recusa_sem_selos_tamanho_errado_ou_acima_do_teto() {
        let pcm = vec![1u8; 200];
        assert!(receber_pcm(memfd_com(&pcm, false), 100).is_err());
        assert!(receber_pcm(memfd_com(&pcm, true), 99).is_err());
        assert!(receber_pcm(memfd_com(&pcm, true), 101).is_err());
        assert!(receber_pcm(memfd_com(&pcm, true), 0).is_err());
        assert!(receber_pcm(memfd_com(&pcm, true), MAX_AMOSTRAS + 1).is_err());
    }

    #[test]
    fn recusa_descritor_que_nao_e_memfd() {
        let f = std::fs::File::open("/dev/null").unwrap();
        let fd: OwnedFd = f.into();
        assert!(fd.as_raw_fd() >= 0);
        assert!(receber_pcm(fd, 1).is_err());
    }

    #[test]
    fn cabecalho_wav_bate_com_o_formato_do_espeak() {
        let w = wav(&[0, 0, 1, 0]);
        assert_eq!(w.len(), 48);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(w[4..8].try_into().unwrap()), 40);
        assert_eq!(&w[8..16], b"WAVEfmt ");
        assert_eq!(u32::from_le_bytes(w[24..28].try_into().unwrap()), 22_050);
        assert_eq!(u16::from_le_bytes(w[34..36].try_into().unwrap()), 16);
        assert_eq!(&w[36..40], b"data");
        assert_eq!(u32::from_le_bytes(w[40..44].try_into().unwrap()), 4);
    }
}
