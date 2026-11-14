// SPDX-License-Identifier: GPL-3.0-or-later
//! Exit codes (SPEC-CLI-003) and the CLI error type that maps onto them.

use std::process::ExitCode;

use slowdown_engine::{DecodeError, DecodeErrorKind as ErrorKind};
use slowdown_render::RenderError;

/// The documented process exit codes. Codes 6-8 are used by commands that arrive
/// later (player, IPC, batch).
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
    Render(#[from] slowdown_render::RenderError),
    #[error("{0}")]
    Other(String),
    /// A session (or other output) could not be written.
    #[error("{0}")]
    Output(String),
    /// The audio output device is missing or failed (exit 6).
    #[error("{0}")]
    Device(String),
}

impl CliError {
    pub fn exit(&self) -> Exit {
        match self {
            CliError::Usage(_) => Exit::Usage,
            CliError::Device(_) => Exit::Device,
            CliError::Output(_) => Exit::Output,
            CliError::Decode(e) => match &e.kind {
                ErrorKind::Io(io) if is_unreadable(io) => Exit::InputNotFound,
                ErrorKind::Cancelled => Exit::Interrupted,
                _ => Exit::Decode,
            },
            CliError::Render(e) => render_exit(e),
            // Only an explicit `--config` is a usage error; see `main::run`.
            CliError::Config(_) | CliError::Other(_) => Exit::Failure,
        }
    }
}

/// SPEC-CLI-003: unwritable or existing outputs are 5, bad values 2, a source that
/// stopped early is a decode problem (4).
fn render_exit(e: &RenderError) -> Exit {
    match e {
        RenderError::Cancelled => Exit::Interrupted,
        RenderError::EmptyRange | RenderError::UnknownFormat(_) | RenderError::Template(_) => {
            Exit::Usage
        }
        RenderError::SourceStopped => Exit::Decode,
        RenderError::Exists(_)
        | RenderError::SameAsInput(_)
        | RenderError::Encode(_)
        | RenderError::Io(_) => Exit::Output,
        _ => Exit::Failure,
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
        let render = |e: RenderError| CliError::Render(e).exit();
        let p = || std::path::PathBuf::from("x");
        assert_eq!(render(RenderError::Cancelled), Exit::Interrupted);
        assert_eq!(render(RenderError::EmptyRange), Exit::Usage);
        assert_eq!(render(RenderError::UnknownFormat(p())), Exit::Usage);
        assert_eq!(render(RenderError::SourceStopped), Exit::Decode);
        assert_eq!(render(RenderError::Engine("x")), Exit::Failure);
        assert_eq!(render(RenderError::Exists(p())), Exit::Output);
        assert_eq!(render(RenderError::SameAsInput(p())), Exit::Output);
        assert_eq!(render(RenderError::Encode("x".into())), Exit::Output);
        let io = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        assert_eq!(render(RenderError::Io(io)), Exit::Output);
    }
}
