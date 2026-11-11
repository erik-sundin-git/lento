// SPDX-License-Identifier: GPL-3.0-or-later
//! Schema migrations on the raw JSON value, applied one version step at a time.

use crate::CURRENT_VERSION;
use serde_json::Value;

/// Upgrade `v` (a session object at `from`) to [`CURRENT_VERSION`]. v1 is current, so this is
/// the hook where `vN_to_vN1` steps get added; versions below 1 are treated as 1.
pub(crate) fn migrate(v: &mut Value, from: u32) {
    let mut ver = from.max(1);
    while ver < CURRENT_VERSION {
        // match ver { 1 => v1_to_v2(v), _ => {} }
        ver += 1;
    }
    v["version"] = CURRENT_VERSION.into();
}
