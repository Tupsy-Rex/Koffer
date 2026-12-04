pub mod entry;
pub mod freearc;
pub mod compare;
pub mod hashing;
pub mod log;
pub mod job;
pub mod ops;
pub mod search;
pub mod sevenzip;
pub mod tarfmt;
pub mod undo;
pub mod util;
pub mod zipfmt;

#[cfg(test)]
mod fuzz;
#[cfg(test)]
mod tests;
