pub mod args;
pub mod render;
pub mod run;

pub use args::*;
pub use render::*;
pub use run::*;

#[derive(Debug)]
pub struct Exit {
    pub code: u8,
    pub message: Option<String>,
}

impl Exit {
    pub fn new(code: u8, message: impl Into<String>) -> Self {
        Self {
            code,
            message: Some(message.into()),
        }
    }
}
