//! Atmel AT91 hardware for Whitestar sound boards and Stern SAM main boards.
//!
//! [`vpw_arm7`] provides the CPU. The two memory maps in [`board`] and [`sam`]
//! use the same [`peripherals`] register decoder.

pub mod board;
pub mod peripherals;
pub mod sam;
pub mod soc;

pub use board::Sound;
