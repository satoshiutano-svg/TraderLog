//! QA-only environment hooks (screenshots, scripted UI states, failure injection).
//!
//! These hooks exist for development and the UI QA passes. They are compiled out of normal
//! builds: without the `qa-hooks` Cargo feature every QA `TRADERLOG_*` variable is ignored.
//! Build QA tooling with `--features qa-hooks`
//! (e.g. `cargo build --release --offline --features qa-hooks`).
//!
//! `TRADERLOG_DB` is a real user setting, not a QA hook, and stays in `db.rs` / `main.rs`.

/// Read a QA environment variable, or `None` when `qa-hooks` is not enabled.
pub fn var(name: &str) -> Option<String> {
    #[cfg(feature = "qa-hooks")]
    {
        std::env::var(name).ok()
    }
    #[cfg(not(feature = "qa-hooks"))]
    {
        let _ = name;
        None
    }
}

/// True when a QA environment variable is set (same semantics as `var(name).is_some()`).
pub fn is_set(name: &str) -> bool {
    var(name).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qa_var_respects_feature_gate() {
        std::env::set_var("TRADERLOG_QA_GATE_TEST", "1");
        #[cfg(feature = "qa-hooks")]
        assert_eq!(var("TRADERLOG_QA_GATE_TEST").as_deref(), Some("1"));
        #[cfg(not(feature = "qa-hooks"))]
        assert_eq!(var("TRADERLOG_QA_GATE_TEST"), None);
        std::env::remove_var("TRADERLOG_QA_GATE_TEST");
    }
}
