//! OS-independent core of Doppel for Claude: the instance model, the store, version comparison and the
//! `Platform` trait that each operating-system backend implements.

/// Returns the version of the Doppel workspace this crate was built from.
#[must_use]
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_not_empty() {
        assert!(!version().is_empty());
    }
}
