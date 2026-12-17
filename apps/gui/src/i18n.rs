// SPDX-License-Identifier: GPL-3.0-or-later
//! The GUI's current translation (ADR 0010). egui draws on one thread, so the active
//! `I18n` lives in a thread-local: panels call `tr!("id")` without threading a handle through
//! every function. Unset (tests, before `apply_config`) it is English.

use lento_control::i18n::I18n;
use std::cell::RefCell;
use std::rc::Rc;

thread_local! {
    static CURRENT: RefCell<Rc<I18n>> = RefCell::new(Rc::new(I18n::default()));
}

/// Makes `i18n` the translation `tr!` uses on this thread.
pub fn set(i18n: Rc<I18n>) {
    CURRENT.with(|c| *c.borrow_mut() = i18n);
}

#[doc(hidden)]
pub fn tr(id: &str) -> String {
    CURRENT.with(|c| c.borrow().tr(id))
}

#[doc(hidden)]
pub fn tr_args(id: &str, args: &[(&str, String)]) -> String {
    let a: Vec<(&str, &str)> = args.iter().map(|(k, v)| (*k, v.as_str())).collect();
    CURRENT.with(|c| c.borrow().tr_args(id, &a))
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
