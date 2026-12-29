//! Stern SPIKE 1 firmware, ARM Linux execution and Node Bus emulation.
//! See PinMAME a979b50, src/spike1 and src/wpc/spike1.c.
#![forbid(unsafe_code)]

mod clock;
mod descriptors;
mod executable;
mod firmware;
mod games;
mod memory;
mod node_bus;
pub use node_bus::BusStats;
mod process;
pub mod update;

#[cfg(test)]
mod tests;

pub use firmware::Firmware;
pub use games::{Game, find, is_spike_set};
pub use process::{Process, Stop};
