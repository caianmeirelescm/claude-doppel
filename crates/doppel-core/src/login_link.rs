//! The `claude://` link that ends a sign-in, pasted by the user.

use std::fmt;

use crate::error::{Error, Result};

const SCHEME: &str = "claude:";
const MAX_BYTES: usize = 8 * 1024;

/// A validated sign-in link. It signs an account in, so it never shows up in `Debug` output, messages or logs.
#[derive(Clone, PartialEq, Eq)]
pub struct LoginLink(String);

impl LoginLink {
    /// Takes what the user pasted (surrounding white space is ignored).
    ///
    /// # Errors
    /// When it is not a `claude:` link, is too long, or has characters no link has. The message never repeats it.
    pub fn parse(text: &str) -> Result<Self> {
        let text = text.trim();
        let refuse = |why: &str| {
            Err(Error::Platform(format!(
                "this is not a sign-in link: {why}"
            )))
        };
        let is_claude = text
            .get(..SCHEME.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(SCHEME));
        if !is_claude || text.len() == SCHEME.len() {
            return refuse("it must start with claude://");
        }
        if text.len() > MAX_BYTES {
            return refuse("it is too long");
        }
        let odd =
            |c: char| !c.is_ascii_graphic() || matches!(c, '"' | '\'' | '`' | '\\' | '<' | '>');
        if text.chars().any(odd) {
            return refuse("it has characters a link cannot have");
        }
        Ok(Self(text.to_owned()))
    }

    /// The link itself, for the one program that gets it.
    #[must_use]
    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for LoginLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("LoginLink(..)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_claude_link_is_taken_and_never_shown() {
        let link = LoginLink::parse("  claude://login/x?code=SECRET&state=1%20\n").unwrap();
        assert_eq!(link.reveal(), "claude://login/x?code=SECRET&state=1%20");
        assert!(!format!("{link:?}").contains("SECRET"));
        assert!(LoginLink::parse("CLAUDE://x").is_ok());
    }

    #[test]
    fn everything_else_is_refused_without_being_repeated() {
        let long = format!("claude://{}", "x".repeat(MAX_BYTES));
        let wrong = [
            "",
            "claude:",
            "https://claude.ai/SECRET",
            "--user-data-dir=SECRET",
            "claude://SECRET\" --flag",
            "claude://SECRET x",
            "claude://SECRET\u{7}",
            "claude://SECRET\\x",
            "claude://é-SECRET",
            "é",
            &long,
        ];
        for text in wrong {
            let error = LoginLink::parse(text).unwrap_err().to_string();
            assert!(!error.contains("SECRET") && error.len() < 200, "{error}");
        }
    }
}
