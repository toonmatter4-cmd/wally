//! In-memory system audio loopback capture and pure DSP helpers (ported from Tally).
//! Never opens a microphone (`Direction::Render` only). Never writes audio to disk.

pub mod align;
pub mod convert;
pub mod level;
pub mod loopback;
pub mod ring_buffer;
pub mod wav;
