//! A senha que espera na memória da janela: durante a impressão, para religar o renderizador se ele
//! cair, e enquanto a tela de opções da apresentação está aberta. No Windows ela espera cifrada por
//! `CryptProtectMemory`, com uma chave que o sistema guarda e que só vale neste processo; aberta, só
//! existe no instante do uso (R-70). No Linux espera como está, numa [`Senha`] que zera ao sair.

use protocolo::Senha;

pub struct SenhaGuardada(Forma);

enum Forma {
    /// Linux, ou a cifra não funcionou (a falha vai para o relato de problema).
    Aberta(Senha),
    #[cfg(windows)]
    Cifrada {
        /// Múltiplo do bloco da cifra; os bytes depois de `tamanho` são enchimento.
        bytes: Vec<u8>,
        tamanho: usize,
    },
}

impl SenhaGuardada {
    #[cfg(not(windows))]
    pub fn nova(senha: Senha) -> Self {
        SenhaGuardada(Forma::Aberta(senha))
    }

    #[cfg(windows)]
    pub fn nova(senha: Senha) -> Self {
        use windows_sys::Win32::Security::Cryptography::{
            CRYPTPROTECTMEMORY_BLOCK_SIZE, CRYPTPROTECTMEMORY_SAME_PROCESS, CryptProtectMemory,
        };
        let tamanho = senha.len();
        let bloco = CRYPTPROTECTMEMORY_BLOCK_SIZE as usize;
        let mut bytes = vec![0u8; tamanho.max(1).next_multiple_of(bloco)];
        bytes[..tamanho].copy_from_slice(senha.como_str().as_bytes());
        // SAFETY: buffer nosso, do tamanho informado, múltiplo do bloco exigido.
        let ok = unsafe {
            CryptProtectMemory(
                bytes.as_mut_ptr().cast(),
                bytes.len() as u32,
                CRYPTPROTECTMEMORY_SAME_PROCESS,
            )
        } != 0;
        if !ok {
            zeroize::Zeroize::zeroize(&mut bytes);
            crate::instalacao::anotar_falha("cifra da senha em espera");
            return SenhaGuardada(Forma::Aberta(senha));
        }
        SenhaGuardada(Forma::Cifrada { bytes, tamanho })
    }

    /// A senha pronta para uso; quem chama a solta (e zera) logo depois. `None` se o Windows não
    /// a decifrou.
    pub fn abrir(&self) -> Option<Senha> {
        match &self.0 {
            Forma::Aberta(senha) => Some(senha.clone()),
            #[cfg(windows)]
            Forma::Cifrada { bytes, tamanho } => {
                use windows_sys::Win32::Security::Cryptography::{
                    CRYPTPROTECTMEMORY_SAME_PROCESS, CryptUnprotectMemory,
                };
                let mut aberta = zeroize::Zeroizing::new(bytes.clone());
                // SAFETY: cópia nossa, com o mesmo tamanho e a mesma opção usados ao cifrar.
                let ok = unsafe {
                    CryptUnprotectMemory(
                        aberta.as_mut_ptr().cast(),
                        aberta.len() as u32,
                        CRYPTPROTECTMEMORY_SAME_PROCESS,
                    )
                } != 0;
                if !ok {
                    return None;
                }
                let texto = std::str::from_utf8(&aberta[..*tamanho]).ok()?;
                Some(Senha::nova(texto.to_owned()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volta_igual_em_qualquer_tamanho() {
        for texto in [
            "",
            "a",
            "quinze letras..",
            "dezesseis letras",
            "ação ñ ü",
            &"x".repeat(1024),
        ] {
            let g = SenhaGuardada::nova(Senha::nova(texto.to_owned()));
            for _ in 0..2 {
                assert!(g.abrir().is_some_and(|s| s.como_str() == texto));
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn espera_cifrada_no_windows() {
        let texto = "senha inventada para o teste";
        let g = SenhaGuardada::nova(Senha::nova(texto.to_owned()));
        let Forma::Cifrada { bytes, .. } = &g.0 else {
            panic!("ficou aberta");
        };
        for parte in texto.as_bytes().windows(4) {
            assert!(!bytes.windows(4).any(|b| b == parte), "trecho legível");
        }
    }
}
