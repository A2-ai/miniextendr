//! `RJsonBridge`: any serde type to and from native R values through
//! `serde_json::Value`, without a JSON string in between.

use crate::serde::{Deserialize, Serialize};
use miniextendr_api::serde_impl::RJsonBridge;
use miniextendr_api::{SEXP, miniextendr};

/// Settings with one field of every shape the bridge converts.
#[derive(Serialize, Deserialize)]
#[serde(crate = "crate::serde")]
struct BridgeSettings {
    name: String,
    rounds: i32,
    rate: f64,
    verbose: bool,
    tags: Vec<String>,
    note: Option<String>,
    limits: BridgeLimits,
}

#[derive(Serialize, Deserialize)]
#[serde(crate = "crate::serde")]
struct BridgeLimits {
    low: f64,
    high: f64,
}

/// Settings as a native R list, built through `RJsonBridge::to_r_list`.
/// @param name A string.
/// @param tags A character vector.
/// @param note A string or `NULL`.
#[miniextendr]
pub fn json_bridge_write(
    name: String,
    tags: Vec<String>,
    note: Option<String>,
) -> Result<SEXP, String> {
    BridgeSettings {
        name,
        rounds: 3,
        rate: 0.5,
        verbose: true,
        tags,
        note,
        limits: BridgeLimits {
            low: -1.5,
            high: 2.0,
        },
    }
    .to_r_list()
}

/// Read a native R list as settings and describe them.
/// @param settings A named list, as `json_bridge_write()` returns.
#[miniextendr]
pub fn json_bridge_read(settings: SEXP) -> Result<String, String> {
    let s = BridgeSettings::from_r_list(settings)?;
    Ok(format!(
        "{} x{} at {} ({}) tags={:?} note={:?} limits={}..{}",
        s.name, s.rounds, s.rate, s.verbose, s.tags, s.note, s.limits.low, s.limits.high
    ))
}
