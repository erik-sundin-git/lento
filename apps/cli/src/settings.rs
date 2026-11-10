// SPDX-License-Identifier: GPL-3.0-or-later
//! Turns parsed flags into a `slowdown-config` flag layer (top precedence layer),
//! collecting the clamp warnings of SPEC-CLI-003 AC2.

use slowdown_config::Layer;
use slowdown_types::{Pitch, Speed, TimeRef};

use crate::args::{Global, Processing};
use crate::exit::CliError;

/// Flag layer plus warnings to print on stderr.
pub fn flag_layer(g: &Global, p: &Processing) -> Result<(Layer, Vec<String>), CliError> {
    let mut warnings = Vec::new();
    let mut layer = Layer {
        quality: g.quality.map(Into::into),
        ..Layer::default()
    };
    if let Some(s) = &p.speed {
        let c = Speed::parse(s).map_err(|e| CliError::Usage(e.to_string()))?;
        warnings.extend(c.warning.map(|w| w.to_string()));
        layer.speed = Some(c.value);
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
