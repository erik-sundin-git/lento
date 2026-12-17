// SPDX-License-Identifier: GPL-3.0-or-later
//! The CLI's current translation (ADR 0010). The active `I18n` is process-wide, so the terminal
//! player calls `tr!("id")` without threading a handle through every function. Unset (tests,
//! before `init`) it is English. `--help`, man pages and log messages stay English.

use lento_control::i18n::I18n;
use std::sync::{Arc, LazyLock, RwLock};

static CURRENT: LazyLock<RwLock<Arc<I18n>>> =
    LazyLock::new(|| RwLock::new(Arc::new(I18n::default())));

fn current() -> Arc<I18n> {
    CURRENT
        .read()
        .map_or_else(|e| e.into_inner().clone(), |g| g.clone())
}

/// Picks the locale from `config` (`gui.language`) or the environment and makes it current.
pub fn init(language: Option<&str>) {
    set(Arc::new(I18n::new(
        lento_control::i18n::resolve_locale_env(language),
    )));
}

/// Makes `i18n` the translation `tr!` uses.
fn set(i18n: Arc<I18n>) {
    lento_control::i18n::set_current(i18n.clone());
    match CURRENT.write() {
        Ok(mut g) => *g = i18n,
        Err(e) => *e.into_inner() = i18n,
    }
}

#[doc(hidden)]
pub fn tr(id: &str) -> String {
    current().tr(id)
}

#[doc(hidden)]
pub fn tr_args(id: &str, args: &[(&str, String)]) -> String {
    let a: Vec<(&str, &str)> = args.iter().map(|(k, v)| (*k, v.as_str())).collect();
    current().tr_args(id, &a)
}

/// `tr!("id")` or `tr!("id", "name" => value, ...)`; values are shown with `Display`.
macro_rules! tr {
    ($id:literal) => {
        $crate::i18n::tr($id)
    };
    ($id:literal, $($k:literal => $v:expr),+ $(,)?) => {
        $crate::i18n::tr_args($id, &[$(($k, ($v).to_string())),+])
    };
}
