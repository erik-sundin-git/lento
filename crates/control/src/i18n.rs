// SPDX-License-Identifier: GPL-3.0-or-later
//! UI translations with Fluent (ADR 0010, SPEC-GUI-031). English and Swedish are embedded; a
//! message missing in the chosen locale uses the English one, and an unknown id shows itself.

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use unic_langid::LanguageIdentifier;

/// The English strings (the reference: every id lives here).
pub const EN_FTL: &str = include_str!("../i18n/en/lento.ftl");
/// The Swedish strings.
pub const SV_FTL: &str = include_str!("../i18n/sv/lento.ftl");

type Bundle = FluentBundle<FluentResource>;

/// The locale codes this build ships.
pub const LOCALES: [&str; 2] = ["en", "sv"];

/// Maps a config value or a `LANG`-style value (`sv_SE.UTF-8`, `en`, `C`) to a shipped
/// locale code. `None` when it names no shipped locale.
fn match_locale(value: &str) -> Option<&'static str> {
    let lang = value
        .split(['_', '-', '.', '@'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    LOCALES.into_iter().find(|l| *l == lang)
}

/// The locale to use: a config value other than `auto` wins, else the first non-empty of
/// `LC_ALL`, `LC_MESSAGES`, `LANG` (POSIX order). Anything unknown gives `en`.
pub fn resolve_locale(
    config: Option<&str>,
    lc_all: Option<&str>,
    lc_messages: Option<&str>,
    lang: Option<&str>,
) -> &'static str {
    let config = config.map(str::trim).filter(|c| !c.is_empty());
    if let Some(c) = config.filter(|c| !c.eq_ignore_ascii_case("auto")) {
        return match_locale(c).unwrap_or("en");
    }
    [lc_all, lc_messages, lang]
        .into_iter()
        .flatten()
        .find(|v| !v.is_empty())
        .and_then(match_locale)
        .unwrap_or("en")
}

/// [`resolve_locale`] reading the process environment.
pub fn resolve_locale_env(config: Option<&str>) -> &'static str {
    let var = |k| std::env::var(k).ok();
    resolve_locale(
        config,
        var("LC_ALL").as_deref(),
        var("LC_MESSAGES").as_deref(),
        var("LANG").as_deref(),
    )
}

fn bundle(code: &str, source: &str) -> Bundle {
    let id: LanguageIdentifier = code.parse().unwrap_or_default();
    let mut b = FluentBundle::new_concurrent(vec![id]);
    b.set_use_isolating(false);
    // The files are checked by the tests; a broken entry is skipped, not fatal.
    let res = FluentResource::try_new(source.to_owned()).unwrap_or_else(|(r, _)| r);
    let _ = b.add_resource(res);
    b
}

static CURRENT: std::sync::LazyLock<std::sync::RwLock<std::sync::Arc<I18n>>> =
    std::sync::LazyLock::new(|| std::sync::RwLock::new(std::sync::Arc::new(I18n::default())));

thread_local! {
    static SCOPED: std::cell::RefCell<Option<std::sync::Arc<I18n>>> =
        const { std::cell::RefCell::new(None) };
}

/// Makes `i18n` the translation the messages built inside control (`View::msg` and friends)
/// use. The frontends call this next to their own `set`. Unset, it is English.
pub fn set_current(i18n: std::sync::Arc<I18n>) {
    match CURRENT.write() {
        Ok(mut g) => *g = i18n,
        Err(e) => *e.into_inner() = i18n,
    }
}

/// Runs `f` with `i18n` as this thread's translation (tests; no effect on other threads).
pub fn with_scoped<R>(i18n: std::sync::Arc<I18n>, f: impl FnOnce() -> R) -> R {
    let old = SCOPED.with(|s| s.replace(Some(i18n)));
    let r = f();
    SCOPED.with(|s| *s.borrow_mut() = old);
    r
}

fn current() -> std::sync::Arc<I18n> {
    SCOPED.with(|s| s.borrow().clone()).unwrap_or_else(|| {
        CURRENT
            .read()
            .map_or_else(|e| e.into_inner().clone(), |g| g.clone())
    })
}

#[doc(hidden)]
pub fn now(id: &str) -> String {
    current().tr(id)
}

#[doc(hidden)]
pub fn now_args(id: &str, args: &[(&str, String)]) -> String {
    let a: Vec<(&str, &str)> = args.iter().map(|(k, v)| (*k, v.as_str())).collect();
    current().tr_args(id, &a)
}

/// Translations for one locale, with English as the fallback.
pub struct I18n {
    primary: Option<Bundle>,
    fallback: Bundle,
}

impl std::fmt::Debug for I18n {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("I18n")
            .field("translated", &self.primary.is_some())
            .finish()
    }
}

impl Default for I18n {
    fn default() -> Self {
        Self::new("en")
    }
}

impl I18n {
    /// `locale` is a code (`en`, `sv`) or a `LANG` value (`sv_SE.UTF-8`); unknown means English.
    pub fn new(locale: &str) -> Self {
        let primary = match match_locale(locale) {
            Some("sv") => Some(bundle("sv", SV_FTL)),
            _ => None,
        };
        Self {
            primary,
            fallback: bundle("en", EN_FTL),
        }
    }

    /// The message `id`; the id itself when no locale has it.
    pub fn tr(&self, id: &str) -> String {
        self.format(id, None)
    }

    /// The message `id` with `$name` placeholders filled from `args`.
    pub fn tr_args(&self, id: &str, args: &[(&str, &str)]) -> String {
        let mut a = FluentArgs::new();
        for (k, v) in args {
            a.set(*k, FluentValue::from(*v));
        }
        self.format(id, Some(&a))
    }

    fn format(&self, id: &str, args: Option<&FluentArgs>) -> String {
        for b in self.primary.iter().chain(std::iter::once(&self.fallback)) {
            if let Some(pattern) = b.get_message(id).and_then(|m| m.value()) {
                let mut errors = Vec::new();
                return b.format_pattern(pattern, args, &mut errors).into_owned();
            }
        }
        id.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_resolution_order() {
        let r = resolve_locale;
        assert_eq!(r(Some("sv"), Some("en_US"), None, None), "sv");
        assert_eq!(r(Some("auto"), None, None, Some("sv_SE.UTF-8")), "sv");
        assert_eq!(r(None, Some("sv_SE.UTF-8"), Some("en"), Some("en")), "sv");
        assert_eq!(r(None, Some(""), Some("sv"), Some("en")), "sv");
        assert_eq!(r(None, None, None, Some("sv")), "sv");
        assert_eq!(r(Some("xx"), Some("sv"), None, None), "en");
        assert_eq!(r(None, None, None, Some("C")), "en");
        assert_eq!(r(None, None, None, None), "en");
    }

    #[test]
    fn translates_falls_back_and_shows_unknown_ids() {
        assert_eq!(I18n::new("en").tr("menu-file"), "File");
        assert_eq!(I18n::new("sv").tr("menu-file"), "Arkiv");
        assert_eq!(I18n::new("sv_SE.UTF-8").tr("menu-help"), "Hjälp");
        assert_eq!(I18n::new("zz").tr("menu-file"), "File");
        assert_eq!(I18n::new("sv").tr("no-such-id"), "no-such-id");
    }

    #[test]
    fn missing_swedish_id_uses_english() {
        // A bundle with an empty Swedish file behaves as the fallback path does.
        let i = I18n {
            primary: Some(bundle("sv", "")),
            fallback: bundle("en", EN_FTL),
        };
        assert_eq!(i.tr("menu-edit"), "Edit");
    }

    #[test]
    fn arguments_fill_placeholders() {
        let i = I18n {
            primary: None,
            fallback: bundle("en", "hello = Hi { $name }!\n"),
        };
        assert_eq!(i.tr_args("hello", &[("name", "Ann")]), "Hi Ann!");
    }
}

#[cfg(test)]
mod scoped_tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn scoped_locale_translates_control_messages() {
        let sv = with_scoped(Arc::new(I18n::new("sv")), || now("msg-marker-added"));
        assert_eq!(sv, "markör tillagd");
        assert_eq!(now("msg-marker-added"), "marker added");
    }
}
