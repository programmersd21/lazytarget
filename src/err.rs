use std::fmt;
use std::io;

// deliberately not anyhow/thiserror. we have about three failure modes
// in this whole app (io, pty, watcher) plus plain messages, and one
// little enum covers all of them. if this file ever grows past a
// screenful, revisit. until then: no.
#[derive(Debug)]
pub enum Err {
    Io(io::Error),
    Pty(String),
    Watch(String),
    Msg(String),
}

pub type Result<T> = std::result::Result<T, Err>;

impl fmt::Display for Err {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // casing stays untouched, on purpose. i used to lowercase the
        // whole string for the sake of the status bar's aesthetic and
        // it cheerfully mangled file paths and flag names, i.e. the
        // exact bits you need when something's already broken.
        match self {
            Err::Io(e) => write!(f, "io error: {}", e),
            Err::Pty(s) => write!(f, "pty broke: {}", s),
            Err::Watch(s) => write!(f, "watcher died: {}", s),
            Err::Msg(s) => write!(f, "{}", s),
        }
    }
}

impl std::error::Error for Err {
    // only Io carries a real source error. Pty/Watch flattened theirs
    // into strings at the boundary already; inventing a source chain
    // for them now would just be dishonest plumbing.
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Err::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for Err {
    fn from(e: io::Error) -> Self {
        Err::Io(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error as _;

    #[test]
    fn display_preserves_case() {
        assert_eq!(
            Err::Msg("Unknown Flag".to_string()).to_string(),
            "Unknown Flag"
        );
        assert_eq!(
            Err::Pty("NoSuchThing".to_string()).to_string(),
            "pty broke: NoSuchThing"
        );
    }

    #[test]
    fn io_error_is_exposed_as_source() {
        let e: Err = io::Error::new(io::ErrorKind::NotFound, "Missing").into();
        assert!(e.source().is_some());
        assert!(Err::Msg("x".to_string()).source().is_none());
    }
}
