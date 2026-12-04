//! # mc-core — Music Composer III 内核
//!
//! 乐理表（[`theory`]）、数据模型（[`model`]）、校验（[`validate`]）与格式转换（[`convert`]）。
//! 本 crate 没有 IO，也没有随机性，是作曲、和声、Agent 与主机共同的基座。
//!
//! 时间单位约定：
//! * 工程格式：tick，`PPQ = 480`
//! * 乐谱 v3：四分音符拍（`musical`）或秒（`absolute`）

pub mod convert;
pub mod markdown;
pub mod model;
pub mod models;
pub mod pitchmap;
pub mod theory;
pub mod timbres;
pub mod validate;
pub mod zip;

pub use convert::{diff_projects, ApplyReport, MetaChanges, ProjectChanges};
pub use model::{Clip, Event, Note, Project, Score, ScoreTrack, Track};
pub use validate::{Issue, ValidationError};
