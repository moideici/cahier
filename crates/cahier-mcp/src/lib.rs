//! Ce que le serveur MCP et l'application partagent : la lecture ciblée, les lots de
//! modifications et le canal local (`docs/mcp.md`). Le serveur lui-même est dans le binaire.

pub mod linear;
pub mod live;
pub mod ops;
pub mod view;

use serde_json::{Value, json};

/// Erreur rendue à l'assistant : `{code, message, op_index?, block?, current?, hint?}`.
#[derive(Clone, Debug)]
pub struct Error(pub Value);

impl Error {
    pub fn new(code: &str, message: impl Into<String>) -> Error {
        Error(json!({"code": code, "message": message.into()}))
    }

    pub fn with(mut self, key: &str, value: impl Into<Value>) -> Error {
        self.0[key] = value.into();
        self
    }

    pub fn code(&self) -> &str {
        self.0["code"].as_str().unwrap_or("")
    }
}

/// Sans code précis, c'est l'opération qui est refusée.
impl From<String> for Error {
    fn from(message: String) -> Error {
        Error::new("invalid_op", message)
    }
}
impl From<&str> for Error {
    fn from(message: &str) -> Error {
        Error::new("invalid_op", message)
    }
}

pub type Result<T> = std::result::Result<T, Error>;
