// SPDX-License-Identifier: GPL-3.0-or-later
//! Turns parsed flags into a `lento-config` flag layer (top precedence layer),
//! collecting the clamp warnings of SPEC-CLI-003 AC2.

use lento_config::Layer;
use lento_types::{Pitch, Speed, TimeRef};

use crate::args::{Global, Processing};
use crate::exit::CliError;

/// The speeds of `--speed` (a comma-separated list is one output per speed, SPEC-EXP-030 AC5)
/// and the clamp warnings. Empty without the flag.
pub fn speed_list(p: &Processing) -> Result<(Vec<Speed>, Vec<String>), CliError> {
    let (mut list, mut warnings) = (Vec::new(), Vec::new());
    for part in p.speed.iter().flat_map(|s| s.split(',')) {
        let c = Speed::parse(part.trim()).map_err(|e| CliError::Usage(e.to_string()))?;
        warnings.extend(c.warning.map(|w| w.to_string()));
        list.push(c.value);
    }
    Ok((list, warnings))
}

/// Flag layer plus warnings to print on stderr.
pub fn flag_layer(g: &Global, p: &Processing) -> Result<(Layer, Vec<String>), CliError> {
    let mut warnings = Vec::new();
    let mut layer = Layer {
        quality: g.quality.map(Into::into),
        ..Layer::default()
    };
    if p.speed.is_some() {
        // A list (`60,70,85`) is validated here; `render` and `batch` walk through it.
        let (list, w) = speed_list(p)?;
        warnings.extend(w);
        layer.speed = list.first().copied();
    }
    if let Some(s) = &p.pitch {
        let c = Pitch::parse(s).map_err(|e| CliError::Usage(e.to_string()))?;
        warnings.extend(c.warning.map(|w| w.to_string()));
        layer.pitch = Some(c.value);
    }
    for t in [&p.from, &p.to].into_iter().flatten() {
        TimeRef::parse(t).map_err(|e| CliError::Usage(e.to_string()))?;
    }
    Ok((layer, warnings))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::args::QualityArg;
    use lento_config::{Overrides, Paths, Source, load_with};
    use lento_types::Quality;

    fn global(q: Option<QualityArg>) -> Global {
        Global {
            verbose: 0,
            quiet: 0,
            json: false,
            config: None,
            no_session: false,
            session: None,
            relink: false,
            quality: q,
            progress: crate::args::Progress::Auto,
            no_color: false,
        }
    }

    /// Resolves `speed` with a config file value and flags; env only supplies the device.
    #[test]
    fn flag_beats_file_beats_default() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config.toml");
        std::fs::write(&file, "[defaults]\nspeed = \"80%\"\n").unwrap();
        let paths = Paths {
            config_file: file,
            session_dir: dir.path().join("s"),
        };
        let resolve = |speed: Option<&str>| {
            let p = Processing {
                speed: speed.map(String::from),
                ..Processing::default()
            };
            let (flags, _) = flag_layer(&global(None), &p).unwrap();
            let l = load_with(
                &Overrides {
                    config: None,
                    flags,
                },
                Some(&paths),
                |_| None,
            )
            .unwrap();
            l.config.resolve(None)
        };
        let s = resolve(Some("50%")).speed;
        assert_eq!((s.value.percent(), s.source), (50.0, Source::Flag));
        let s = resolve(None).speed;
        assert_eq!((s.value.percent(), s.source), (80.0, Source::File));
        let empty = Paths {
            config_file: dir.path().join("none.toml"),
            session_dir: paths.session_dir.clone(),
        };
        let l = load_with(&Overrides::default(), Some(&empty), |_| None).unwrap();
        assert_eq!(l.config.resolve(None).speed.source, Source::Default);
    }

    #[test]
    fn env_sits_between_flag_and_file_for_device_and_flag_sets_quality() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config.toml");
        std::fs::write(
            &file,
            "[audio]\ndevice = \"file-dev\"\n[defaults]\nquality = \"best\"\n",
        )
        .unwrap();
        let paths = Paths {
            config_file: file,
            session_dir: dir.path().join("s"),
        };
        let env = |k: &str| (k == "LENTO_DEVICE").then(|| "env-dev".to_string());
        let (flags, _) =
            flag_layer(&global(Some(QualityArg::Fast)), &Processing::default()).unwrap();
        let l = load_with(
            &Overrides {
                config: None,
                flags,
            },
            Some(&paths),
            env,
        )
        .unwrap();
        let s = l.config.resolve(None);
        assert_eq!(
            (s.device.value.as_deref(), s.device.source),
            (Some("env-dev"), Source::Env)
        );
        assert_eq!(
            (s.quality.value, s.quality.source),
            (Quality::Fast, Source::Flag)
        );
    }
}
