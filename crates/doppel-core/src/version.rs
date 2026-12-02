//! Dotted numeric versions such as `7.37095.0` (the `CFBundleShortVersionString` of the Claude app).

use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::{Error, Result};

/// A dotted numeric version.
///
/// Segments are compared numerically from left to right and a missing segment counts as `0`, so
/// `1.2 == 1.2.0` and `7.37095.0 < 7.37100.0`. The original text is kept for display and
/// serialization (a `Version` serializes as a plain string).
#[derive(Debug, Clone)]
pub struct Version {
    raw: String,
    parts: Vec<u64>,
}

impl Version {
    /// Parses a dotted numeric version.
    ///
    /// Surrounding whitespace is ignored. Every segment must be a non-empty run of ASCII digits that
    /// fits in a `u64`; anything else (`1.x`, `1..2`, `-1`, an empty string, …) is an error.
    pub fn parse(input: &str) -> Result<Self> {
        let invalid = |reason| Error::InvalidVersion {
            input: input.to_owned(),
            reason,
        };
        let text = input.trim();
        if text.is_empty() {
            return Err(invalid("empty version"));
        }
        let mut parts = Vec::new();
        for segment in text.split('.') {
            if segment.is_empty() {
                return Err(invalid("empty segment"));
            }
            if !segment.bytes().all(|b| b.is_ascii_digit()) {
                return Err(invalid("segments must contain only digits"));
            }
            parts.push(
                segment
                    .parse::<u64>()
                    .map_err(|_| invalid("segment is too large"))?,
            );
        }
        Ok(Self {
            raw: text.to_owned(),
            parts,
        })
    }

    /// The version text as it was parsed (trimmed).
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.raw
    }

    /// The numeric segments, exactly as written (not normalized).
    #[must_use]
    pub fn segments(&self) -> &[u64] {
        &self.parts
    }

    fn significant(&self) -> &[u64] {
        let mut end = self.parts.len();
        while end > 0 && self.parts[end - 1] == 0 {
            end -= 1;
        }
        &self.parts[..end]
    }
}

/// Compares two version strings numerically. Fails if either one is not a valid version.
pub fn compare_versions(a: &str, b: &str) -> Result<Ordering> {
    Ok(Version::parse(a)?.cmp(&Version::parse(b)?))
}

impl PartialEq for Version {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Version {}

impl Hash for Version {
    fn hash<H: Hasher>(&self, state: &mut H) {
        // Consistent with `Eq`: trailing zero segments do not matter.
        self.significant().hash(state);
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        let len = self.parts.len().max(other.parts.len());
        for i in 0..len {
            let a = self.parts.get(i).copied().unwrap_or(0);
            let b = other.parts.get(i).copied().unwrap_or(0);
            match a.cmp(&b) {
                Ordering::Equal => {}
                unequal => return unequal,
            }
        }
        Ordering::Equal
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.raw)
    }
}

impl FromStr for Version {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        Self::parse(s)
    }
}

impl Serialize for Version {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.raw)
    }
}

impl<'de> Deserialize<'de> for Version {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn parses_dotted_numbers() {
        let version = v("7.37095.0");
        assert_eq!(version.segments(), &[7, 37095, 0]);
        assert_eq!(version.to_string(), "7.37095.0");
        assert_eq!(v(" 1.2 ").as_str(), "1.2");
    }

    #[test]
    fn compares_numerically_per_segment() {
        assert!(v("7.37095.0") < v("7.37100.0"));
        assert!(
            v("7.9.0") < v("7.10.0"),
            "9 < 10 numerically, not lexically"
        );
        assert!(v("8.0.0") > v("7.99999.99999"));
        assert_eq!(v("7.37095.1").cmp(&v("7.37095.0")), Ordering::Greater);
    }

    #[test]
    fn missing_segments_count_as_zero() {
        assert_eq!(v("1.2"), v("1.2.0"));
        assert_eq!(v("1"), v("1.0.0.0"));
        assert!(v("1.2") < v("1.2.1"));
        assert!(v("1.2.0.1") > v("1.2"));
    }

    #[test]
    fn equal_versions_hash_alike() {
        use std::collections::HashSet;
        let set: HashSet<Version> = [v("1.2"), v("1.2.0"), v("1.2.0.0")].into_iter().collect();
        assert_eq!(set.len(), 1);
    }

    #[test]
    fn rejects_invalid_input() {
        for bad in [
            "",
            "  ",
            "abc",
            "1.x",
            "1..2",
            ".1",
            "1.",
            "-1",
            "+1",
            "1.2-beta",
            "1,2",
            "1.2 3",
            "٣.٤", // non-ASCII digits
            "99999999999999999999999.1",
        ] {
            assert!(
                matches!(Version::parse(bad), Err(Error::InvalidVersion { .. })),
                "{bad:?} should be rejected"
            );
        }
    }

    #[test]
    fn compare_versions_reports_invalid_input() {
        assert_eq!(
            compare_versions("7.37095.0", "7.37100.0").unwrap(),
            Ordering::Less
        );
        assert!(compare_versions("7.37095.0", "nope").is_err());
        assert!(compare_versions("nope", "1").is_err());
    }

    #[test]
    fn serializes_as_a_string() {
        let json = serde_json::to_string(&v("7.37095.0")).unwrap();
        assert_eq!(json, "\"7.37095.0\"");
        let back: Version = serde_json::from_str(&json).unwrap();
        assert_eq!(back, v("7.37095.0"));
        assert!(serde_json::from_str::<Version>("\"x\"").is_err());
    }
}
