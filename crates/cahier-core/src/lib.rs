//! Cœur de Cahier : modèle du document, édition, annulation, registre de commandes et format `.dpr`.
//!
//! Aucune dépendance graphique. Les contrats avec les autres crates sont décrits dans
//! `docs/contrats.md`.

pub mod assist;
pub mod autocorrect;
pub mod base64;
pub mod charter;
pub mod command;
pub mod edit;
pub mod emoji;
pub mod format;
pub mod id;
pub mod inline;
pub mod json;
pub mod math;
pub mod model;
pub mod position;
pub mod styles;
pub mod template;

pub use assist::{MathAssist, MathKey, PlainAssist};
pub use autocorrect::AutoCorrect;
pub use command::{Class, CommandError, Effect, Registry};
pub use edit::Editor;
pub use inline::Inline;
pub use math::{MathItem, MathNode, NodeKind, Seq};
pub use model::{Block, BlockKind, Document, Marks, ParProps, Section};
pub use position::{MathPos, MathStep, Pos, Selection};
