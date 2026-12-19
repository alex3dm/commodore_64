#![forbid(unsafe_code)]

//! Ядро эмулятора Commodore 64.
//!
//! Здесь живёт вся машина: процессор, память, VIC-II, SID, CIA, дисковод.
//! Крейт не зависит от GUI и внешних крейтов.

pub mod bus;
pub mod cia;
pub mod cpu;
pub mod cart;
pub mod d64;
pub mod drive;
pub mod gcr;
pub mod iec;
pub mod framebuffer;
pub mod joystick;
pub mod keyboard;
pub mod memory;
pub mod roms;
pub mod sid;
pub mod system;
pub mod tape;
pub mod via6522;
pub mod vic;
