use std::path::PathBuf;

use enya_client::{ApiError, ApiErrorDetails, ApiRequest, ApiResponse};
use ts_rs::{Config, TS};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop/src/lib/api");
    std::fs::create_dir_all(&out_dir)?;
    // The API integers are small, and JSON numbers are exact in this range.
    let config = Config::new().with_out_dir(out_dir).with_large_int("number");
    ApiRequest::export_all(&config)?;
    ApiResponse::export_all(&config)?;
    ApiError::export_all(&config)?;
    ApiErrorDetails::export_all(&config)?;
    Ok(())
}
