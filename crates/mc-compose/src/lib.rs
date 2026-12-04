//! # mc-compose — 作曲引擎
//!
//! 和声（[`harmony`]）、调色板（[`palette`]）、节奏库（[`rhythm`]）、声部生成（[`parts`]）、
//! 旋律（[`melody`]）、总控与需求解析（[`compose`]）、润色（[`polish`]）、
//! 指定音轨编辑（[`edit`]）与确定性随机数（[`rng`]）。

pub mod compose;
pub mod edit;
pub mod harmony;
pub mod melody;
pub mod palette;
pub mod parts;
pub mod polish;
pub mod rhythm;
pub mod rng;

pub use compose::{compose, parse_brief, ComposeReport, ComposeSpec};
pub use rng::Rng;
