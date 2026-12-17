// SPDX-License-Identifier: GPL-3.0-or-later
//! Keyboard shortcuts (SPEC-GUI-020): egui events to `control::Key`, and the `?` overlay
//! drawn from the same table (`control::gui_help`).

use lento_control::{Code, Key, Mods};

/// An egui key press as a `control::Key`; `None` for keys the map has no name for.
pub fn to_key(key: egui::Key, m: egui::Modifiers) -> Option<Key> {
    use egui::Key as K;
    let mut shift = m.shift;
    let code = match key {
        K::Space => Code::Char(' '),
        K::Enter => Code::Enter,
        K::Escape => Code::Esc,
        K::F11 => Code::F(11),
        K::Tab => Code::Tab,
        K::ArrowLeft => Code::Left,
        K::ArrowRight => Code::Right,
        K::ArrowUp => Code::Up,
        K::ArrowDown => Code::Down,
        K::Home => Code::Home,
        K::End => Code::End,
        K::PageUp => Code::PageUp,
        K::PageDown => Code::PageDown,
        K::OpenBracket => Code::Char('['),
        K::CloseBracket => Code::Char(']'),
        K::Comma => Code::Char(','),
        K::Period => Code::Char('.'),
        K::Minus => Code::Char('-'),
        K::Equals => Code::Char('='),
        // Shift+= types `+` on a US layout: it is the shifted `=` of the map.
        K::Plus => {
            shift = true;
            Code::Char('=')
        }
        K::Questionmark => Code::Char('?'),
        k => Code::Char(digit_or_letter(k)?),
    };
    // AltGr arrives as Ctrl+Alt: a symbol typed that way is the plain symbol.
    let symbol = matches!(code, Code::Char(c) if !c.is_ascii_alphanumeric() && c != ' ');
    let altgr = m.alt && m.ctrl && symbol;
    Some(Key::new(
        code,
        Mods {
            shift,
            ctrl: (m.command || m.ctrl) && !altgr,
            alt: m.alt && !altgr,
        },
    ))
}

fn digit_or_letter(k: egui::Key) -> Option<char> {
    let n = k.name();
    let mut cs = n.chars();
    let c = cs.next()?;
    (cs.next().is_none() && c.is_ascii_alphanumeric()).then(|| c.to_ascii_lowercase())
}

/// Takes this frame's handled key presses out of the input, so no widget sees them twice.
/// `bound` says whether a key has a binding. Nothing is taken while a text field has focus.
pub fn take(ctx: &egui::Context, bound: impl Fn(Key) -> bool) -> Vec<Key> {
    // Only a text field blocks shortcuts: a focused button or slider must not.
    if ctx.text_edit_focused() {
        return vec![];
    }
    // A focused widget (a value field) keeps its plain arrows; other shortcuts still work.
    let focused = ctx.memory(|m| m.focused().is_some());
    // A focused playlist row owns Ctrl/Shift+Up/Down (reorder), which are pitch keys elsewhere.
    // The list stamps the pass it drew a focused row in; a hidden sidebar stops stamping.
    let in_list = ctx
        .data(|d| d.get_temp::<u64>(egui::Id::NULL.with("playlist_row_focus")))
        .is_some_and(|n| n + 2 >= ctx.cumulative_pass_nr());
    let mut tab = false;
    let out = ctx.input_mut(|i| {
        let mut out = vec![];
        i.events.retain(|e| {
            if let egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = e
                && !(focused && is_arrow(*key) && modifiers.is_none())
                && !(in_list
                    && matches!(key, egui::Key::ArrowUp | egui::Key::ArrowDown)
                    && (modifiers.ctrl || modifiers.command || modifiers.shift)
                    && !modifiers.alt)
                && let Some(k) = to_key(*key, *modifiers)
                && bound(k)
            {
                tab |= *key == egui::Key::Tab;
                out.push(k);
                return false;
            }
            true
        });
        out
    });
    // egui reads Tab and the arrows as focus moves before the frame runs; here they are the
    // loop-edge selection and nudges, so cancel the move (and drop focus on Tab).
    if !out.is_empty() {
        ctx.memory_mut(|m| {
            m.move_focus(egui::FocusDirection::None);
            if let Some(id) = m.focused().filter(|_| tab) {
                m.surrender_focus(id);
            }
        });
    }
    out
}

fn is_arrow(k: egui::Key) -> bool {
    use egui::Key as K;
    matches!(k, K::ArrowLeft | K::ArrowRight | K::ArrowUp | K::ArrowDown)
}

/// The `?` overlay. Returns false when it asks to close (Esc or the button).
pub fn help_window(ctx: &egui::Context) -> bool {
    let mut open = true;
    egui::Window::new(tr!("menu-item-keyboard-shortcuts"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            // The theme's touch-sized rows would make the list taller than the window.
            ui.spacing_mut().interact_size.y = 16.0;
            ui.spacing_mut().item_spacing.y = 2.0;
            let groups = lento_control::gui_help();
            ui.horizontal_top(|ui| {
                for half in groups.chunks(groups.len().div_ceil(2)) {
                    ui.vertical(|ui| {
                        ui.set_width(330.0);
                        for (group, rows) in half {
                            ui.add_space(4.0);
                            ui.strong(crate::i18n::tr(group));
                            egui::Grid::new(*group).show(ui, |ui| {
                                for (keys, what) in rows {
                                    ui.monospace(keys);
                                    ui.label(crate::i18n::tr(what));
                                    ui.end_row();
                                }
                            });
                        }
                    });
                }
            });
        });
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        open = false;
    }
    open
}

#[cfg(test)]
mod tests {
    use super::*;
    use lento_control::{Action, gui_map, gui_ui, plan};

    fn press(key: egui::Key, m: egui::Modifiers) -> Option<Key> {
        to_key(key, m)
    }

    #[test]
    fn adapter_table() {
        use egui::{Key as K, Modifiers as M};
        let c = Code::Char;
        let cases = [
            (K::Space, M::NONE, Key::plain(c(' '))),
            (
                K::Plus,
                M::SHIFT,
                Key::new(
                    c('='),
                    Mods {
                        shift: true,
                        ..Mods::NONE
                    },
                ),
            ),
            (
                K::Z,
                M::SHIFT,
                Key::new(
                    c('z'),
                    Mods {
                        shift: true,
                        ..Mods::NONE
                    },
                ),
            ),
            (K::Num5, M::NONE, Key::plain(c('5'))),
            (
                K::Num1,
                M::CTRL,
                Key::new(
                    c('1'),
                    Mods {
                        ctrl: true,
                        ..Mods::NONE
                    },
                ),
            ),
            (
                K::O,
                M::COMMAND,
                Key::new(
                    c('o'),
                    Mods {
                        ctrl: true,
                        ..Mods::NONE
                    },
                ),
            ),
            (K::PageDown, M::NONE, Key::plain(Code::PageDown)),
            // AltGr+8 on a Swedish layout is `[`.
            (K::OpenBracket, M::ALT | M::CTRL, Key::plain(c('['))),
        ];
        for (k, m, want) in cases {
            assert_eq!(press(k, m), Some(want), "{k:?} {m:?}");
        }
        assert_eq!(press(egui::Key::F5, egui::Modifiers::NONE), None);
    }

    /// Every player binding, through the planner on a view with a song: the engine commands
    /// are what the key must send (SPEC-GUI-020 AC1).
    #[test]
    fn bindings_plan_commands() {
        use lento_engine::Command as C;
        let fresh = || {
            let mut v = lento_control::new_view(
                lento_session::Session::default(),
                Default::default(),
                Default::default(),
            );
            v.duration = 100.0;
            v.pos = 10.0;
            v
        };
        for b in lento_control::gui_bindings() {
            let Some(a) = gui_map(b.key) else {
                assert!(gui_ui(b.key).is_some());
                continue;
            };
            let mut v = fresh();
            let p = plan(&mut v, a);
            match a {
                Action::TogglePlay => assert_eq!(p.commands, vec![C::TogglePlay]),
                Action::PlayFromLastStart => assert_eq!(p.commands, vec![C::PlayFromLastStart]),
                Action::Seek(d) => {
                    assert!(matches!(&p.commands[..], [C::Seek { pos }] if pos.secs() == 10.0 + d))
                }
                Action::SpeedStep(_) | Action::PitchStep(_) => assert_eq!(p.commands.len(), 1),
                Action::GoStart => {
                    assert!(matches!(&p.commands[..], [C::Seek { pos }] if pos.secs() == 0.0))
                }
                Action::GoEnd => {
                    assert!(matches!(&p.commands[..], [C::Seek { pos }] if pos.secs() == 100.0))
                }
                // The rest (loop, marker, saved loop, trainer) is covered by the planner's own
                // tests; here it must only plan without panicking.
                _ => {}
            }
            assert!(!p.quit, "{a:?}");
        }
    }
}
