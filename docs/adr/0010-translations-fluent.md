# ADR 0010: Translations with Fluent

- Status: accepted (owner 2026-12-17; D5 2026-12-13)
- Date: 2026-12-17

## Context

SPEC-GUI-031: all UI strings are translatable. 1.0 ships English and Swedish (D5). The GUI has
about 500 string literals; the terminal player has its status line, prompts and help screen.
`types`, `dsp`, `session` and `engine` stay free of UI text (they return typed errors).

## Decision

- **Crates:** `fluent-bundle` and `unic-langid` (both Apache-2.0 OR MIT), from Project Fluent.
  No `i18n-embed`/`fluent-templates` (macros and more dependencies for little gain).
- **Where:** a module `control::i18n` (the toolkit-free crate both frontends already use, ADR 0006),
  so no new crate and the frontend dependency rule stays as it is. API: `I18n::new(locale)`,
  `tr(id)`, `tr_args(id, args)`; a `tr!` macro in each frontend is allowed as sugar.
- **Files:** `crates/control/i18n/<locale>/lento.ftl`, embedded with `include_str!` (no runtime
  file lookup, works in the Flatpak and on mobile later).
- **Locale choice:** `config.toml` `gui.language` (`auto` default; the config has a `[gui]` section, no `[ui]`; owner 2026-12-17), else `LC_ALL`, `LC_MESSAGES`,
  `LANG`; unknown locale → English. Fallback per message: a missing Swedish id uses English.
- **Scope for 1.0:** GUI text, terminal-player text (status, prompts, help), and user-facing CLI
  messages (errors, progress). **Not translated:** `--help` text and man pages (English only for
  1.0), log messages, file formats.
- **Tests:** every id in `en` exists in every other locale and the reverse (no stale ids); every
  `tr("…")` id used in the source exists in `en` (xtask grep); placeholders match per message.

## Consequences

- Two small pure-Rust dependencies; no native code; `deny.toml` unchanged (licences already allowed).
- Snapshot tests keep running in English (`gui.language = "en"` in the test config, or no locale set).
- String moves touch most of `apps/gui/src`: M6-07b runs alone on the GUI (M6.md collision rule).

## Evidence

Project Fluent (https://projectfluent.org/), crate licences from crates.io metadata.
