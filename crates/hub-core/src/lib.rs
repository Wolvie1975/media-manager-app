//! Core state, pollers, "in Plex?" matching, and scan-after-copy orchestration.

pub use ferry_core;
pub use plex;

#[cfg(test)]
mod tests {
    #[test]
    fn ferry_core_linked() {
        // Verify ferry-core types are accessible from hub-core.
        let _cfg = ferry_core::Config::default();
    }
}
