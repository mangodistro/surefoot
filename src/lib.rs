//! Minesweeper that never needs a guess, and can say why. The `surefoot` command is the
//! intended interface; this library exists so that the tests can reach the parts.

pub mod board;
pub mod count;
pub mod deal;
pub mod explain;
pub mod game;
#[cfg(test)]
mod oracle;
pub mod proof;
pub mod ui;
