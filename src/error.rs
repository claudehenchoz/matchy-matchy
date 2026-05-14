//! Single error type the WASM surface returns. Conversions to `JsValue`
//! let `#[wasm_bindgen]` functions use `Result<_, MatchyError>` directly.

use thiserror::Error;
use wasm_bindgen::JsValue;

#[derive(Error, Debug)]
pub enum MatchyError {
    #[error("no store loaded — call beginParse + finishParse or loadStore first")]
    NoStore,
    #[error("parse error: {0}")]
    Parse(String),
    #[error("serialization error: {0}")]
    Serde(String),
    #[error("invalid column index {col} (CSV has {total} columns)")]
    ColumnOutOfRange { col: usize, total: usize },
}

impl From<MatchyError> for JsValue {
    fn from(e: MatchyError) -> Self {
        JsValue::from_str(&e.to_string())
    }
}

impl From<serde_wasm_bindgen::Error> for MatchyError {
    fn from(e: serde_wasm_bindgen::Error) -> Self {
        MatchyError::Serde(e.to_string())
    }
}

impl From<postcard::Error> for MatchyError {
    fn from(e: postcard::Error) -> Self {
        MatchyError::Serde(e.to_string())
    }
}

impl From<csv::Error> for MatchyError {
    fn from(e: csv::Error) -> Self {
        MatchyError::Parse(e.to_string())
    }
}
