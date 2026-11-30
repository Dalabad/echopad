use crate::audio::{self, Playback, Player};
use crate::border;
use crate::cardsize;
use crate::keys;
use crate::library;
use crate::model::{Config, Sound};
use crate::soundvol;
use crate::textedit::TextEdit;
use crate::update::{self, Release};
use crate::watcher::FolderWatcher;
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use gpui::{
    AnyElement, App, Bounds, ClickEvent, ClipboardItem, Context, Entity, FocusHandle, FontWeight, KeyDownEvent,
    ObjectFit,
    QuitMode, SharedString, StyledImage, TitlebarOptions, Window, WindowBounds, WindowOptions,
    AnimationExt, Interpolate, SpringAnimation, SpringConfig, PathBuilder, canvas, deferred, div, img, point, prelude::*, px, rgb, rgba, size,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

/// Windows' built-in monochrome icon fonts: Fluent (Windows 11, rounder) when installed,
/// else MDL2 (Windows 10). Both use the same code points for the glyphs below.
const ICONS_FLUENT: &str = "Segoe Fluent Icons";
const ICONS_MDL2: &str = "Segoe MDL2 Assets";
const ICON_FOLDER_OPEN: &str = "\u{E838}";
const ICON_DELETE: &str = "\u{E74D}";
const ICON_STOP: &str = "\u{E71A}";
const ICON_DOWNLOAD: &str = "\u{E896}";
const ICON_VOLUME: &str = "\u{E994}";

const BG: u32 = 0x0a0a0a;
/// Near-critically damped spring (~150ms settle) for hover and slider state fades.
const UI_SPRING: SpringConfig = SpringConfig::new(700.0, 55.0, 1.0);

/// Blend two 0xRRGGBB colors; `t` is a spring phase (may overshoot slightly, so clamp).
fn mix(a: u32, b: u32, t: f32) -> gpui::Rgba {
    gpui::Rgba::interpolate(rgb(a), rgb(b), t.clamp(0.0, 1.0))
}

const SURFACE: u32 = 0x111111;
const SURFACE_HI: u32 = 0x1a1a1a;
const BORDER: u32 = 0x242424;
const TEXT: u32 = 0xf2f2f2;
const MUTED: u32 = 0x7a7a7a;
const GREEN: u32 = 0x3ddc97;
const GREEN_DIM: u32 = 0x0f2a20;
const AMBER: u32 = 0xf59e0b;
const AMBER_DIM: u32 = 0x1c1507;
const AMBER_BORDER: u32 = 0x4a360d;
const CYAN: u32 = 0x22d3ee;
const MONO: &str = "Consolas";
const CYAN_DIM: u32 = 0x0e3a44;
/// Approximate advance of one Consolas glyph at text_sm (14px).
const MONO_CHAR_W: f32 = 7.7;
const TILES: [u32; 6] = [0x5b4bdb, 0x1f8a70, 0xc2557a, 0xd08a2e, 0x2f7fc1, 0x8a5fd1];

/// What a registered global hotkey does.
#[derive(Clone, PartialEq)]
enum Target {
    Sound(String),
    StopAll,
}

/// Which hotkey slot is waiting for a key combo.
#[derive(Clone, PartialEq)]
enum Capture {
    Sound(String),
    Stop,
}

pub struct EchopadApp {
    config: Config,
    outputs: Vec<String>,
    player: Option<Player>,
    status: SharedString,
    device_menu_open: bool,
    folders_menu_open: bool,
    capturing: Option<Capture>,
    /// Sound id whose card burger menu is open.
    card_menu: Option<String>,
    /// Shared art size (w, h) for every card, from the largest image.
    art: (f32, f32),
    focus: FocusHandle,
    manager: Option<GlobalHotKeyManager>,
    registered: HashMap<u32, (Target, HotKey)>,
    /// Latest running playback per sound id, for the progress border.
    playbacks: HashMap<String, Playback>,
    /// Sound being renamed: (id, edit state).
    renaming: Option<(String, TextEdit)>,
    /// A mouse-down just ended a rename; the click that follows must not play a sound.
    swallow_click: bool,
    watcher: Option<FolderWatcher>,
    /// Screen bounds of each card's volume track, written while painting; read on drag.
    slider_bounds: Rc<RefCell<HashMap<String, Bounds<gpui::Pixels>>>>,
    /// Sound id whose volume slider is being dragged.
    volume_drag: Option<String>,
    /// Card under the pointer, driving the hover fade.
    hovered_card: Option<String>,
    /// Newer GitHub release than this build, once the startup check finds one.
    update: Option<Release>,
    /// Icon font in use (see `ICONS_FLUENT`).
    icon_font: SharedString,
}

impl EchopadApp {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let config = Config::load();
        let mut this = Self {
            outputs: audio::list_outputs(),
            player: None,
            status: "Add some sounds to get started".into(),
            device_menu_open: false,
            folders_menu_open: false,
            capturing: None,
            card_menu: None,
            art: cardsize::DEFAULT_ART,
            focus: cx.focus_handle(),
            manager: GlobalHotKeyManager::new().ok(),
            registered: HashMap::new(),
            playbacks: HashMap::new(),
            renaming: None,
            swallow_click: false,
            watcher: FolderWatcher::new(Duration::from_millis(700)).ok(),
            slider_bounds: Rc::default(),
            volume_drag: None,
            hovered_card: None,
            update: None,
            icon_font: if cx.text_system().all_font_names().iter().any(|n| n == ICONS_FLUENT) {
                ICONS_FLUENT.into()
            } else {
                ICONS_MDL2.into()
            },
            config,
        };
        this.reopen_player();

        // Watch saved folders and pick up files added/removed while the app was closed.
        let folders = this.config.watched_folders.clone();
        if let Some(w) = this.watcher.as_mut() {
            for f in &folders {
                let _ = w.watch(f);
            }
        }
        let (added, removed) =
            library::reconcile(&mut this.config.sounds, &this.config.watched_folders);
        if added + removed > 0 {
            this.status = format!("Folders synced: +{added} / -{removed}").into();
            this.save();
        }
        this.register_hotkeys();
        this.recompute_art();
        this.check_for_update(cx);

        // Poll global hotkeys and folder changes on the UI thread (it runs the Win32 message loop).
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(40)).await;
                let mut ids = vec![];
                while let Ok(ev) = GlobalHotKeyEvent::receiver().try_recv() {
                    if ev.state == HotKeyState::Pressed {
                        ids.push(ev.id);
                    }
                }
                let r = this.update(cx, |this, cx| {
                    // Hotkeys are unregistered while renaming; drop any already-queued presses.
                    let ids = if this.renaming.is_some() { vec![] } else { ids };
                    for id in ids {
                        match this.registered.get(&id).map(|(t, _)| t.clone()) {
                            Some(Target::Sound(sid)) => this.play(&sid, cx),
                            Some(Target::StopAll) => this.stop_all(cx),
                            None => {}
                        }
                    }
                    this.poll_watcher(cx);
                });
                if r.is_err() {
                    return;
                }
            }
        })
        .detach();
        this
    }

    /// Ask GitHub for the latest release, off the UI thread. Failures (offline, rate limit)
    /// are silent: the indicator just stays hidden.
    fn check_for_update(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move {
                    let agent: ureq::Agent = ureq::Agent::config_builder()
                        .timeout_global(Some(Duration::from_secs(10)))
                        .build()
                        .into();
                    let json = agent
                        .get(update::LATEST_URL)
                        .header("User-Agent", "echopad-update-check")
                        .header("Accept", "application/vnd.github+json")
                        .call()
                        .ok()?
                        .body_mut()
                        .read_to_string()
                        .ok()?;
                    update::available(&json, env!("CARGO_PKG_VERSION"))
                })
                .await;
            if let Some(release) = found {
                let _ = this.update(cx, |this, cx| {
                    this.update = Some(release);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Open the newer release's GitHub page in the default browser.
    fn open_update_page(&mut self, cx: &mut Context<Self>) {
        let Some(r) = &self.update else { return };
        // explorer hands an https URL to the default browser.
        self.status = match std::process::Command::new("explorer").arg(&r.url).spawn() {
            Ok(_) => format!("Opened the {} release page in your browser", r.tag),
            Err(e) => format!("Cannot open the {} release page: {e}", r.tag),
        }
        .into();
        cx.notify();
    }

    fn reopen_player(&mut self) {
        match Player::new(self.config.output_device.as_deref()) {
            Ok(p) => {
                self.playbacks.clear();
                self.player = Some(p);
            }
            Err(e) => {
                self.player = None;
                self.status = format!("Audio output error: {e}").into();
            }
        }
    }

    fn register_hotkeys(&mut self) {
        let Some(m) = &self.manager else { return };
        for (_, (_, hk)) in self.registered.drain() {
            let _ = m.unregister(hk);
        }
        // While renaming, every key goes to the text field: no global hotkeys at all.
        if self.renaming.is_some() {
            return;
        }
        let mut wanted: Vec<(Target, String)> = self
            .config
            .sounds
            .iter()
            .filter_map(|s| s.hotkey.clone().map(|h| (Target::Sound(s.id.clone()), h)))
            .collect();
        if let Some(h) = &self.config.stop_hotkey {
            wanted.push((Target::StopAll, h.clone()));
        }
        let mut failed = vec![];
        for (target, h) in wanted {
            match HotKey::from_str(&h).map_err(|e| e.to_string()).and_then(|hk| {
                m.register(hk).map_err(|e| e.to_string())?;
                Ok(hk)
            }) {
                Ok(hk) => {
                    self.registered.insert(hk.id(), (target, hk));
                }
                Err(_) => failed.push(keys::pretty(&h)),
            }
        }
        if !failed.is_empty() {
            self.status = format!("Could not register: {}", failed.join(", ")).into();
        }
    }

    /// Recompute the shared card art size from all set images.
    fn recompute_art(&mut self) {
        self.art = cardsize::art_size(
            self.config.sounds.iter().filter_map(|s| s.image.as_deref()).filter_map(cardsize::image_dims),
        );
    }

    fn save(&self) {
        self.config.save();
    }

    fn play(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(sound) = self.config.sounds.iter().find(|s| s.id == id) else { return };
        let (path, name, sound_volume) = (sound.path.clone(), sound.name.clone(), soundvol::multiplier(sound.gain_db));
        let Some(player) = &self.player else {
            self.status = "No audio output available".into();
            cx.notify();
            return;
        };
        match player.play(&path, self.config.volume * sound_volume) {
            Ok(pb) => {
                self.playbacks.insert(id.to_string(), pb);
                self.status = format!("Playing {name}").into();
            }
            Err(e) => self.status = format!("Cannot play {name}: {e}").into(),
        }
        cx.notify();
    }

    fn stop_all(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = &self.player {
            p.stop_all();
        }
        self.playbacks.clear();
        self.status = "Stopped".into();
        cx.notify();
    }

    fn add_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let n = library::add_paths(&mut self.config.sounds, paths);
        self.status = format!("Added {n} sound(s)").into();
        self.save();
        cx.notify();
    }

    fn add_folder(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        let n = library::add_paths(&mut self.config.sounds, library::scan_folder(&dir));
        if !self.config.watched_folders.contains(&dir) {
            if let Some(w) = self.watcher.as_mut() {
                let _ = w.watch(&dir);
            }
            self.config.watched_folders.push(dir.clone());
        }
        self.status = format!("Added {n} sound(s); watching {}", dir.display()).into();
        self.save();
        cx.notify();
    }

    /// Show a watched folder in Windows Explorer.
    fn open_folder(&mut self, idx: usize, cx: &mut Context<Self>) {
        let Some(dir) = self.config.watched_folders.get(idx) else { return };
        // Explorer's exit code is unreliable (often 1 on success), so only a spawn failure counts.
        if let Err(e) = std::process::Command::new("explorer").arg(dir).spawn() {
            self.status = format!("Cannot open {}: {e}", dir.display()).into();
            cx.notify();
        }
    }

    fn stop_watching(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx < self.config.watched_folders.len() {
            let dir = self.config.watched_folders.remove(idx);
            if let Some(w) = self.watcher.as_mut() {
                w.unwatch(&dir);
            }
            self.status = format!("Stopped watching {}", dir.display()).into();
            self.save();
            cx.notify();
        }
    }

    fn poll_watcher(&mut self, cx: &mut Context<Self>) {
        let ready = self.watcher.as_mut().map(|w| w.poll_ready()).unwrap_or(false);
        if !ready {
            return;
        }
        let (added, removed) =
            library::reconcile(&mut self.config.sounds, &self.config.watched_folders);
        if added + removed > 0 {
            self.status = format!("Folder update: +{added} / -{removed} sound(s)").into();
            self.save();
            if removed > 0 {
                self.register_hotkeys();
                self.recompute_art();
            }
            cx.notify();
        }
    }

    fn pick_files(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let files = rfd::AsyncFileDialog::new()
                .add_filter("Audio", library::AUDIO_EXTS)
                .pick_files()
                .await;
            if let Some(files) = files {
                let paths = files.into_iter().map(|f| f.path().to_path_buf()).collect();
                let _ = this.update(cx, |this, cx| this.add_paths(paths, cx));
            }
        })
        .detach();
    }

    fn pick_folder(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            if let Some(dir) = rfd::AsyncFileDialog::new().pick_folder().await {
                let dir = dir.path().to_path_buf();
                let _ = this.update(cx, |this, cx| this.add_folder(dir, cx));
            }
        })
        .detach();
    }

    fn pick_image(&mut self, id: String, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let file = rfd::AsyncFileDialog::new()
                .add_filter("Image", &["png", "jpg", "jpeg", "gif", "webp", "bmp"])
                .pick_file()
                .await;
            if let Some(f) = file {
                let path = f.path().to_path_buf();
                let _ = this.update(cx, |this, cx| {
                    if let Some(s) = this.config.sounds.iter_mut().find(|s| s.id == id) {
                        s.image = Some(path);
                    }
                    this.recompute_art();
                    this.save();
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn remove(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.renaming.as_ref().is_some_and(|(rid, _)| rid == id) {
            self.end_rename(false);
        }
        self.config.sounds.retain(|s| s.id != id);
        self.save();
        self.register_hotkeys();
        self.recompute_art();
        cx.notify();
    }

    fn select_device(&mut self, name: String, cx: &mut Context<Self>) {
        self.config.output_device = Some(name);
        self.device_menu_open = false;
        self.reopen_player();
        self.save();
        cx.notify();
    }

    /// Set one sound's gain in dB (applied live if it is playing). Saved when the drag ends.
    fn set_sound_volume(&mut self, id: &str, db: f32, cx: &mut Context<Self>) {
        let Some(s) = self.config.sounds.iter_mut().find(|s| s.id == id) else { return };
        if s.gain_db == db {
            return;
        }
        s.gain_db = db;
        self.status = format!("{}: gain {}", s.name, soundvol::label(db)).into();
        if let Some(pb) = self.playbacks.get(id) {
            pb.set_volume(self.config.volume * soundvol::multiplier(db));
        }
        cx.notify();
    }

    /// Move `id`'s slider to the pointer's x position.
    fn drag_sound_volume(&mut self, id: &str, x: gpui::Pixels, cx: &mut Context<Self>) {
        let Some(b) = self.slider_bounds.borrow().get(id).copied() else { return };
        let db = soundvol::db_at(f32::from(x), f32::from(b.origin.x), f32::from(b.size.width));
        self.set_sound_volume(id, db, cx);
    }

    fn end_volume_drag(&mut self, cx: &mut Context<Self>) {
        if self.volume_drag.take().is_some() {
            self.save();
            cx.notify();
        }
    }

    fn set_volume(&mut self, v: f32, cx: &mut Context<Self>) {
        self.config.volume = v;
        self.save();
        cx.notify();
    }

    fn clear_image(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(s) = self.config.sounds.iter_mut().find(|s| s.id == id) {
            s.image = None;
        }
        self.recompute_art();
        self.status = "Image removed".into();
        self.save();
        cx.notify();
    }

    fn clear_hotkey(&mut self, slot: Capture, cx: &mut Context<Self>) {
        self.assign_hotkey(&slot, None);
        self.status = "Hotkey removed".into();
        cx.notify();
    }

    fn start_rename(&mut self, id: String, cx: &mut Context<Self>) {
        self.capturing = None;
        let Some(s) = self.config.sounds.iter().find(|s| s.id == id) else { return };
        self.renaming = Some((id, TextEdit::new(&s.name)));
        self.register_hotkeys(); // unregisters all while renaming
        self.status = "Renaming: Enter or click outside saves, Esc cancels (hotkeys paused)".into();
        cx.notify();
    }

    /// End the rename, saving the typed name unless `save` is false or it is empty.
    fn end_rename(&mut self, save: bool) {
        let Some((id, edit)) = self.renaming.take() else { return };
        let text = edit.text();
        let name = text.trim();
        if !save || name.is_empty() {
            self.status = "Rename cancelled".into();
        } else {
            if let Some(s) = self.config.sounds.iter_mut().find(|s| s.id == id) {
                s.name = name.to_string();
                self.status = format!("Renamed to {name}").into();
            }
            self.save();
        }
        self.register_hotkeys();
    }

    fn commit_rename(&mut self) {
        self.end_rename(true);
    }

    fn on_rename_key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        let Some((_, edit)) = self.renaming.as_mut() else { return };
        let k = &ev.keystroke;
        let m = &k.modifiers;
        // AltGr arrives as Ctrl+Alt on Windows; treat it as typing, not a shortcut.
        let ctrl = (m.control && !m.alt) || m.platform;
        let shift = m.shift;
        let to_clipboard = |cx: &mut Context<Self>, t: Option<String>| {
            if let Some(t) = t {
                cx.write_to_clipboard(ClipboardItem::new_string(t));
            }
        };
        match k.key.as_str() {
            "enter" => self.end_rename(true),
            "escape" => self.end_rename(false),
            "left" => edit.left(shift, ctrl),
            "right" => edit.right(shift, ctrl),
            "home" => edit.home(shift),
            "end" => edit.end(shift),
            "backspace" => edit.backspace(ctrl),
            "delete" if shift && !ctrl => to_clipboard(cx, edit.cut()),
            "delete" => edit.delete(ctrl),
            "insert" if ctrl => to_clipboard(cx, edit.copy()),
            "insert" if shift => {
                if let Some(t) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    edit.insert(&t);
                }
            }
            "a" if ctrl => edit.select_all(),
            "c" if ctrl => to_clipboard(cx, edit.copy()),
            "x" if ctrl => to_clipboard(cx, edit.cut()),
            "v" if ctrl => {
                if let Some(t) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    edit.insert(&t);
                }
            }
            "z" if ctrl && shift => edit.redo(),
            "z" if ctrl => edit.undo(),
            "y" if ctrl => edit.redo(),
            // Other shortcuts and non-text keys (Tab, Up/Down, F-keys…) are swallowed.
            _ if ctrl => {}
            _ => {
                if let Some(ch) = &k.key_char {
                    edit.insert(ch);
                }
            }
        }
        cx.notify();
    }

    fn start_capture(&mut self, c: Capture, cx: &mut Context<Self>) {
        self.commit_rename();
        self.capturing = Some(c);
        self.status = "Press a key combo (Esc cancel, Backspace clear)".into();
        cx.notify();
    }

    /// Name of whatever already uses `hk`, ignoring the slot being edited.
    fn hotkey_owner(&self, hk: &str, editing: &Capture) -> Option<String> {
        if *editing != Capture::Stop && self.config.stop_hotkey.as_deref() == Some(hk) {
            return Some("Stop all".into());
        }
        self.config
            .sounds
            .iter()
            .find(|s| *editing != Capture::Sound(s.id.clone()) && s.hotkey.as_deref() == Some(hk))
            .map(|s| s.name.clone())
    }

    fn assign_hotkey(&mut self, slot: &Capture, hk: Option<String>) {
        match slot {
            Capture::Stop => self.config.stop_hotkey = hk,
            Capture::Sound(id) => {
                if let Some(s) = self.config.sounds.iter_mut().find(|s| s.id == *id) {
                    s.hotkey = hk;
                }
            }
        }
        self.capturing = None;
        self.save();
        self.register_hotkeys();
    }

    fn on_key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        if self.renaming.is_some() {
            self.on_rename_key(ev, cx);
            return;
        }
        let Some(slot) = self.capturing.clone() else {
            if ev.keystroke.key == "escape" && self.card_menu.take().is_some() {
                cx.notify();
            }
            return;
        };
        let k = &ev.keystroke;
        match k.key.as_str() {
            "escape" => {
                self.capturing = None;
                self.status = "Hotkey cancelled".into();
            }
            "backspace" | "delete" => {
                self.assign_hotkey(&slot, None);
                self.status = "Hotkey cleared".into();
            }
            key => {
                let m = &k.modifiers;
                let Some(hk) = keys::to_hotkey(m.control, m.alt, m.shift, m.platform, key) else {
                    // Modifier-only or unsupported key: keep waiting.
                    return;
                };
                if let Some(owner) = self.hotkey_owner(&hk, &slot) {
                    self.status =
                        format!("{} is already used by {owner}", keys::pretty(&hk)).into();
                } else {
                    self.status = format!("Hotkey set to {}", keys::pretty(&hk)).into();
                    self.assign_hotkey(&slot, Some(hk));
                }
            }
        }
        cx.notify();
    }

    // ---------- rendering ----------

    fn button(
        &self,
        id: &'static str,
        label: &str,
        primary: bool,
        cx: &mut Context<Self>,
        f: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        self.button_base(id, primary, cx, f).child(label.to_uppercase())
    }

    /// Toolbar button with an icon-font glyph before its label.
    fn icon_label_button(
        &self,
        id: &'static str,
        glyph: &'static str,
        label: &str,
        cx: &mut Context<Self>,
        f: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        self.button_base(id, false, cx, f)
            .flex()
            .items_center()
            .gap_1p5()
            .child(div().font_family(self.icon_font.clone()).child(glyph))
            .child(label.to_uppercase())
    }

    /// Shared toolbar button styling and click handling, without content.
    fn button_base(
        &self,
        id: &'static str,
        primary: bool,
        cx: &mut Context<Self>,
        f: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .px_3()
            .py_1p5()
            .rounded_lg()
            .cursor_pointer()
            .font_family(MONO)
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(if primary { 0x04130c } else { TEXT }))
            .bg(rgb(if primary { GREEN } else { SURFACE }))
            .border_1()
            .border_color(rgb(if primary { GREEN } else { BORDER }))
            .hover(|s| s.bg(rgb(if primary { 0x5ce6ae } else { SURFACE_HI })))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| f(this, cx)))
    }

    fn chip(
        &self,
        id: SharedString,
        label: String,
        active: bool,
        cx: &mut Context<Self>,
        f: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        div()
            .id(id)
            .px_2()
            .py_1()
            .rounded_full()
            .cursor_pointer()
            .font_family(MONO)
            .text_xs()
            .text_color(rgb(if active { AMBER } else { MUTED }))
            .bg(rgb(if active { AMBER_DIM } else { BG }))
            .border_1()
            .border_color(rgb(if active { AMBER_BORDER } else { BORDER }))
            .hover(|s| s.bg(rgb(SURFACE_HI)))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                f(this, cx)
            }))
            .child(label)
    }

    /// "Stop all" as one split button: the left part stops every sound, the right part shows
    /// its hotkey and starts capturing a new one (Backspace while capturing clears it).
    fn stop_button(&self, cx: &mut Context<Self>) -> gpui::Div {
        let capturing = self.capturing == Some(Capture::Stop);
        let key = self.config.stop_hotkey.as_deref().map(keys::pretty);
        let (key_label, key_color, key_bg) = match (&key, capturing) {
            (_, true) => ("Press keys…".to_string(), AMBER, AMBER_DIM),
            (Some(k), false) => (k.clone(), AMBER, SURFACE),
            (None, false) => ("+ KEY".to_string(), MUTED, SURFACE),
        };
        let stop = div()
            .id("stop")
            .flex()
            .items_center()
            .gap_1p5()
            .px_3()
            .py_1p5()
            .rounded_l_lg()
            .cursor_pointer()
            .bg(rgb(SURFACE))
            .hover(|s| s.bg(rgb(SURFACE_HI)))
            .on_click(cx.listener(|t, _: &ClickEvent, _, cx| t.stop_all(cx)))
            .child(div().font_family(self.icon_font.clone()).text_xs().child(ICON_STOP))
            .child("STOP ALL");
        let hotkey = div()
            .id("stop-key")
            .px_2()
            .py_1p5()
            .rounded_r_lg()
            .cursor_pointer()
            .text_color(rgb(key_color))
            .bg(rgb(key_bg))
            .hover(|s| s.bg(rgb(SURFACE_HI)))
            .on_click(cx.listener(|t, _: &ClickEvent, _, cx| t.start_capture(Capture::Stop, cx)))
            .child(key_label);
        div()
            .flex()
            .items_stretch()
            .rounded_lg()
            .border_1()
            .border_color(rgb(if capturing { AMBER_BORDER } else { BORDER }))
            .font_family(MONO)
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(TEXT))
            .child(stop)
            .child(div().w(px(1.)).bg(rgb(if capturing { AMBER_BORDER } else { BORDER })))
            .child(hotkey)
    }

    /// Small square button showing one icon-font glyph. `danger` turns it amber on hover.
    fn icon_button(
        &self,
        id: SharedString,
        glyph: &'static str,
        danger: bool,
        cx: &mut Context<Self>,
        f: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        div()
            .id(id)
            .flex_none()
            .size(px(26.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .cursor_pointer()
            .font_family(self.icon_font.clone())
            .text_sm()
            .text_color(rgb(MUTED))
            .bg(rgb(BG))
            .border_1()
            .border_color(rgb(BORDER))
            .hover(move |s| s.bg(rgb(SURFACE_HI)).text_color(rgb(if danger { AMBER } else { TEXT })))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                f(this, cx)
            }))
            .child(glyph)
    }

    /// One row in a card's burger menu. Closes the menu, then runs `f`.
    fn menu_item(
        &self,
        id: SharedString,
        label: &str,
        danger: bool,
        cx: &mut Context<Self>,
        f: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        div()
            .id(id)
            .px_3()
            .py_1p5()
            .rounded_md()
            .cursor_pointer()
            .text_sm()
            .text_color(rgb(if danger { AMBER } else { TEXT }))
            .hover(|s| s.bg(rgb(SURFACE_HI)))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.card_menu = None;
                f(this, cx);
                cx.notify();
            }))
            .child(label.to_string())
    }

    fn card_menu(&self, s: &Sound, cx: &mut Context<Self>) -> impl IntoElement {
        let id = s.id.clone();
        let (id_img, id_clr_img, id_key, id_clr_key, id_rm, id_ren) =
            (id.clone(), id.clone(), id.clone(), id.clone(), id.clone(), id.clone());
        let mut menu = div()
            .id(SharedString::from(format!("menu-{id}")))
            .w(px(168.))
            .p_1()
            .rounded_lg()
            .bg(rgb(SURFACE))
            .border_1()
            .border_color(rgb(BORDER))
            .shadow(lift_shadow())
            .flex()
            .flex_col()
            // Clicks inside the menu must not reach the card (which would play the sound),
            // nor the root's click-outside handler (which would close the menu).
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_: &ClickEvent, _, cx| cx.stop_propagation())
            .child(self.menu_item(
                SharedString::from(format!("m-ren-{id}")),
                "Rename…",
                false,
                cx,
                move |this, cx| this.start_rename(id_ren.clone(), cx),
            ))
            .child(self.menu_item(
                SharedString::from(format!("m-img-{id}")),
                if s.image.is_some() { "Change image…" } else { "Set image…" },
                false,
                cx,
                move |this, cx| this.pick_image(id_img.clone(), cx),
            ));
        if s.image.is_some() {
            menu = menu.child(self.menu_item(
                SharedString::from(format!("m-clr-img-{id}")),
                "Remove image",
                false,
                cx,
                move |this, cx| this.clear_image(&id_clr_img, cx),
            ));
        }
        menu = menu.child(self.menu_item(
            SharedString::from(format!("m-key-{id}")),
            if s.hotkey.is_some() { "Change hotkey…" } else { "Set hotkey…" },
            false,
            cx,
            move |this, cx| this.start_capture(Capture::Sound(id_key.clone()), cx),
        ));
        if s.hotkey.is_some() {
            menu = menu.child(self.menu_item(
                SharedString::from(format!("m-clr-key-{id}")),
                "Remove hotkey",
                false,
                cx,
                move |this, cx| this.clear_hotkey(Capture::Sound(id_clr_key.clone()), cx),
            ));
        }
        menu.child(div().h(px(1.)).my_1().bg(rgb(BORDER))).child(self.menu_item(
            SharedString::from(format!("m-rm-{id}")),
            "Remove sound",
            true,
            cx,
            move |this, cx| this.remove(&id_rm, cx),
        ))
    }

    fn card(&self, s: &Sound, cx: &mut Context<Self>) -> AnyElement {
        let id = s.id.clone();
        // None: not playing. Files that don't report a length show a full border.
        let progress = self.playbacks.get(&s.id).map(|p| p.progress().unwrap_or(1.0));
        let renaming = self.renaming.as_ref().filter(|(rid, _)| *rid == s.id).map(|(_, e)| e);
        let is_renaming = renaming.is_some();
        let capturing = self.capturing == Some(Capture::Sound(s.id.clone()));
        let menu_open = self.card_menu.as_deref() == Some(s.id.as_str());
        let (aw, ah) = self.art;

        // GPUI's overflow_hidden clips to a rectangle, so the art rounds its own top corners.
        let art = match &s.image {
            Some(p) => img(p.clone())
                .w_full()
                .h(px(ah))
                .rounded_t_xl()
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            None => {
                let tile = TILES[s.name.bytes().map(|b| b as usize).sum::<usize>() % TILES.len()];
                div()
                    .w_full()
                    .h(px(ah))
                    .rounded_t_xl()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgb(tile))
                    .text_3xl()
                    .text_color(rgb(0xffffff))
                    .child(s.name.chars().next().unwrap_or('?').to_uppercase().to_string())
                    .into_any_element()
            }
        };

        // Bottom row: name, plus the hotkey label in the bottom-right corner when set.
        let mut info = div()
            .h(px(40.))
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .child(match renaming {
                Some(edit) => {
                    // Monospace so the visible window (in chars) matches the field width:
                    // field inner width = card - px_3*2 - border - px_1*2 - caret.
                    let fit = ((aw - 36.) / MONO_CHAR_W).floor().max(4.) as usize;
                    let (vs, ve) = edit.view(fit);
                    let (a, b) = edit
                        .selection()
                        .map(|(s, e)| (s.clamp(vs, ve), e.clamp(vs, ve)))
                        .unwrap_or((edit.cursor, edit.cursor));
                    let mut line = div()
                        .flex()
                        .items_center()
                        .whitespace_nowrap()
                        .child(edit.slice(vs, a));
                    if a == b {
                        line = line.child(div().w(px(1.)).h(px(16.)).bg(rgb(TEXT)));
                    } else {
                        line = line.child(div().bg(rgb(0x1f5f6e)).child(edit.slice(a, b)));
                    }
                    line = line.child(edit.slice(b, ve));
                    div()
                        .id(SharedString::from(format!("rename-{id}")))
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .px_1()
                        .rounded_sm()
                        .border_1()
                        .border_color(rgb(CYAN))
                        .bg(rgb(BG))
                        .font_family(MONO)
                        .text_sm()
                        .text_color(rgb(TEXT))
                        .overflow_hidden()
                        .cursor_text()
                        // Clicks inside the field keep editing: they reach neither the
                        // click-outside handler on the root nor the card (which would play).
                        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(|_: &ClickEvent, _, cx| cx.stop_propagation())
                        .child(line)
                        .into_any_element()
                }
                None => div()
                    .flex_1()
                    .min_w_0()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(TEXT))
                    .truncate()
                    .child(s.name.clone())
                    .into_any_element(),
            });
        let key_label = if is_renaming {
            None
        } else if capturing {
            Some("Press keys…".to_string())
        } else {
            s.hotkey.as_deref().map(keys::pretty)
        };
        if let Some(label) = key_label {
            info = info.child(
                div()
                    .flex_none()
                    .px_1p5()
                    .py_0p5()
                    .rounded_md()
                    .font_family(MONO)
                    .text_xs()
                    .text_color(rgb(AMBER))
                    .bg(rgb(AMBER_DIM))
                    .border_1()
                    .border_color(rgb(AMBER_BORDER))
                    .child(label),
            );
        }

        let id_burger = id.clone();
        let burger = div()
            .id(SharedString::from(format!("burger-{id}")))
            .absolute()
            .top_2()
            .right_2()
            .size(px(26.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .cursor_pointer()
            .text_sm()
            .text_color(rgb(TEXT))
            .bg(rgba(if menu_open { 0x1a1a1aff } else { 0x000000a0 }))
            .border_1()
            .border_color(rgb(if menu_open { CYAN } else { BORDER }))
            .hover(|s| s.bg(rgb(SURFACE_HI)))
            // The burger toggles the menu itself; keep the root from closing it first.
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.card_menu =
                    if this.card_menu.as_deref() == Some(id_burger.as_str()) { None } else { Some(id_burger.clone()) };
                cx.notify();
            }))
            .child("☰");

        let id_play = id.clone();
        let id_hover = id.clone();
        let card_hovered = self.hovered_card.as_deref() == Some(id.as_str());
        let mut card = div()
            .id(SharedString::from(format!("card-{id}")))
            .relative()
            .w(px(aw))
            .rounded_xl()
            .bg(rgb(SURFACE))
            .border_1()
            .border_color(rgb(if progress.is_some() { CYAN_DIM } else { BORDER }))
            .cursor_pointer()
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                let was = this.hovered_card.as_deref() == Some(id_hover.as_str());
                if *hovered && !was {
                    this.hovered_card = Some(id_hover.clone());
                    cx.notify();
                } else if !*hovered && was {
                    this.hovered_card = None;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                // A click that just ended a rename, or closes an open menu, does not play.
                if std::mem::take(&mut this.swallow_click) {
                    return;
                }
                if this.card_menu.take().is_some() {
                    cx.notify();
                } else {
                    this.play(&id_play, cx);
                }
            }))
            .child(art)
            .child(info)
            .child(self.volume_slider(s, cx));

        if let Some(frac) = progress {
            // Progress border: a cyan stroke running clockwise from the top-center, drawn over
            // the 1px border (stroke centered 1px in, radius matches rounded_xl minus that inset).
            card = card.child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                        let pts = border::progress_outline(w - 2., h - 2., 11., frac);
                        if pts.is_empty() {
                            return;
                        }
                        let at = |(x, y): (f32, f32)| {
                            point(bounds.origin.x + px(x + 1.), bounds.origin.y + px(y + 1.))
                        };
                        let mut path = PathBuilder::stroke(px(2.));
                        path.move_to(at(pts[0]));
                        for &p in &pts[1..] {
                            path.line_to(at(p));
                        }
                        if let Ok(path) = path.build() {
                            window.paint_path(path, rgb(CYAN));
                        }
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            );
        }
        card = card.child(burger);

        if menu_open {
            // Deferred so the menu paints above neighbouring cards.
            card = card.child(
                div()
                    .absolute()
                    .top(px(38.))
                    .right_2()
                    .child(deferred(self.card_menu(s, cx)).with_priority(1)),
            );
        }
        card.with_spring(
            SharedString::from(format!("card-hover-{id}")),
            SpringAnimation::new(UI_SPRING).to(card_hovered),
            |card, t| card.bg(mix(SURFACE, SURFACE_HI, t.0)),
        )
        .into_any_element()
    }

    /// Per-sound gain slider (dB) at the bottom of a card: drag or click to set, double-click
    /// resets to 0 dB. The fill runs from the 0 dB tick to the knob; boosts show in amber.
    fn volume_slider(&self, s: &Sound, cx: &mut Context<Self>) -> impl IntoElement {
        let id = s.id.clone();
        let db = s.gain_db;
        let frac = soundvol::fraction(db);
        let zero = soundvol::fraction(0.0);
        let dragging = self.volume_drag.as_deref() == Some(s.id.as_str());
        let boosted = db > 0.0;
        let bounds_store = self.slider_bounds.clone();
        let bounds_id = id.clone();
        let id_fx = id.clone();

        let track = div()
            .id(SharedString::from(format!("vol-track-{id}")))
            .relative()
            .flex_1()
            .h(px(16.))
            .cursor_pointer()
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                    // Keep the root's click-outside handler and the card's play from firing.
                    cx.stop_propagation();
                    if this.renaming.is_some() {
                        this.commit_rename();
                    }
                    this.card_menu = None;
                    this.swallow_click = true;
                    if ev.click_count >= 2 {
                        this.set_sound_volume(&id, 0.0, cx);
                        this.save();
                    } else {
                        this.volume_drag = Some(id.clone());
                        this.drag_sound_volume(&id, ev.position.x, cx);
                    }
                }),
            )
            .on_click(|_: &ClickEvent, _, cx| cx.stop_propagation())
            // Rail, fill, 100% tick, knob.
            .child(div().absolute().left_0().right_0().top(px(6.)).h(px(4.)).rounded_full().bg(rgb(0x1f1f1f)).shadow(recess_shadow()))
            .child(
                div()
                    .absolute()
                    .left(gpui::relative(frac.min(zero)))
                    .top(px(6.))
                    .h(px(4.))
                    .w(gpui::relative((frac - zero).abs()))
                    .rounded_full()
                    .with_spring(
                        SharedString::from(format!("vol-fill-{id_fx}")),
                        SpringAnimation::new(UI_SPRING).to(boosted),
                        |fill, t| fill.bg(mix(GREEN, AMBER, t.0)),
                    ),
            )
            .child(div().absolute().left(gpui::relative(zero)).top(px(3.)).w(px(1.)).h(px(10.)).bg(rgb(MUTED)))
            .child(
                div()
                    .absolute()
                    .left(gpui::relative(frac))
                    .ml(px(-6.))
                    .top(px(2.))
                    .size(px(12.))
                    .rounded_full()
                    .bg(rgb(TEXT))
                    .border_2()
                    .with_spring(
                        SharedString::from(format!("vol-knob-{id_fx}")),
                        SpringAnimation::new(UI_SPRING).to(dragging),
                        |knob, t| knob.border_color(mix(SURFACE, CYAN, t.0)),
                    ),
            )
            .child(
                canvas(
                    move |bounds, _, _| {
                        bounds_store.borrow_mut().insert(bounds_id, bounds);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            );

        div()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .pb(px(10.))
            .child(track)
            .child(
                div()
                    .w(px(52.))
                    .flex()
                    .justify_end()
                    .font_family(MONO)
                    .text_xs()
                    .text_color(rgb(if boosted { AMBER } else if db < 0.0 { TEXT } else { MUTED }))
                    .child(soundvol::label(db)),
            )
    }

    fn volume_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let level = (self.config.volume * 10.0).round() as usize;
        let mut row = div().flex().items_center().gap_1();
        for i in 0..10usize {
            row = row.child(
                div()
                    .id(SharedString::from(format!("vol-{i}")))
                    .w(px(8.))
                    .h(px(18.))
                    .rounded_sm()
                    .cursor_pointer()
                    .bg(rgb(if i < level { GREEN } else { 0x1f1f1f }))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.set_volume((i + 1) as f32 / 10.0, cx)
                    })),
            );
        }
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(self.label("VOL"))
            .child(row)
            .child(
                div()
                    .w(px(34.))
                    .font_family(MONO)
                    .text_xs()
                    .text_color(rgb(TEXT))
                    .child(format!("{}%", (self.config.volume * 100.0).round() as u32)),
            )
    }

    /// Small monospace section label, like "SOUNDS" or "VOL".
    fn label(&self, text: &str) -> gpui::Div {
        div().font_family(MONO).text_xs().text_color(rgb(MUTED)).child(text.to_string())
    }

    /// Floating panel with a title row and, when `close` is set, a ✕ that runs it.
    /// Callers set the position.
    fn popup(
        &self,
        id: &'static str,
        title: &str,
        cx: &mut Context<Self>,
        close: Option<fn(&mut Self, &mut Context<Self>)>,
    ) -> gpui::Div {
        let mut header = div()
            .flex()
            .items_center()
            .px_2()
            .pb_1()
            .child(div().flex_1().child(self.label(title)));
        if let Some(close) = close {
            header = header.child(self.chip(SharedString::from(id), "✕".into(), false, cx, close));
        }
        div()
            .absolute()
            .right(px(24.))
            .w(px(360.))
            .p_2()
            .rounded_lg()
            .bg(rgb(SURFACE))
            .border_1()
            .border_color(rgb(BORDER))
            .shadow(lift_shadow())
            .flex()
            .flex_col()
            .gap_1()
            .child(header)
    }
}

/// Drop shadow for floating menus/popups: near-black on the #0a0a0a grid is only visible when
/// fairly opaque, so a tight contact shadow plus a wide soft one.
fn lift_shadow() -> Vec<gpui::BoxShadow> {
    let black = |a: f32| gpui::hsla(0., 0., 0., a);
    vec![
        gpui::BoxShadow::new(px(0.), px(2.), black(0.5)).blur_radius(px(4.)),
        gpui::BoxShadow::new(px(0.), px(10.), black(0.6)).blur_radius(px(24.)).spread_radius(px(-2.)),
    ]
}

/// Subtle inset shadow so tracks read as recessed into the card.
fn recess_shadow() -> Vec<gpui::BoxShadow> {
    vec![gpui::BoxShadow::new(px(0.), px(1.), gpui::hsla(0., 0., 0., 0.7)).blur_radius(px(2.)).inset()]
}

fn short(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(max).collect::<String>())
    }
}

impl Render for EchopadApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Drop finished playbacks; keep redrawing every frame while any progress border runs.
        self.playbacks.retain(|_, p| !p.done());
        if !self.playbacks.is_empty() {
            window.request_animation_frame();
        }
        let device_label =
            short(self.config.output_device.as_deref().unwrap_or("Default output"), 39);
        let folders_label = format!("Folders ({})", self.config.watched_folders.len());

        let topbar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_3()
            .px_6()
            .py_3()
            .border_b_1()
            .border_color(rgb(BORDER))
            .child(
                // gpui has no real baseline alignment (items_baseline falls back to box
                // bottoms) and centers text in a 1.618x line box, so centered 18px Segoe UI
                // sits ~4px lower than 12px Consolas. Bottom-aligning the boxes leaves a 1.4px
                // gap (from the fonts' win metrics) that the label's margin closes. The 2px
                // bottom margin lifts the pair 1px so its cap height lines up with the
                // centered toolbar items on the right.
                div()
                    .flex()
                    .items_end()
                    .gap_2()
                    .mb(px(2.))
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(TEXT))
                            .child("Echopad"),
                    )
                    .child(self.label("· SOUNDBOARD").mb(px(1.4))),
            )
            .child(div().flex_1())
            .child(self.label("OUTPUT"))
            .child(
                // Stops the mouse-down so the root's "click outside closes it" doesn't fire
                // first and turn this toggle into close-then-reopen.
                div()
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(self.icon_label_button("device", ICON_VOLUME, &device_label, cx, |t, cx| {
                        t.device_menu_open = !t.device_menu_open;
                        t.folders_menu_open = false;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(div().text_xs().text_color(rgb(if self.player.is_some() { GREEN } else { AMBER })).child("●"))
                    .child(self.label(if self.player.is_some() { "READY" } else { "NO OUTPUT" })),
            );

        let stop_group = self.stop_button(cx);

        let toolbar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .px_6()
            .py_3()
            // The sound count lives in the footer; the toolbar keeps only actions, right-aligned.
            .child(div().flex_1())
            .child(self.button("add-files", "Add files", true, cx, |t, cx| t.pick_files(cx)))
            .child(self.button("add-folder", "Add folder", false, cx, |t, cx| t.pick_folder(cx)))
            .child(self.button("folders", &folders_label, false, cx, |t, cx| {
                t.folders_menu_open = !t.folders_menu_open;
                t.device_menu_open = false;
                cx.notify();
            }))
            .child(div().w(px(1.)).h(px(20.)).mx_1().bg(rgb(BORDER)))
            .child(self.volume_bar(cx))
            .child(div().w(px(1.)).h(px(20.)).mx_1().bg(rgb(BORDER)))
            .child(stop_group);

        let body = if self.config.sounds.is_empty() {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(rgb(MUTED))
                .child("No sounds yet. Use “Add files” or “Add folder”.")
                .into_any_element()
        } else {
            let cards: Vec<AnyElement> =
                self.config.sounds.clone().iter().map(|s| self.card(s, cx)).collect();
            div()
                .id("grid")
                .flex_1()
                .overflow_y_scroll()
                .p_6()
                .child(div().flex().flex_wrap().gap_4().children(cards))
                .into_any_element()
        };

        let footer = div()
            .flex()
            .items_center()
            .gap_3()
            .px_6()
            .py_2()
            .border_t_1()
            .border_color(rgb(BORDER))
            .font_family(MONO)
            .text_xs()
            .text_color(rgb(MUTED))
            .children(self.update.as_ref().map(|r| {
                div()
                    .id("update")
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py_0p5()
                    .rounded_full()
                    .cursor_pointer()
                    .text_color(rgb(GREEN))
                    .bg(rgb(GREEN_DIM))
                    .border_1()
                    .border_color(rgb(GREEN))
                    .hover(|s| s.bg(rgb(SURFACE_HI)))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.open_update_page(cx)))
                    .child(div().font_family(self.icon_font.clone()).child(ICON_DOWNLOAD))
                    .child(format!("UPDATE {}", r.tag))
            }))
            .child(div().flex_1().truncate().child(self.status.clone()))
            .child(format!(
                "{} SOUNDS · {} WATCHED",
                self.config.sounds.len(),
                self.config.watched_folders.len()
            ));

        let mut root = div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| this.on_key(ev, cx)))
            // Any click outside the rename field saves the rename, and any click outside an
            // open card menu or the output-device menu closes it (the field, the menu and its burger stop propagation).
            // Either way the click that follows must not play a sound.
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| {
                    let renaming = this.renaming.is_some();
                    let menu_open = this.card_menu.take().is_some()
                        | std::mem::take(&mut this.device_menu_open);
                    this.swallow_click = renaming || menu_open;
                    if renaming {
                        this.commit_rename();
                    }
                    if this.swallow_click {
                        cx.notify();
                    }
                }),
            )
            // Slider drags continue anywhere in the window and end on release.
            .on_mouse_move(cx.listener(|this, ev: &gpui::MouseMoveEvent, _, cx| {
                let Some(id) = this.volume_drag.clone() else { return };
                if ev.pressed_button == Some(gpui::MouseButton::Left) {
                    this.drag_sound_volume(&id, ev.position.x, cx);
                } else {
                    this.end_volume_drag(cx);
                }
            }))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|this, _: &gpui::MouseUpEvent, _, cx| this.end_volume_drag(cx)),
            )
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(BG))
            .text_color(rgb(TEXT))
            .child(topbar)
            .child(toolbar)
            .child(body)
            .child(footer);

        if self.device_menu_open {
            // No ✕: a click anywhere outside closes it (root mouse-down handler).
            let mut menu = self
                .popup("device-close", "OUTPUT DEVICE", cx, None)
                .top(px(64.))
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation());
            if self.outputs.is_empty() {
                menu = menu.child(
                    div().p_2().text_sm().text_color(rgb(MUTED)).child("No output devices found"),
                );
            }
            for (i, name) in self.outputs.iter().enumerate() {
                let n = name.clone();
                let selected = self.config.output_device.as_deref() == Some(name.as_str());
                menu = menu.child(
                    div()
                        .id(SharedString::from(format!("dev-{i}")))
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .cursor_pointer()
                        .text_sm()
                        .bg(rgb(if selected { GREEN_DIM } else { SURFACE }))
                        .text_color(rgb(if selected { GREEN } else { TEXT }))
                        .hover(|s| s.bg(rgb(SURFACE_HI)))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.select_device(n.clone(), cx)
                        }))
                        .child(name.clone()),
                );
            }
            root = root.child(menu);
        }

        if self.folders_menu_open {
            // Bottom-right, above the footer, so it never covers the toolbar buttons.
            let mut menu = self
                .popup(
                    "folders-close",
                    "WATCHED FOLDERS",
                    cx,
                    Some(|t, cx| {
                        t.folders_menu_open = false;
                        cx.notify();
                    }),
                )
            .bottom(px(48.));
            if self.config.watched_folders.is_empty() {
                menu = menu.child(
                    div()
                        .p_2()
                        .text_sm()
                        .text_color(rgb(MUTED))
                        .child("No watched folders. “Add folder” watches it for new files."),
                );
            }
            for (i, dir) in self.config.watched_folders.iter().enumerate() {
                menu = menu.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .py_1()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_sm()
                                .truncate()
                                .child(dir.display().to_string()),
                        )
                        .child(self.icon_button(
                            SharedString::from(format!("open-dir-{i}")),
                            ICON_FOLDER_OPEN,
                            false,
                            cx,
                            move |this, cx| this.open_folder(i, cx),
                        ))
                        .child(self.icon_button(
                            SharedString::from(format!("unwatch-{i}")),
                            ICON_DELETE,
                            true,
                            cx,
                            move |this, cx| this.stop_watching(i, cx),
                        )),
                );
            }
            root = root.child(menu);
        }
        root
    }
}

fn open_main_window(cx: &mut App, entity: &Entity<EchopadApp>) {
    let width = cardsize::window_width(entity.read(cx).art.0);
    let bounds = Bounds::centered(None, size(px(width), px(680.)), cx);
    let entity = entity.clone();
    let _ = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("Echopad".into()),
                ..Default::default()
            }),
            ..Default::default()
        },
        move |window, cx| {
            let focus = entity.read(cx).focus.clone();
            focus.focus(window, cx);
            entity
        },
    );
    cx.activate(true);
}

fn show_window(cx: &mut App, entity: &Entity<EchopadApp>) {
    if let Some(w) = cx.windows().first().copied() {
        let _ = w.update(cx, |_, window, _| window.activate_window());
        cx.activate(true);
    } else {
        open_main_window(cx, entity);
    }
}

pub fn run() {
    gpui_platform::application().with_quit_mode(QuitMode::Explicit).run(|cx: &mut App| {
        let entity = cx.new(|cx| EchopadApp::new(cx));
        open_main_window(cx, &entity);

        // Tray icon: closing the window keeps the app (and hotkeys) alive in the tray.
        let show_item = MenuItem::new("Show Echopad", true, None);
        let quit_item = MenuItem::new("Quit", true, None);
        let menu = Menu::new();
        let tray = menu
            .append_items(&[&show_item, &quit_item])
            .ok()
            .and_then(|_| Icon::from_resource(1, None).ok())
            .and_then(|icon| {
                TrayIconBuilder::new()
                    .with_menu(Box::new(menu))
                    .with_menu_on_left_click(false)
                    .with_tooltip("Echopad")
                    .with_icon(icon)
                    .build()
                    .ok()
            });

        let Some(tray) = tray else {
            // No tray available: behave like a normal app and quit with the last window.
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            return;
        };

        let (show_id, quit_id) = (show_item.id().clone(), quit_item.id().clone());
        cx.spawn(async move |cx| {
            let _tray = tray; // keep the tray icon alive for the app's lifetime
            loop {
                cx.background_executor().timer(Duration::from_millis(60)).await;
                let (mut show, mut quit) = (false, false);
                while let Ok(ev) = MenuEvent::receiver().try_recv() {
                    if ev.id == show_id {
                        show = true;
                    } else if ev.id == quit_id {
                        quit = true;
                    }
                }
                while let Ok(ev) = TrayIconEvent::receiver().try_recv() {
                    if matches!(
                        ev,
                        TrayIconEvent::Click {
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                            ..
                        } | TrayIconEvent::DoubleClick { .. }
                    ) {
                        show = true;
                    }
                }
                if quit {
                    cx.update(|cx| cx.quit());
                    return;
                }
                if show {
                    cx.update(|cx| show_window(cx, &entity));
                }
            }
        })
        .detach();
    });
}
