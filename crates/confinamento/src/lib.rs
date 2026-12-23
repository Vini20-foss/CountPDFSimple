//! Confinamento do renderizador.
//!
//! - **Linux** (`linux.rs`): o próprio renderizador se confina (higiene, Landlock, seccomp) antes
//!   do primeiro pedido.
//! - **Windows** (`windows.rs`): o confinamento vem de quem cria o processo (a GUI): AppContainer
//!   sem capacidades, job object com limites, mitigações e proibição de processos filhos, tudo
//!   aplicado antes da primeira instrução do renderizador. O renderizador só confere
//!   (`verificar`) e recusa servir se não estiver confinado.
//!
//! Tudo falha fechado. `unsafe` só na FFI, com `// SAFETY:`.

#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(windows)]
pub mod blindagem;
#[cfg(windows)]
pub mod instalacao;
#[cfg(windows)]
pub mod windows;
