//! Drives the real window offscreen: clicks, typing, saving, and (with
//! `SHOTS=<dir>`) screenshots.

use eframe::egui::{self, Event, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use xppen_driver::action::Action;
use xppen_driver::config::Document;

use crate::app::App;
use crate::binding::*;
use crate::theme;

struct Ui {
    h: Harness<'static, App>,
    dir: tempfile::TempDir,
}

impl Ui {
    fn new() -> Self {
        Self::with_file(None)
    }

    fn with_file(text: Option<&str>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("xppen-driver/config.toml");
        if let Some(t) = text {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, t).unwrap();
        }
        let mut b = Harness::builder().with_size([1280.0, 760.0]).with_context_setup(theme::install);
        if std::env::var_os("SHOTS").is_some() {
            b = b.wgpu();
        }
        let mut h = b.build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(path, Some(dir.path().join("state"))));
        h.run_steps(3);
        Ui { h, dir }
    }

    fn click(&mut self, label: &str) {
        self.h.get_by_label(label).click();
        self.h.run_steps(4);
    }

    fn pick(&mut self, profile: &str) {
        self.click("Choose profile");
        self.h.get_by_role_and_label(egui::Role::Button, profile).click();
        self.h.run_steps(4);
    }

    fn key(&mut self, m: Modifiers, k: Key) {
        self.h.key_press_modifiers(m, k);
        self.h.run_steps(4);
    }

    fn type_text(&mut self, t: &str) {
        self.h.event(Event::Text(t.into()));
        self.h.run_steps(2);
    }

    fn path(&self) -> std::path::PathBuf {
        self.dir.path().join("xppen-driver/config.toml")
    }

    /// The config as written to disk.
    fn file(&self) -> Document {
        let d = Document::load(&self.path()).unwrap();
        d.compile().unwrap();
        d
    }

    fn shot(&mut self, name: &str) {
        if let Some(dir) = std::env::var_os("SHOTS") {
            let img = self.h.render().unwrap();
            img.save(std::path::Path::new(&dir).join(format!("{name}.png"))).unwrap();
        }
    }
}

/// Regenerates the README's pictures: `README_SHOTS=docs cargo test readme`.
#[test]
fn readme_screenshots() {
    let Some(out) = std::env::var_os("README_SHOTS") else { return };
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::builder()
        .with_size([1240.0, 700.0])
        .with_pixels_per_point(2.0)
        .with_context_setup(theme::install)
        .wgpu()
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(dir.path().join("config.toml"), None));
    h.state_mut().service.loaded = true;
    h.state_mut().service.active = "active".into();
    for (name, slot) in [("main", None), ("edit", Some(Slot::Key(3)))] {
        h.state_mut().select(slot);
        h.remove_cursor();
        h.run_steps(3);
        // The harness leaves an 8 point margin around the window.
        let img = h.render().unwrap();
        let img = image::imageops::crop_imm(&img, 16, 16, img.width() - 32, img.height() - 32).to_image();
        img.save(std::path::Path::new(&out).join(format!("{name}.png"))).unwrap();
    }
}

#[test]
fn opening_changes_nothing() {
    let mut ui = Ui::new();
    for n in ["Key 5", "Dial, clockwise", "Close", "Lower pen button", "Pen settings", "Customize", "Key 1"] {
        ui.click(n);
    }
    assert!(!ui.path().exists());
}

#[test]
fn picking_a_profile_saves_it_as_active() {
    let mut ui = Ui::new();
    ui.shot("1-drawing");
    ui.pick("Blender Sculpt");
    assert_eq!(ui.file().active, "Blender Sculpt");
    ui.click("Key 3");
    ui.h.hover_at(ui.h.get_by_label("Key 6").rect().center());
    ui.h.run_steps(3);
    ui.shot("2-blender");
    ui.click("Dial, clockwise");
    ui.shot("3-dial");
    ui.click("Pen settings");
    ui.shot("4-pen");
}

/// The driver reports a switch made on the tablet.
fn tablet_switches(ui: &mut Ui, profile: &str) {
    std::thread::sleep(std::time::Duration::from_millis(750));
    std::fs::write(ui.dir.path().join("state"), profile).unwrap();
    ui.h.run_steps(2);
}

#[test]
fn follows_a_switch_made_on_the_tablet() {
    let mut ui = Ui::new();
    tablet_switches(&mut ui, "Blender Sculpt");
    assert_eq!(ui.h.state().doc.active, "Blender Sculpt");
    assert!(!ui.path().exists(), "following is not an edit");
    assert!(!ui.h.state().can_undo());

    // An edit now goes to that profile and doesn't switch the tablet back.
    ui.click("Key 2");
    ui.click("Redo");
    let f = ui.file();
    assert_eq!((f.active.as_str(), f.profiles[1].button(2)), ("Blender Sculpt", "ctrl+shift+z"));
    assert_eq!(f.profiles[0].button(2), "e");

    // Also with an unfinished binding on screen.
    ui.h.state_mut().set_binding(Slot::Key(2), "exec:".into());
    tablet_switches(&mut ui, "Drawing");
    assert_eq!(ui.h.state().doc.active, "Drawing");
    assert_eq!(ui.h.state().doc.profiles[1].button(2), "ctrl+shift+z");
}

#[test]
fn a_late_report_does_not_undo_a_pick_in_the_window() {
    let mut ui = Ui::new();
    ui.pick("Blender Sculpt");
    std::fs::write(ui.dir.path().join("state"), "Drawing").unwrap();
    ui.h.run_steps(2);
    assert_eq!(ui.h.state().doc.active, "Blender Sculpt");
}

#[test]
fn record_presets_and_undo() {
    let mut ui = Ui::new();
    ui.click("Key 2");
    ui.click("Record shortcut");
    ui.shot("5-recording");
    ui.key(Modifiers::CTRL | Modifiers::SHIFT, Key::K);
    assert_eq!(ui.file().profiles[0].button(2), "ctrl+shift+k");

    // Ctrl+C arrives as a copy event, not a key.
    ui.click("Record shortcut");
    ui.h.event(Event::Copy);
    ui.h.run_steps(4);
    assert_eq!(ui.file().profiles[0].button(2), "ctrl+c");

    ui.click("Record shortcut");
    ui.key(Modifiers::NONE, Key::Escape);
    assert_eq!(ui.file().profiles[0].button(2), "ctrl+c");

    ui.click("Krita");
    ui.click("Mirror canvas");
    assert_eq!(ui.file().profiles[0].button(2), "m");

    ui.key(Modifiers::CTRL, Key::Z);
    assert_eq!(ui.file().profiles[0].button(2), "ctrl+c");
}

#[test]
fn profile_menu() {
    let mut ui = Ui::new();
    ui.click("Profile options");
    ui.shot("6-menu");
    ui.click("Duplicate");
    ui.type_text("Inking");
    ui.shot("7-rename");
    ui.key(Modifiers::NONE, Key::Enter);
    let f = ui.file();
    assert_eq!(f.profile_names(), ["Drawing", "Inking", "Blender Sculpt"]);
    assert_eq!(f.active, "Inking");
    assert_eq!(f.profiles[1].button(3), "ctrl+z");

    ui.click("Profile options");
    ui.click("Delete");
    assert_eq!(ui.file().profile_names(), ["Drawing", "Blender Sculpt"]);
    ui.key(Modifiers::CTRL, Key::Z);
    assert_eq!(ui.file().profile_names(), ["Drawing", "Inking", "Blender Sculpt"]);
}

#[test]
fn unfinished_binding_never_reaches_the_file() {
    let mut ui = Ui::new();
    ui.pick("Blender Sculpt");
    ui.click("Key 1");
    ui.click("What it does");
    ui.click("Run a command");
    ui.shot("8-error");
    assert_eq!(ui.file().profiles[1].button(1), "f");
    ui.pick("Drawing");
    assert_eq!(ui.file().active, "Drawing");
    assert_eq!(ui.h.state().doc.profiles[1].button(1), "f");
}

#[test]
fn broken_config_is_backed_up() {
    let mut ui = Ui::with_file(Some("not toml ["));
    assert_eq!(std::fs::read_to_string(ui.path()).unwrap(), "not toml [");
    ui.pick("Blender Sculpt");
    assert_eq!(ui.file().active, "Blender Sculpt");
    let bak = ui.path().with_extension("toml.bak");
    assert_eq!(std::fs::read_to_string(bak).unwrap(), "not toml [");
}

#[test]
fn renaming_and_deleting_keep_switch_bindings_valid() {
    let mut ui = Ui::new();
    let app = ui.h.state_mut();
    app.set_binding(Slot::Key(7), "profile:Blender Sculpt".into());
    app.rename_profile(1, "Sculpt").unwrap();
    assert_eq!(app.doc.profiles[0].button(7), "profile:Sculpt");
    assert!(app.rename_profile(1, "Drawing").is_err());
    assert!(app.rename_profile(1, "Next").is_err());
    app.delete_profile(1);
    assert_eq!(app.doc.profiles[0].button(7), "profile:next");
    assert!(app.doc.compile().is_ok());
}

#[test]
fn small_window() {
    let mut ui = Ui::new();
    ui.h.set_size(egui::vec2(1100.0, 640.0));
    ui.click("Key 4");
    ui.shot("9-small");
}

#[test]
fn labels() {
    assert_eq!(pretty("ctrl+shift+z"), "Ctrl + Shift + Z");
    assert_eq!(pretty("mouse:right"), "Right click");
    assert_eq!(pretty("profile:Blender Sculpt"), "Profile: Blender Sculpt");
    assert_eq!(pretty("kpdot"), "Num .");
    assert_eq!(pretty("mouse:"), " click");
}

#[test]
fn everything_offered_parses() {
    for k in [Key::F5, Key::OpenBracket, Key::Num4, Key::PageUp, Key::Space, Key::Equals, Key::Backslash] {
        let s = combo_from(k, Modifiers::NONE).unwrap();
        assert!(s.parse::<Action>().is_ok(), "{s}");
    }
    for (_, items) in PRESETS {
        for (_, v) in *items {
            assert!(v.parse::<Action>().is_ok(), "{v}");
        }
    }
}
