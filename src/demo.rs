//! A simulated desktop driven like a person would drive Defi: windows open, shortcuts
//! are pressed. `--screenshot` and `--self-test` use it on every OS.

use std::collections::HashMap;

use crate::anim::{AnimatedRect, Spring};
use crate::classify::Classification;
use crate::config::Config;
use crate::geometry::Rect;
use crate::keys::normalized_accelerator;
use crate::layout::WindowId;
use crate::preview::{render, Canvas};
use crate::state::{Effects, MonitorInfo, NewWindow, State};

pub const DEMO_WIDTH: f64 = 1600.0;
pub const DEMO_HEIGHT: f64 = 900.0;
/// A Windows 11 taskbar at 100 % scale.
pub const DEMO_TASKBAR: f64 = 48.0;

pub fn demo_monitor() -> MonitorInfo {
    MonitorInfo {
        id: r"\\.\DISPLAY1".into(),
        name: "DISPLAY1".into(),
        frame: Rect::new(0.0, 0.0, DEMO_WIDTH, DEMO_HEIGHT),
        work_area: Rect::new(0.0, 0.0, DEMO_WIDTH, DEMO_HEIGHT - DEMO_TASKBAR),
        scale: 1.0,
        primary: true,
    }
}

pub struct Desktop {
    pub state: State,
    next_id: WindowId,
    /// Where each window is drawn, moving toward the plan as the spring allows.
    pub shown: HashMap<WindowId, AnimatedRect>,
    pub frames_drawn: usize,
}

impl Desktop {
    pub fn new(config: Config) -> Desktop {
        Desktop { state: State::new(config, vec![demo_monitor()]), next_id: 1, shown: HashMap::new(), frames_drawn: 0 }
    }

    /// Opens a focused, resizable application window, as the user would.
    pub fn open(&mut self, app_id: &str, title: &str) -> WindowId {
        self.open_as(app_id, title, Classification::Tile)
    }

    pub fn open_as(&mut self, app_id: &str, title: &str, classification: Classification) -> WindowId {
        let id = self.next_id;
        self.next_id += 1;
        let frame = Rect::new(400.0, 200.0, 800.0, 500.0);
        let effects = self.state.window_opened(NewWindow {
            id,
            app_id: app_id.into(),
            title: title.into(),
            class: "ApplicationFrameWindow".into(),
            frame,
            classification,
            owner: None,
            focused: true,
            at_startup: false,
        });
        self.apply(&effects);
        id
    }

    /// Presses a shortcut such as `mod-left`; `None` when it is not bound.
    pub fn press(&mut self, accelerator: &str) -> Option<Effects> {
        let chord = normalized_accelerator(accelerator, &self.state.config.mod_value)?;
        let command = self.state.config.binding_for_chord(&chord)?.command.clone();
        let effects = self.state.execute(&command);
        self.apply(&effects);
        Some(effects)
    }

    /// The platform's part: give focus where the effects ask.
    pub fn apply(&mut self, effects: &Effects) {
        if let Some(window) = effects.focus {
            self.state.window_focused(window);
        }
    }

    /// Advances the animation by `frames` frames of 1/60 s.
    pub fn animate(&mut self, frames: usize) {
        let spring = Spring {
            stiffness: self.state.config.animation.stiffness,
            damping_ratio: self.state.config.animation.damping_ratio,
        };
        let enabled = self.state.config.animation.enabled;
        let plan = self.state.plan();
        for _ in 0..frames {
            for placement in &plan {
                let shown = self.shown.entry(placement.window).or_insert_with(|| AnimatedRect::at(placement.frame));
                if enabled {
                    shown.step(&spring, placement.frame, 1.0 / 60.0);
                } else {
                    *shown = AnimatedRect::at(placement.frame);
                }
            }
            self.frames_drawn += 1;
        }
    }

    pub fn shown_frames(&self) -> Vec<(WindowId, Rect)> {
        let mut frames: Vec<(WindowId, Rect)> = self.shown.iter().map(|(id, r)| (*id, r.rect())).collect();
        frames.sort_by_key(|(id, _)| *id);
        frames
    }

    pub fn render(&self) -> Canvas {
        render(&self.state, &self.shown_frames())
    }

    pub fn frame_of(&self, window: WindowId) -> Option<Rect> {
        self.state.plan().into_iter().find(|p| p.window == window).map(|p| p.frame)
    }

    pub fn is_parked(&self, window: WindowId) -> bool {
        self.state.plan().into_iter().find(|p| p.window == window).is_some_and(|p| p.parked)
    }
}

/// The scene `--screenshot` draws: five apps in columns of preset widths, two of them
/// stacked, the strip scrolled so a column is partly out of view, then 120 animated
/// frames after the last shortcut.
pub fn screenshot_scene(config: Config) -> Desktop {
    let mut desktop = Desktop::new(config);
    desktop.open("WindowsTerminal.exe", "Terminal");
    desktop.press("mod-minus");
    desktop.press("mod-minus");
    desktop.animate(30);
    desktop.open("Code.exe", "Code - layout.rs");
    desktop.press("mod-minus");
    desktop.animate(30);
    desktop.open("msedge.exe", "Edge - Niri docs");
    for _ in 0..3 {
        desktop.press("mod-minus");
    }
    desktop.animate(30);
    desktop.open("Obsidian.exe", "Notes");
    desktop.press("mod-minus");
    desktop.press("mod-minus");
    desktop.open("slack.exe", "Chat");
    desktop.press("mod-semicolon");
    desktop.animate(30);
    desktop.press("mod-left");
    desktop.animate(120);
    desktop
}
