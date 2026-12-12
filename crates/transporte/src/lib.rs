//! Transporte GUI ⇄ renderizador.
//!
//! - **Linux** (`linux.rs`): `socketpair` SEQPACKET, passagem de fd por `SCM_RIGHTS` e `memfd`
//!   selado para os pixels.
//! - **Windows** (`windows.rs`): pipes anônimos com quadros de tamanho limitado, handles movidos
//!   pela GUI (*broker*) com `DuplicateHandle`, e seções de memória copiadas antes de validar
//!   (`docs/opencode/windows-plano.md`, "Transporte Windows").
//!
//! Em qualquer outro sistema o crate fica vazio: quem depende dele não tem como abrir documento
//! (falha fechada).
//!
//! `unsafe` só onde a chamada de sistema exige; cada bloco tem `// SAFETY:`.

#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;
