//! Voz própria do Linux (camada 2 da leitura em voz alta).
//!
//! O texto sai da GUI para o `cps-voz`, um processo com o espeak-ng confinado como o
//! renderizador (Landlock só na pasta de dados da voz, seccomp sem rede nem `exec`). O áudio
//! volta como PCM s16le mono 22 050 Hz num memfd selado, que a GUI confere antes de tocar.
//! Plano e medições: `docs/opencode/plano-voz-camada2.md`.
//!
//! - [`protocolo`]: mensagens entre GUI e `cps-voz`, com limites duros dos dois lados.
//! - [`texto`]: limpeza e divisão do texto em trechos (GUI).
//! - [`audio`]: recebe o memfd e monta o WAV que o GTK toca (GUI).
//! - [`cliente`]: inicia e conversa com o `cps-voz` (GUI).
//! - [`escrita`]: idioma de cada trecho pela escrita Unicode (GUI).
//! - [`pacote`], [`manifesto`], [`instalacao`]: idiomas baixados à parte (`.cpsvoz`), conferidos
//!   pelo SHA-384 compilado antes de qualquer leitura (GUI e gerador).
//! - `motor` (feature `motor`): FFI do espeak-ng, só no `cps-voz`.
//!
//! Fora do Linux este crate é vazio: no Windows a voz é o SAPI (`gui/src/voz.rs`).

#![cfg(target_os = "linux")]
#![deny(unsafe_op_in_unsafe_fn)]

pub mod audio;
pub mod cliente;
pub mod escrita;
pub mod instalacao;
pub mod manifesto;
#[cfg(feature = "motor")]
pub mod motor;
pub mod pacote;
pub mod protocolo;
pub mod texto;
