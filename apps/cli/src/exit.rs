// SPDX-License-Identifier: GPL-3.0-or-later
//! Exit codes (SPEC-CLI-003) and the CLI error type that maps onto them.

use std::process::ExitCode;

use slowdown_engine::{DecodeError, DecodeErrorKind as ErrorKind};

/// The documented process exit codes. Codes 5-8 are used by commands that arrive
/// later (render output, player, IPC, batch).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum Exit {
    Success = 0,
    Failure = 1,
    Usage = 2,
    InputNotFound = 3,
    Decode = 4,
    Output = 5,
    Device = 6,
    NoPlayer = 7,
    BatchPartial = 8,
    Interrupted = 130,
}

impl Exit {
    pub fn code(self) -> u8 {
        self as u8
    }
}

impl From<Exit> for ExitCode {
    fn from(e: Exit) -> Self {
        ExitCode::from(e.code())
    }
}

/// An error that ends the command; `exit()` picks the process exit code.
#[derive(Debug, thiserror::Error)]
pub enum CliError {
    #[error("{0}")]
    Usage(String),
    #[error("{0}")]
    Decode(#[from] DecodeError),
    #[error("{0}")]
    Config(#[from] slowdown_config::ConfigError),
    #[error("{0}")]
    Other(String),
    #[error("{0}")]
    NotImplemented(&'static str),
}

impl CliError {
    pub fn exit(&self) -> Exit {
        match self {
            CliError::Usage(_) => Exit::Usage,
            CliError::Decode(e) => match &e.kind {
                ErrorKind::Io(io) if is_unreadable(io) => Exit::InputNotFound,
                ErrorKind::Cancelled => Exit::Interrupted,
                _ => Exit::Decode,
            },
            // Only an explicit `--config` is a usage error; see `main::run`.
            CliError::Config(_) | CliError::Other(_) | CliError::NotImplemented(_) => Exit::Failure,
        }
    }
}

fn is_unreadable(e: &std::io::Error) -> bool {
    use std::io::ErrorKind::{NotFound, PermissionDenied};
    matches!(e.kind(), NotFound | PermissionDenied) || e.raw_os_error() == Some(21) // EISDIR
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_match_the_spec_table() {
        let table = [
            (Exit::Success, 0),
            (Exit::Failure, 1),
            (Exit::Usage, 2),
            (Exit::InputNotFound, 3),
            (Exit::Decode, 4),
            (Exit::Output, 5),
            (Exit::Device, 6),
            (Exit::NoPlayer, 7),
            (Exit::BatchPartial, 8),
            (Exit::Interrupted, 130),
        ];
        for (e, n) in table {
            assert_eq!(e.code(), n);
        }
    }

    fn decode_err(kind: ErrorKind) -> CliError {
        CliError::Decode(DecodeError {
            path: "x".into(),
            kind,
        })
    }

    #[test]
    fn errors_map_to_codes() {
        let nf = std::io::Error::from(std::io::ErrorKind::NotFound);
        assert_eq!(decode_err(ErrorKind::Io(nf)).exit(), Exit::InputNotFound);
        assert_eq!(decode_err(ErrorKind::UnknownFormat).exit(), Exit::Decode);
        assert_eq!(decode_err(ErrorKind::Cancelled).exit(), Exit::Interrupted);
        assert_eq!(CliError::Usage("x".into()).exit(), Exit::Usage);
        assert_eq!(CliError::NotImplemented("x").exit(), Exit::Failure);
    }
}
