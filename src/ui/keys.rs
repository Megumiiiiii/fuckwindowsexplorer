//! Explorer's keyboard shortcuts.

use eframe::egui::{self, Event, Key, Modifiers, PointerButton};

use crate::app::{App, Cmd};
use crate::models::{Location, ViewMode};

pub fn handle(app: &mut App, ctx: &egui::Context) {
    #[cfg(windows)]
    let native_paste = crate::shell::frame::take_paste_key();
    #[cfg(not(windows))]
    let native_paste = false;

    // Mouse side buttons.
    ctx.input(|i| {
        if i.pointer.button_pressed(PointerButton::Extra1) {
            app.cmds.push(Cmd::Back);
        }
        if i.pointer.button_pressed(PointerButton::Extra2) {
            app.cmds.push(Cmd::Forward);
        }
    });

    if app.launcher_open {
        return;
    }
    let typing = ctx.egui_wants_keyboard_input();
    let renaming = app.tab().renaming.is_some();
    let popup = egui::Popup::is_any_open(ctx);
    let tabs = app.tabs.len();

    let mut cmds = Vec::new();
    let mut typed = String::new();
    ctx.input_mut(|i| {
        let ctrl = Modifiers::COMMAND;
        let ctrl_shift = Modifiers::COMMAND | Modifiers::SHIFT;
        let alt = Modifiers::ALT;

        // With the resident search on, Windows delivers Alt+Space to it.
        if i.consume_key(alt, Key::Space) {
            cmds.push(Cmd::Launcher);
        }

        // These work even while a text box has focus. Shift variants go first
        // because egui ignores extra Shift when matching.
        let prev_tab = i.consume_key(ctrl_shift, Key::Tab);
        let next_tab = i.consume_key(ctrl, Key::Tab);
        if next_tab || prev_tab {
            let step = if prev_tab { tabs - 1 } else { 1 };
            cmds.push(Cmd::SelectTab((app.active_tab + step) % tabs));
        }
        if i.consume_key(ctrl, Key::T) {
            cmds.push(Cmd::NewTab(Location::Home));
        }
        if i.consume_key(ctrl, Key::W) {
            cmds.push(Cmd::CloseTab(app.active_tab));
        }
        if i.consume_key(ctrl, Key::L)
            || i.consume_key(alt, Key::D)
            || i.consume_key(Modifiers::NONE, Key::F4)
        {
            cmds.push(Cmd::FocusAddress);
        }
        if i.consume_key(ctrl, Key::F)
            || i.consume_key(ctrl, Key::E)
            || i.consume_key(Modifiers::NONE, Key::F3)
        {
            cmds.push(Cmd::FocusSearch);
        }
        if i.consume_key(Modifiers::NONE, Key::F5) {
            cmds.push(Cmd::Refresh);
        }
        if i.consume_key(alt, Key::ArrowLeft) {
            cmds.push(Cmd::Back);
        }
        if i.consume_key(alt, Key::ArrowRight) {
            cmds.push(Cmd::Forward);
        }
        if i.consume_key(alt, Key::ArrowUp) {
            cmds.push(Cmd::Up);
        }

        if typing || renaming || popup {
            return;
        }

        let numbers = [
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
            Key::Num7,
            Key::Num8,
        ];
        for (key, mode) in numbers.into_iter().zip(ViewMode::ALL) {
            if i.consume_key(ctrl_shift, key) {
                cmds.push(Cmd::SetView(mode));
            }
        }
        // Ctrl+1..9 switches tabs.
        for (n, key) in numbers.into_iter().enumerate() {
            if i.consume_key(ctrl, key) && n < tabs {
                cmds.push(Cmd::SelectTab(n));
            }
        }

        if i.consume_key(ctrl_shift, Key::N) {
            cmds.push(Cmd::NewFolder);
        } else if i.consume_key(ctrl, Key::N) {
            cmds.push(Cmd::NewWindow(
                app.current_dir().map(std::path::Path::to_path_buf),
            ));
        }
        if i.consume_key(ctrl, Key::A) {
            cmds.push(Cmd::SelectAll);
        }
        if i.consume_key(ctrl, Key::Z) {
            cmds.push(Cmd::Undo);
        }
        if i.consume_key(ctrl, Key::H) {
            cmds.push(Cmd::ToggleHidden);
        }
        if i.consume_key(Modifiers::NONE, Key::F2) {
            cmds.push(Cmd::Rename);
        }
        if i.consume_key(Modifiers::SHIFT, Key::Delete) {
            cmds.push(Cmd::Delete(true));
        } else if i.consume_key(Modifiers::NONE, Key::Delete) || i.consume_key(ctrl, Key::D) {
            cmds.push(Cmd::Delete(false));
        }
        if i.consume_key(alt | Modifiers::SHIFT, Key::P) {
            cmds.push(Cmd::ToggleDetailsPane);
        } else if i.consume_key(alt, Key::P) {
            cmds.push(Cmd::TogglePreviewPane);
        }
        if i.consume_key(alt, Key::Enter) {
            let mut sel = app.selection();
            if sel.is_empty() {
                sel.extend(app.current_dir().map(std::path::Path::to_path_buf));
            }
            cmds.push(Cmd::Properties(sel));
        } else if i.consume_key(Modifiers::NONE, Key::Enter) {
            cmds.push(Cmd::OpenSelection);
        }
        if i.consume_key(Modifiers::NONE, Key::Backspace) {
            cmds.push(Cmd::Back);
        }
        if i.consume_key(Modifiers::SHIFT, Key::F10) {
            cmds.push(Cmd::MoreOptions(app.selection()));
        }
        if i.consume_key(Modifiers::NONE, Key::Escape) {
            cmds.push(Cmd::SelectNone);
        }

        let shift = i.modifiers.shift;
        for event in &i.events {
            match event {
                Event::Copy if shift => cmds.push(Cmd::CopyAsPath(app.selection())),
                Event::Copy => cmds.push(Cmd::Copy),
                Event::Cut => cmds.push(Cmd::Cut),
                Event::Paste(_) if !cfg!(windows) => cmds.push(Cmd::Paste(None)),
                Event::Text(t) if !i.modifiers.command && !i.modifiers.alt => typed.push_str(t),
                _ => {}
            }
        }
        if native_paste {
            cmds.push(Cmd::Paste(None));
        }
    });

    app.cmds.append(&mut cmds);
    if !typed.trim().is_empty() {
        app.type_ahead(&typed);
    }
}
