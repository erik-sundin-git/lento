// SPDX-License-Identifier: GPL-3.0-or-later
//! One stem's mixer setting (SPEC-DSP-041 AC4), shared by the engine and the export, and the
//! nested-stem rule (ADR 0011 §1) both apply.

/// Gain, mute and solo of one stem. Any solo plays only the soloed stems (solo overrides
/// mute); otherwise the unmuted ones play. `Default` is neutral: 0 dB, not muted or soloed.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct StemLevel {
    /// dB; at most +6 (clamped where applied), `f32::NEG_INFINITY` is silence.
    pub gain_db: f32,
    pub mute: bool,
    pub solo: bool,
}

/// The parent part of a nested stem name: `vocals/lead` → `vocals`; `None` for a plain name.
pub fn stem_parent(name: &str) -> Option<&str> {
    name.rsplit_once('/')
        .map(|(p, _)| p)
        .filter(|p| !p.is_empty())
}

/// For each stem, the index of its parent among `names` (ADR 0011: `<parent>/<child>`), or
/// `None` (a plain name, or a parent that is not loaded). Allocates: call it off the
/// real-time threads, once per stem layout.
pub fn stem_parents<S: AsRef<str>>(names: &[S]) -> Vec<Option<usize>> {
    names
        .iter()
        .map(|n| {
            let p = stem_parent(n.as_ref())?;
            names.iter().position(|m| m.as_ref() == p)
        })
        .collect()
}

/// The levels the mixer plays for nested stems (ADR 0011 §1), from the levels the user set
/// (`levels[i]` for stem `i`, `parents` from [`stem_parents`]):
/// - a parent with loaded children is not summed (it stays in the solo count, so soloing it
///   still silences the other stems);
/// - a child inherits its ancestors: gains add (dB), any muted ancestor mutes it, and a
///   soloed ancestor solos it unless the child itself is muted.
///
/// Without nested names the result equals `levels`. A missing parent entry counts as `None`.
/// Allocates the result: call it off the real-time threads (the engine's control thread and
/// the export do).
pub fn resolve_nested(levels: &[StemLevel], parents: &[Option<usize>]) -> Vec<StemLevel> {
    let n = levels.len();
    let parent = |i: usize| {
        parents
            .get(i)
            .copied()
            .flatten()
            .filter(|&p| p < n && p != i)
    };
    let mut out = levels.to_vec();
    for (i, o) in out.iter_mut().enumerate() {
        // Walk up (bounded by n, so a malformed cycle cannot loop forever).
        let mut at = i;
        for _ in 0..n {
            let Some(p) = parent(at) else { break };
            let l = levels[p];
            o.gain_db += l.gain_db;
            o.solo |= l.solo && !levels[i].mute;
            o.mute |= l.mute;
            at = p;
        }
    }
    for i in 0..n {
        if let Some(p) = parent(i) {
            out[p].gain_db = f32::NEG_INFINITY;
            out[p].mute = true;
        }
    }
    out
}
