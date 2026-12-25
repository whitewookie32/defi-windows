//! Layout Studio: visual display preview, per-display Display Fill and split controls,
//! and Display Setup–scoped Saved Layouts backed directly by `config.toml`.

use std::collections::BTreeMap;
use std::path::Path;

use defi::config::{
    display_setup_key_from_names, normalize_display_name, store, Config, DisplayLayoutConfig,
    SavedLayoutConfig, FILL_PERCENT_RANGE, THREE_WINDOW_CENTER_RANGE, TWO_WINDOW_SPLIT_RANGE,
};
use defi::geometry::Rect;
use defi::layout::{Column, Space, Workspace, WorkspaceKind};
use defi::state::MonitorInfo;
use rune::{Color, El, TextEdit, TextStyle, Tx, col, el, icon, row, spacer, text};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};
use rune_theme_opencode::icons as oc;

use crate::{App, Status};

pub const FILL_MIN: f64 = *FILL_PERCENT_RANGE.start();
pub const FILL_MAX: f64 = *FILL_PERCENT_RANGE.end();
pub const FILL_STEP: f64 = 5.0;

pub const SPLIT2_MIN: f64 = *TWO_WINDOW_SPLIT_RANGE.start();
pub const SPLIT2_MAX: f64 = *TWO_WINDOW_SPLIT_RANGE.end();
pub const SPLIT2_STEP: f64 = 0.05;
pub const SPLIT2_DEFAULT: f64 = 0.50;

pub const SPLIT3_MIN: f64 = *THREE_WINDOW_CENTER_RANGE.start();
pub const SPLIT3_MAX: f64 = *THREE_WINDOW_CENTER_RANGE.end();
pub const SPLIT3_STEP: f64 = 0.05;
pub const SPLIT3_DEFAULT: f64 = 0.60;

const TITLE: TextStyle = TextStyle::new(15.0, 640.0).lh(22.0);
const PREVIEW_H: f32 = 72.0;

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn format_fill(value: f64) -> String {
    if (value - value.round()).abs() < 1e-6 {
        format!("{}", value.round() as i64)
    } else {
        format!("{:.1}", (value * 10.0).round() / 10.0)
    }
}

fn format_split2(ratio: f64) -> String {
    let first = (ratio * 100.0).round() as i64;
    format!("{first} / {}", 100 - first)
}

fn format_split3(center: f64) -> String {
    let center_pct = (center * 100.0).round() as i64;
    let side_pct = (100 - center_pct) / 2;
    let right_pct = 100 - center_pct - side_pct;
    format!("{side_pct} / {center_pct} / {right_pct}")
}

/// Deterministic simulated displays used off Windows and in `--scene studio`.
pub fn simulated_monitors(docked: bool) -> Vec<MonitorInfo> {
    let laptop = MonitorInfo {
        id: r"\\.\DISPLAY1".into(),
        name: "DISPLAY1".into(),
        frame: Rect::new(0.0, 0.0, 1920.0, 1200.0),
        work_area: Rect::new(0.0, 0.0, 1920.0, 1140.0),
        scale: 1.25,
        primary: true,
    };
    if !docked {
        return vec![laptop];
    }
    let external = MonitorInfo {
        id: r"\\.\DISPLAY2".into(),
        name: "DISPLAY2".into(),
        frame: Rect::new(1920.0, 0.0, 2560.0, 1440.0),
        work_area: Rect::new(1920.0, 0.0, 2560.0, 1392.0),
        scale: 1.0,
        primary: false,
    };
    vec![laptop, external]
}

#[derive(Clone, Debug, PartialEq)]
pub struct PreviewTile {
    pub left_frac: f64,
    pub width_frac: f64,
    pub label: String,
    pub center: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DisplayPreview {
    pub monitor: MonitorInfo,
    pub title: String,
    pub subtitle: String,
    pub fill_percent: f64,
    pub two_window_split: f64,
    pub three_window_center: f64,
    pub strip_left_frac: f64,
    pub strip_width_frac: f64,
    pub tiles: Vec<PreviewTile>,
}

/// Computes normalized strip and tile fractions for a monitor using Defi's `Workspace` engine.
pub fn compute_preview(
    config: &Config,
    monitor: &MonitorInfo,
    simulated: bool,
    fill_percent: f64,
    two_window_split: f64,
    three_window_center: f64,
    columns: usize,
) -> DisplayPreview {
    let column_count = if columns == 2 { 2 } else { 3 };
    let mut settings = config.layout_settings();
    settings.fill_single_window = true;
    settings.display_fill_percent = fill_percent;
    settings.two_window_split = two_window_split;
    settings.three_window_center = three_window_center;
    let work = monitor.work_area;
    let top = config.layout.reserved_top * monitor.scale;
    let bottom = config.layout.reserved_bottom * monitor.scale;
    let space = Space {
        viewport: Rect::new(work.x, work.y + top, work.width.max(1.0), (work.height - top - bottom).max(1.0)),
        settings: settings.scaled(monitor.scale),
    };
    let mut ws = Workspace::new("preview", WorkspaceKind::Named);
    for id in 1..=column_count as u64 {
        ws.insert_at_startup(Column::automatic(id, settings.default_column_width), id == 1, &space);
    }
    let strip = ws.strip(&space);
    let total_w = work.width.max(1.0);
    let strip_left_frac = ((strip.x - work.x) / total_w).clamp(0.0, 1.0);
    let strip_width_frac = (strip.width / total_w).clamp(0.0, 1.0 - strip_left_frac);
    let frames = ws.frames_at(&space, 0.0);
    let strip_w = strip.width.max(1.0);
    let tiles = frames
        .into_iter()
        .enumerate()
        .map(|(idx, (_, rect))| {
            let left_frac = ((rect.x - strip.x) / strip_w).clamp(0.0, 1.0);
            let width_frac = (rect.width / strip_w).clamp(0.0, 1.0 - left_frac);
            let share_pct = match (column_count, idx) {
                (2, 0) => (two_window_split * 100.0).round() as i64,
                (2, _) => 100 - (two_window_split * 100.0).round() as i64,
                (3, 1) => (three_window_center * 100.0).round() as i64,
                (3, 0) => (100 - (three_window_center * 100.0).round() as i64) / 2,
                _ => {
                    let center_pct = (three_window_center * 100.0).round() as i64;
                    let left_pct = (100 - center_pct) / 2;
                    100 - center_pct - left_pct
                }
            };
            PreviewTile {
                left_frac,
                width_frac,
                label: format!("{share_pct}%"),
                center: (column_count == 3 && idx == 1) || (column_count == 2 && idx == 0),
            }
        })
        .collect();

    let title = if simulated {
        if monitor.primary {
            format!("Laptop · {}", monitor.name)
        } else {
            format!("External · {}", monitor.name)
        }
    } else if monitor.primary {
        format!("{} · Primary", monitor.name)
    } else {
        monitor.name.clone()
    };
    let subtitle = format!(
        "{}×{} · {}%",
        monitor.frame.width.round() as i64,
        monitor.frame.height.round() as i64,
        (monitor.scale * 100.0).round() as i64
    );

    DisplayPreview {
        monitor: monitor.clone(),
        title,
        subtitle,
        fill_percent,
        two_window_split,
        three_window_center,
        strip_left_frac,
        strip_width_frac,
        tiles,
    }
}

pub struct StudioState {
    pub config: Config,
    live_monitors: Vec<MonitorInfo>,
    pub simulated: bool,
    pub docked: bool,
    pub selected_display: usize,
    pub preview_columns: usize,
    drafts: BTreeMap<String, DisplayLayoutConfig>,
    pub fill_edit: TextEdit,
    pub layout_name: TextEdit,
}

impl StudioState {
    pub fn new(config: Config, live_monitors: Vec<MonitorInfo>) -> StudioState {
        let simulated = live_monitors.is_empty();
        let mut state = StudioState {
            config,
            live_monitors,
            simulated,
            docked: true,
            selected_display: 0,
            preview_columns: 3,
            drafts: BTreeMap::new(),
            fill_edit: TextEdit::new("100"),
            layout_name: TextEdit::new(""),
        };
        state.sync_inputs_from_selection(true);
        state
    }

    pub fn use_simulated_displays(&mut self) {
        self.simulated = true;
        self.docked = true;
        self.selected_display = 0;
        self.drafts.clear();
        self.sync_inputs_from_selection(true);
    }

    pub fn sync_config(&mut self, config: Config) {
        self.config = config;
        self.drafts.clear();
        let len = self.active_monitors().len();
        if len > 0 && self.selected_display >= len {
            self.selected_display = len - 1;
        }
        self.sync_inputs_from_selection(true);
    }

    pub fn active_monitors(&self) -> Vec<MonitorInfo> {
        if self.simulated {
            simulated_monitors(self.docked)
        } else {
            self.live_monitors.clone()
        }
    }

    pub fn setup_key(&self) -> String {
        let monitors = self.active_monitors();
        display_setup_key_from_names(monitors.iter().map(|m| m.name.as_str()))
    }

    fn normalized_saved_setup(setup: &str) -> String {
        display_setup_key_from_names(setup.split('+'))
    }

    pub fn saved_layouts_for_setup(&self) -> Vec<&SavedLayoutConfig> {
        let target = self.setup_key();
        self.config
            .saved_layouts
            .iter()
            .filter(|layout| Self::normalized_saved_setup(&layout.setup) == target)
            .collect()
    }

    pub fn active_saved_layout(&self) -> Option<&SavedLayoutConfig> {
        self.saved_layouts_for_setup().into_iter().find(|layout| layout.active)
    }

    pub fn selected_monitor(&self) -> MonitorInfo {
        let monitors = self.active_monitors();
        monitors
            .get(self.selected_display)
            .cloned()
            .or_else(|| monitors.into_iter().next())
            .unwrap_or_else(|| simulated_monitors(false).remove(0))
    }

    pub fn effective_for_display(&self, display_name: &str) -> (f64, f64, f64) {
        let setup = self.setup_key();
        let (mut fill, mut split2, mut split3) = self.config.effective_display_layout(&setup, display_name);
        if let Some(draft) = self.drafts.get(&normalize_display_name(display_name)) {
            if let Some(v) = draft.fill_percent {
                fill = v;
            }
            if let Some(v) = draft.two_window_split {
                split2 = v;
            }
            if let Some(v) = draft.three_window_center {
                split3 = v;
            }
        }
        (fill, split2, split3)
    }

    pub fn selected_effective(&self) -> (f64, f64, f64) {
        let selected = self.selected_monitor();
        self.effective_for_display(&selected.name)
    }

    pub fn dirty(&self) -> bool {
        if !self.drafts.is_empty() {
            return true;
        }
        let (fill, _, _) = self.selected_effective();
        match self.fill_edit.text.trim().parse::<f64>() {
            Ok(value) if value.is_finite() && FILL_PERCENT_RANGE.contains(&value) => {
                (value - fill).abs() >= 1e-6
            }
            _ => true,
        }
    }

    fn sync_inputs_from_selection(&mut self, sync_name: bool) {
        let (fill, _, _) = self.selected_effective();
        self.fill_edit = TextEdit::new(format_fill(fill));
        if sync_name {
            let name = self.active_saved_layout().map(|l| l.name.clone()).unwrap_or_default();
            self.layout_name = TextEdit::new(name);
        }
    }

    pub fn toggle_dock(&mut self) {
        if !self.simulated {
            return;
        }
        self.docked = !self.docked;
        self.drafts.clear();
        let len = self.active_monitors().len();
        if self.selected_display >= len {
            self.selected_display = len.saturating_sub(1);
        }
        self.sync_inputs_from_selection(true);
    }

    pub fn select_display(&mut self, index: usize) {
        let len = self.active_monitors().len();
        if index < len {
            self.selected_display = index;
            self.sync_inputs_from_selection(false);
        }
    }

    pub fn set_preview_columns(&mut self, count: usize) {
        self.preview_columns = if count == 2 { 2 } else { 3 };
    }

    fn set_selected_draft(&mut self, update: impl FnOnce(&mut DisplayLayoutConfig)) {
        let key = normalize_display_name(&self.selected_monitor().name);
        let entry = self.drafts.entry(key).or_default();
        update(entry);
    }

    pub fn adjust_fill(&mut self, delta: f64) {
        let (current, _, _) = self.selected_effective();
        let next = (current + delta).clamp(FILL_MIN, FILL_MAX).round();
        self.set_selected_draft(|d| d.fill_percent = Some(next));
        self.fill_edit = TextEdit::new(format_fill(next));
    }

    pub fn sync_fill_from_edit(&mut self) {
        let trimmed = self.fill_edit.text.trim();
        let Ok(value) = trimmed.parse::<f64>() else { return };
        if !value.is_finite() || !(FILL_MIN..=FILL_MAX).contains(&value) {
            return;
        }
        let rounded = (value * 10.0).round() / 10.0;
        let (base_fill, _, _) = self.config.effective_display_layout(&self.setup_key(), &self.selected_monitor().name);
        if (rounded - base_fill).abs() < 1e-6 {
            let key = normalize_display_name(&self.selected_monitor().name);
            if let Some(entry) = self.drafts.get_mut(&key) {
                entry.fill_percent = None;
                if entry.two_window_split.is_none() && entry.three_window_center.is_none() {
                    self.drafts.remove(&key);
                }
            }
        } else {
            self.set_selected_draft(|d| d.fill_percent = Some(rounded));
        }
    }

    pub fn parse_fill_edit(&mut self) -> Result<(), String> {
        let trimmed = self.fill_edit.text.trim();
        let value = trimmed
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && FILL_PERCENT_RANGE.contains(v))
            .ok_or_else(|| "Display Fill (%): must be a number between 1 and 100.".to_string())?;
        let rounded = (value * 10.0).round() / 10.0;
        let (current, _, _) = self.selected_effective();
        if (rounded - current).abs() >= 1e-6 {
            self.set_selected_draft(|d| d.fill_percent = Some(rounded));
        }
        self.fill_edit = TextEdit::new(format_fill(rounded));
        Ok(())
    }

    pub fn adjust_split2(&mut self, delta: f64) {
        let (_, current, _) = self.selected_effective();
        let next = round2((current + delta).clamp(SPLIT2_MIN, SPLIT2_MAX));
        self.set_selected_draft(|d| d.two_window_split = Some(next));
    }

    pub fn reset_split2(&mut self) {
        self.set_selected_draft(|d| d.two_window_split = Some(SPLIT2_DEFAULT));
    }

    pub fn adjust_split3(&mut self, delta: f64) {
        let (_, _, current) = self.selected_effective();
        let next = round2((current + delta).clamp(SPLIT3_MIN, SPLIT3_MAX));
        self.set_selected_draft(|d| d.three_window_center = Some(next));
    }

    pub fn reset_split3(&mut self) {
        self.set_selected_draft(|d| d.three_window_center = Some(SPLIT3_DEFAULT));
    }

    pub fn revert(&mut self) {
        self.drafts.clear();
        self.sync_inputs_from_selection(false);
    }

    pub fn previews(&self) -> Vec<DisplayPreview> {
        self.active_monitors()
            .into_iter()
            .map(|monitor| {
                let (fill, split2, split3) = self.effective_for_display(&monitor.name);
                compute_preview(&self.config, &monitor, self.simulated, fill, split2, split3, self.preview_columns)
            })
            .collect()
    }

    /// Validates `fill_edit` and builds a patch for drafted display adjustments,
    /// targeting the active **Saved Layout** when one exists or `[displays.<name>]` otherwise.
    pub fn build_draft_patch(&mut self) -> Result<Option<store::StudioPatch>, String> {
        self.parse_fill_edit()?;
        if self.drafts.is_empty() {
            return Ok(None);
        }
        let setup = self.setup_key();
        if let Some(active) = self.active_saved_layout().cloned() {
            let mut displays: BTreeMap<String, DisplayLayoutConfig> = BTreeMap::new();
            for (k, cfg) in &active.displays {
                let norm = normalize_display_name(k);
                if !norm.is_empty() {
                    displays.insert(norm, cfg.clone());
                }
            }
            for (name, draft) in &self.drafts {
                let norm = normalize_display_name(name);
                let base = displays.get(&norm).cloned().unwrap_or_default();
                displays.insert(
                    norm,
                    DisplayLayoutConfig {
                        fill_percent: draft.fill_percent.or(base.fill_percent),
                        two_window_split: draft.two_window_split.or(base.two_window_split),
                        three_window_center: draft.three_window_center.or(base.three_window_center),
                    },
                );
            }
            let updated = SavedLayoutConfig {
                name: active.name,
                setup: setup.clone(),
                active: true,
                displays,
            };
            Ok(Some(store::StudioPatch::ActiveSavedLayout { setup, layout: updated }))
        } else {
            let mut entries = Vec::with_capacity(self.drafts.len());
            for (name, draft) in &self.drafts {
                let norm = normalize_display_name(name);
                let base = self
                    .config
                    .displays
                    .iter()
                    .find(|(k, _)| normalize_display_name(k) == norm)
                    .map(|(_, cfg)| cfg.clone())
                    .unwrap_or_default();
                let merged = DisplayLayoutConfig {
                    fill_percent: draft.fill_percent.or(base.fill_percent),
                    two_window_split: draft.two_window_split.or(base.two_window_split),
                    three_window_center: draft.three_window_center.or(base.three_window_center),
                };
                entries.push((norm, merged));
            }
            Ok(Some(store::StudioPatch::Displays(entries)))
        }
    }

    /// Persists drafted display adjustments to the active **Saved Layout** for the current
    /// **Display Setup** when one exists, otherwise to `[displays.<name>]`.
    #[cfg(test)]
    pub fn persist_drafts(&mut self, path: &Path) -> Result<(Config, String), String> {
        let Some(patch) = self.build_draft_patch()? else {
            return store::load_with_source(path);
        };
        let (config, source) = store::save_settings_and_studio(path, None, Some(&patch))?;
        self.sync_config(config.clone());
        Ok((config, source))
    }

    /// Saves the current **Display Setup**'s effective settings as a named **Saved Layout**
    /// and marks it active for that setup.
    pub fn save_named_layout(&mut self, path: &Path) -> Result<(Config, String), String> {
        self.parse_fill_edit()?;
        let name = self.layout_name.text.trim().to_string();
        if name.is_empty() {
            return Err("Enter a layout name before saving.".into());
        }
        let setup = self.setup_key();
        let mut displays = BTreeMap::new();
        for monitor in self.active_monitors() {
            let (fill, split2, split3) = self.effective_for_display(&monitor.name);
            displays.insert(
                normalize_display_name(&monitor.name),
                DisplayLayoutConfig {
                    fill_percent: Some(fill),
                    two_window_split: Some(split2),
                    three_window_center: Some(split3),
                },
            );
        }
        let layout = SavedLayoutConfig { name: name.clone(), setup: setup.clone(), active: true, displays };
        store::upsert_saved_layout(path, &setup, &layout)?;
        let (config, source) = store::load_with_source(path)?;
        self.sync_config(config.clone());
        self.layout_name = TextEdit::new(name);
        Ok((config, source))
    }

    pub fn activate_layout(&mut self, path: &Path, name: &str) -> Result<(Config, String), String> {
        let setup = self.setup_key();
        store::activate_saved_layout(path, &setup, name)?;
        let (config, source) = store::load_with_source(path)?;
        self.sync_config(config.clone());
        Ok((config, source))
    }
}

pub fn view(s: &App, k: &Kit, hair: f32) -> El {
    let studio = &s.studio;
    let setup = studio.setup_key();
    let previews = studio.previews();
    let selected_monitor = studio.selected_monitor();
    let (_, split2, split3) = studio.selected_effective();
    let layouts: Vec<(String, bool)> = studio
        .saved_layouts_for_setup()
        .into_iter()
        .map(|l| (l.name.clone(), l.active))
        .collect();

    let mut header_col = col()
        .grow(1.0)
        .shrink()
        .gap(2.0)
        .child(text("Layout Studio").key("title").font(TITLE).color(k.c.text_base))
        .child(
            text("Preview displays, tune Display Fill and splits, and manage Saved Layouts.")
                .key("desc")
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .wrap(),
        );
    if !studio.config.layout.fill_single_window {
        header_col = header_col.child(
            text("Auto-splits are currently disabled in Layout settings.")
                .key("studio-autosplit-disabled")
                .font(k.ty.small)
                .color(k.c.text_muted),
        );
    }
    let mut header_row = row().key("header").w_full().gap(12.0).center_y().child(header_col);
    if studio.simulated {
        let label = if studio.docked { "Docked · 2" } else { "Laptop only · 1" };
        header_row = header_row.child(
            Button::new(label)
                .icon(&oc::MONITOR)
                .variant(ButtonVariant::Neutral)
                .on_press(|s: &mut App| {
                    s.studio.toggle_dock();
                    s.status = Status::Idle;
                })
                .build(k)
                .key("studio-dock-toggle"),
        );
    }

    let preview_card = studio_card(
        k,
        vec![
            row()
                .key("studio-preview-toolbar")
                .w_full()
                .py(7.0)
                .gap(8.0)
                .center_y()
                .child(
                    text(format!("Display Setup: {setup}"))
                        .key("studio-setup-label")
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base),
                )
                .child(spacer())
                .child(
                    Button::new("2 windows")
                        .variant(if studio.preview_columns == 2 {
                            ButtonVariant::Contrast
                        } else {
                            ButtonVariant::Neutral
                        })
                        .on_press(|s: &mut App| s.studio.set_preview_columns(2))
                        .build(k)
                        .key("studio-preview-2"),
                )
                .child(
                    Button::new("3 windows")
                        .variant(if studio.preview_columns == 3 {
                            ButtonVariant::Contrast
                        } else {
                            ButtonVariant::Neutral
                        })
                        .on_press(|s: &mut App| s.studio.set_preview_columns(3))
                        .build(k)
                        .key("studio-preview-3"),
                ),
            el().h(hair).w_full().fill(k.c.border_base),
            {
                let mut cards = row().key("studio-displays").w_full().py(8.0).gap(10.0);
                for (idx, preview) in previews.into_iter().enumerate() {
                    let selected = idx == studio.selected_display;
                    cards = cards.child(monitor_card(k, idx, preview, selected));
                }
                cards
            },
        ],
    );

    let fill_invalid = matches!(&s.status, Status::Error(err) if err.starts_with("Display Fill"));
    let controls_card = studio_card(
        k,
        vec![
            row()
                .key("studio-row-fill")
                .w_full()
                .py(7.0)
                .gap(10.0)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .gap(1.0)
                        .child(text("Display Fill").font(k.ty.ui_medium).color(k.c.text_base))
                        .child(
                            text(format!("{} · centered strip for 2+ windows ({}–{}%).", selected_monitor.name, FILL_MIN as i64, FILL_MAX as i64))
                                .font(k.ty.small)
                                .color(k.c.text_muted),
                        ),
                )
                .child(
                    Button::new("−")
                        .variant(ButtonVariant::Neutral)
                        .on_press(|s: &mut App| {
                            s.studio.adjust_fill(-FILL_STEP);
                            s.status = Status::Idle;
                        })
                        .build(k)
                        .key("studio-fill-minus"),
                )
                .child(
                    TextInput::new(&studio.fill_edit)
                        .label("Display Fill percent")
                        .width(Some(72.0))
                        .invalid(fill_invalid)
                        .on_edit(|s: &mut App| &mut s.studio.fill_edit)
                        .on_change(|s: &mut App, _tx: &mut Tx| {
                            s.studio.sync_fill_from_edit();
                            s.status = Status::Idle;
                        })
                        .on_submit(|s: &mut App, _tx: &mut Tx| s.save())
                        .build(k)
                        .key("studio-fill-input"),
                )
                .child(text("%").font(k.ty.ui_medium).color(k.c.text_muted))
                .child(
                    Button::new("+")
                        .variant(ButtonVariant::Neutral)
                        .on_press(|s: &mut App| {
                            s.studio.adjust_fill(FILL_STEP);
                            s.status = Status::Idle;
                        })
                        .build(k)
                        .key("studio-fill-plus"),
                ),
            el().h(hair).w_full().fill(k.c.border_base),
            row()
                .key("studio-row-split2")
                .w_full()
                .py(7.0)
                .gap(8.0)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .gap(1.0)
                        .child(text("Two-window split").font(k.ty.ui_medium).color(k.c.text_base))
                        .child(
                            text(format!("Left share {:.2} · range 0.25–0.75.", split2))
                                .font(k.ty.small)
                                .color(k.c.text_muted),
                        ),
                )
                .child(
                    Button::new("−")
                        .variant(ButtonVariant::Neutral)
                        .on_press(|s: &mut App| {
                            s.studio.adjust_split2(-SPLIT2_STEP);
                            s.status = Status::Idle;
                        })
                        .build(k)
                        .key("studio-split2-minus"),
                )
                .child(
                    row()
                        .w(68.0)
                        .justify_center()
                        .child(text(format_split2(split2)).key("studio-split2-value").font(k.ty.mono).color(k.c.text_base)),
                )
                .child(
                    Button::new("+")
                        .variant(ButtonVariant::Neutral)
                        .on_press(|s: &mut App| {
                            s.studio.adjust_split2(SPLIT2_STEP);
                            s.status = Status::Idle;
                        })
                        .build(k)
                        .key("studio-split2-plus"),
                )
                .child(
                    Button::new("50/50")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|s: &mut App| {
                            s.studio.reset_split2();
                            s.status = Status::Idle;
                        })
                        .build(k)
                        .key("studio-split2-equal"),
                ),
            el().h(hair).w_full().fill(k.c.border_base),
            row()
                .key("studio-row-split3")
                .w_full()
                .py(7.0)
                .gap(8.0)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .gap(1.0)
                        .child(text("Three-window center").font(k.ty.ui_medium).color(k.c.text_base))
                        .child(
                            text(format!("Center share {:.2} · sides split the remainder.", split3))
                                .font(k.ty.small)
                                .color(k.c.text_muted),
                        ),
                )
                .child(
                    Button::new("−")
                        .variant(ButtonVariant::Neutral)
                        .on_press(|s: &mut App| {
                            s.studio.adjust_split3(-SPLIT3_STEP);
                            s.status = Status::Idle;
                        })
                        .build(k)
                        .key("studio-split3-minus"),
                )
                .child(
                    row()
                        .w(92.0)
                        .justify_center()
                        .child(text(format_split3(split3)).key("studio-split3-value").font(k.ty.mono).color(k.c.text_base)),
                )
                .child(
                    Button::new("+")
                        .variant(ButtonVariant::Neutral)
                        .on_press(|s: &mut App| {
                            s.studio.adjust_split3(SPLIT3_STEP);
                            s.status = Status::Idle;
                        })
                        .build(k)
                        .key("studio-split3-plus"),
                )
                .child(
                    Button::new("20/60/20")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|s: &mut App| {
                            s.studio.reset_split3();
                            s.status = Status::Idle;
                        })
                        .build(k)
                        .key("studio-split3-default"),
                ),
        ],
    );

    let mut chips = row().key("studio-layouts").grow(1.0).min_w(0.0).gap(6.0).flex_wrap().center_y();
    if layouts.is_empty() {
        chips = chips.child(
            text(format!("No saved layouts yet for {setup}."))
                .font(k.ty.small)
                .color(k.c.text_muted),
        );
    } else {
        for (idx, (name, active)) in layouts.into_iter().enumerate() {
            let target_name = name.clone();
            let mut button = Button::new(name)
                .variant(if active { ButtonVariant::Contrast } else { ButtonVariant::Neutral })
                .on_press(move |s: &mut App| s.activate_layout(&target_name));
            if active {
                button = button.icon(&oc::CHECK);
            }
            chips = chips.child(button.build(k).key(format!("studio-layout-{idx}")));
        }
    }

    let name_invalid = matches!(&s.status, Status::Error(err) if err.contains("layout name"));
    let saved_layouts_card = studio_card(
        k,
        vec![
            row()
                .w_full()
                .py(7.0)
                .gap(8.0)
                .center_y()
                .child(text("Saved Layouts").font(k.ty.ui_medium).color(k.c.text_base))
                .child(text(format!("({setup})")).font(k.ty.small).color(k.c.text_muted))
                .child(chips),
            el().h(hair).w_full().fill(k.c.border_base),
            row()
                .key("studio-save-row")
                .w_full()
                .py(7.0)
                .gap(8.0)
                .center_y()
                .child(
                    TextInput::new(&studio.layout_name)
                        .label("Saved layout name")
                        .placeholder("e.g. Focus 20-60-20")
                        .width(Some(260.0))
                        .invalid(name_invalid)
                        .on_edit(|s: &mut App| &mut s.studio.layout_name)
                        .on_submit(|s: &mut App, _tx: &mut Tx| s.save_layout())
                        .build(k)
                        .key("studio-layout-name"),
                )
                .child(spacer())
                .child(
                    Button::new("Save layout")
                        .variant(ButtonVariant::Contrast)
                        .on_press(|s: &mut App| s.save_layout())
                        .build(k)
                        .key("studio-save-layout"),
                ),
        ],
    );

    col()
        .key("page-studio")
        .w_full()
        .px(40.0)
        .pt(16.0)
        .pb(12.0)
        .gap(10.0)
        .child(header_row)
        .child(preview_card)
        .child(controls_card)
        .child(saved_layouts_card)
}

fn studio_card(k: &Kit, rows: Vec<El>) -> El {
    let mut inner = col().w_full();
    for item in rows {
        inner = inner.child(item);
    }
    col()
        .w_full()
        .radius(8.0)
        .fill(k.c.layer_01)
        .border(0.5, k.c.border_muted)
        .px(16.0)
        .child(inner)
}

fn monitor_card(k: &Kit, idx: usize, preview: DisplayPreview, selected: bool) -> El {
    let c = &k.c;
    let border_color = if selected { c.border_focus } else { c.border_base };
    let border_w = if selected { 1.5 } else { 0.75 };
    let left_margin = preview.strip_left_frac.max(0.0) as f32;
    let strip_w = preview.strip_width_frac.max(0.05) as f32;
    let right_margin = (1.0 - preview.strip_left_frac - preview.strip_width_frac).max(0.0) as f32;

    let mut strip = row()
        .h_full()
        .grow(strip_w)
        .radius(4.0)
        .fill(c.layer_01)
        .border(0.75, c.border_strong)
        .px(3.0)
        .py(3.0)
        .gap(3.0);

    for tile in &preview.tiles {
        let fill = if tile.center { c.info.bg } else { c.layer_03 };
        let stroke = if tile.center { c.info.border } else { c.border_base };
        let ink = if tile.center { c.info.fg } else { c.text_base };
        strip = strip.child(
            col()
                .h_full()
                .grow(tile.width_frac.max(0.05) as f32)
                .radius(3.0)
                .fill(fill)
                .border(0.75, stroke)
                .center()
                .child(text(tile.label.clone()).font(k.ty.small_medium).color(ink)),
        );
    }

    let mut screen = row()
        .w_full()
        .h(PREVIEW_H)
        .radius(6.0)
        .fill(c.bg_deep)
        .border(1.0, if selected { c.border_focus } else { c.border_muted })
        .px(4.0)
        .py(4.0);
    if left_margin > 0.004 {
        screen = screen.child(el().h_full().grow(left_margin));
    }
    screen = screen.child(strip);
    if right_margin > 0.004 {
        screen = screen.child(el().h_full().grow(right_margin));
    }

    let fill_text = format_fill(preview.fill_percent);
    let summary = format!(
        "Fill {fill_text}% · {} · {}",
        format_split2(preview.two_window_split),
        format_split3(preview.three_window_center)
    );

    col()
        .key(format!("studio-display-{idx}"))
        .role("button")
        .label(preview.title.clone())
        .grow(1.0)
        .min_w(0.0)
        .radius(8.0)
        .fill(if selected { c.layer_02 } else { Color::TRANSPARENT })
        .border(border_w, border_color)
        .px(10.0)
        .py(6.0)
        .gap(5.0)
        .hover(if selected { Color::TRANSPARENT } else { c.hover })
        .on_press(move |s: &mut App| {
            s.studio.select_display(idx);
            s.status = Status::Idle;
        })
        .child(
            row()
                .w_full()
                .gap(6.0)
                .center_y()
                .child(icon(&oc::MONITOR, 14.0).color(if selected { c.icon_base } else { c.icon_muted }))
                .child(
                    text(preview.title)
                        .font(k.ty.ui_medium)
                        .color(if selected { c.text_base } else { c.text_muted }),
                )
                .child(spacer())
                .child(text(preview.subtitle).font(k.ty.small).color(c.text_faint)),
        )
        .child(screen)
        .child(text(summary).font(k.ty.small).color(c.text_muted))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "defi-studio-test-{label}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn path(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn simulated_monitors_expose_expected_specs_and_setup_keys() {
        let mut studio = StudioState::new(Config::default(), Vec::new());
        assert!(studio.simulated);
        assert_eq!(studio.setup_key(), "DISPLAY1+DISPLAY2");
        let docked = studio.active_monitors();
        assert_eq!(docked.len(), 2);
        assert_eq!((docked[0].frame.width, docked[0].frame.height, docked[0].scale), (1920.0, 1200.0, 1.25));
        assert_eq!((docked[1].frame.width, docked[1].frame.height, docked[1].scale), (2560.0, 1440.0, 1.0));

        studio.toggle_dock();
        assert_eq!(studio.setup_key(), "DISPLAY1");
        assert_eq!(studio.active_monitors().len(), 1);
        assert_eq!(studio.selected_display, 0);
    }

    #[test]
    fn preview_math_matches_display_fill_and_2_and_3_window_splits() {
        let config = Config::default();
        let monitors = simulated_monitors(true);
        let external = &monitors[1];

        let full = compute_preview(&config, external, true, 100.0, 0.50, 0.60, 2);
        assert!(full.strip_left_frac < 0.01, "left {}", full.strip_left_frac);
        assert!(full.strip_width_frac > 0.99, "width {}", full.strip_width_frac);
        assert_eq!(full.tiles.len(), 2);
        assert!((full.tiles[0].width_frac - full.tiles[1].width_frac).abs() < 0.01);

        let three = compute_preview(&config, external, true, 80.0, 0.50, 0.60, 3);
        assert!((three.strip_left_frac - 0.10).abs() < 0.01, "left {}", three.strip_left_frac);
        assert!((three.strip_width_frac - 0.80).abs() < 0.01, "width {}", three.strip_width_frac);
        assert_eq!(three.tiles.iter().map(|t| t.label.as_str()).collect::<Vec<_>>(), vec!["20%", "60%", "20%"]);
        assert!(three.tiles[1].center);
        assert!((three.tiles[1].width_frac / three.tiles[0].width_frac - 3.0).abs() < 0.05);

        let custom2 = compute_preview(&config, external, true, 90.0, 0.65, 0.50, 2);
        assert_eq!(custom2.tiles.iter().map(|t| t.label.as_str()).collect::<Vec<_>>(), vec!["65%", "35%"]);
        assert!((custom2.tiles[0].width_frac / custom2.tiles[1].width_frac - (0.65 / 0.35)).abs() < 0.05);
    }

    #[test]
    fn steppers_clamp_and_reset_cleanly() {
        let mut studio = StudioState::new(Config::default(), Vec::new());
        for _ in 0..20 {
            studio.adjust_fill(-FILL_STEP);
            studio.adjust_split2(-SPLIT2_STEP);
            studio.adjust_split3(-SPLIT3_STEP);
        }
        assert_eq!(studio.selected_effective(), (FILL_MIN, SPLIT2_MIN, SPLIT3_MIN));
        assert_eq!(studio.fill_edit.text, "1");

        for _ in 0..20 {
            studio.adjust_fill(FILL_STEP);
            studio.adjust_split2(SPLIT2_STEP);
            studio.adjust_split3(SPLIT3_STEP);
        }
        assert_eq!(studio.selected_effective(), (FILL_MAX, SPLIT2_MAX, SPLIT3_MAX));
        assert_eq!(studio.fill_edit.text, "100");

        studio.reset_split2();
        studio.reset_split3();
        assert_eq!(studio.selected_effective(), (100.0, 0.50, 0.60));
    }

    #[test]
    fn save_activate_and_dock_scoping_round_trip_through_config_toml() {
        let dir = TempDir::new("roundtrip");
        let path = dir.path("config.toml");
        let initial = "# Keep comment.\n[[rules]]\napp_id = \"Code.exe\"\nwindow = \"force-tiled\"\n";
        std::fs::write(&path, initial).unwrap();

        let (cfg, _) = store::load_with_source(&path).unwrap();
        let mut studio = StudioState::new(cfg, Vec::new());

        // Docked: select external monitor, tweak fill and 3-window center, save named layout.
        studio.select_display(1);
        studio.adjust_fill(-20.0); // 80%
        studio.adjust_split3(-0.10); // 0.50 (25/50/25)
        studio.layout_name = TextEdit::new("Focus 25-50-25");
        studio.save_named_layout(&path).unwrap();

        // Save a second docked layout.
        studio.adjust_fill(10.0); // 90%
        studio.reset_split3(); // 0.60
        studio.layout_name = TextEdit::new("Daily Docked");
        studio.save_named_layout(&path).unwrap();

        // Switch to laptop-only setup and save a separate preset.
        studio.toggle_dock();
        assert_eq!(studio.setup_key(), "DISPLAY1");
        studio.adjust_fill(-10.0); // 90%
        studio.layout_name = TextEdit::new("Laptop Solo");
        studio.save_named_layout(&path).unwrap();

        // Switching back to docked restores Daily Docked without clobbering Laptop Solo.
        studio.toggle_dock();
        assert_eq!(studio.setup_key(), "DISPLAY1+DISPLAY2");
        assert_eq!(studio.active_saved_layout().unwrap().name, "Daily Docked");

        // Activate Focus 25-50-25 for docked setup.
        let (cfg, _) = studio.activate_layout(&path, "Focus 25-50-25").unwrap();
        assert_eq!(cfg.effective_display_layout("DISPLAY1+DISPLAY2", "DISPLAY2"), (80.0, 0.50, 0.50));
        assert_eq!(cfg.effective_display_layout("DISPLAY1", "DISPLAY1"), (90.0, 0.50, 0.60));

        // Editing a display while a Saved Layout is active updates that Saved Layout.
        studio.select_display(1);
        studio.adjust_fill(-5.0); // 75%
        let (cfg, _) = studio.persist_drafts(&path).unwrap();
        assert_eq!(cfg.effective_display_layout("DISPLAY1+DISPLAY2", "DISPLAY2"), (75.0, 0.50, 0.50));

        let saved_text = std::fs::read_to_string(&path).unwrap();
        assert!(saved_text.contains("# Keep comment."));
        assert!(saved_text.contains("force-tiled"));
        assert_eq!(cfg.rules.len(), 1);
    }

    #[test]
    fn invalid_inputs_refuse_write_and_leave_disk_untouched() {
        let dir = TempDir::new("invalid");
        let path = dir.path("config.toml");
        let initial = "[layout]\ngaps = 8\n";
        std::fs::write(&path, initial).unwrap();

        let (cfg, _) = store::load_with_source(&path).unwrap();
        let mut studio = StudioState::new(cfg, Vec::new());

        studio.layout_name = TextEdit::new("   ");
        assert!(studio.save_named_layout(&path).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), initial);

        studio.layout_name = TextEdit::new("Bad Fill");
        studio.fill_edit = TextEdit::new("0");
        assert!(studio.dirty());
        assert!(studio.save_named_layout(&path).is_err());
        assert!(studio.persist_drafts(&path).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), initial);
    }

    #[test]
    fn numeric_fill_equivalent_does_not_mark_dirty() {
        let config = Config::parse("[layout]\nfill_percent = 80\n").unwrap();
        let mut studio = StudioState::new(config, Vec::new());
        assert!(!studio.dirty());
        studio.fill_edit = TextEdit::new("80.0");
        assert!(!studio.dirty());
        studio.fill_edit = TextEdit::new("80.5");
        assert!(studio.dirty());
    }

    #[test]
    fn editing_active_saved_layout_merges_non_canonical_display_keys() {
        let dir = TempDir::new("non-canonical");
        let path = dir.path("config.toml");
        let initial = r#"[[saved_layouts]]
name = "Daily"
setup = "DISPLAY1+DISPLAY2"
active = true

[saved_layouts.displays.display1]
fill_percent = 80
two_window_split = 0.6

[saved_layouts.displays.'\\.\DISPLAY2']
fill_percent = 90
"#;
        std::fs::write(&path, initial).unwrap();
        let (cfg, _) = store::load_with_source(&path).unwrap();
        let mut studio = StudioState::new(cfg, Vec::new());

        studio.select_display(0);
        studio.adjust_fill(-10.0); // 70%
        studio.select_display(1);
        studio.adjust_fill(-15.0); // 75%
        let (updated, _) = studio.persist_drafts(&path).unwrap();
        assert_eq!(updated.effective_display_layout("DISPLAY1+DISPLAY2", "DISPLAY1"), (70.0, 0.6, 0.6));
        assert_eq!(updated.effective_display_layout("DISPLAY1+DISPLAY2", "DISPLAY2"), (75.0, 0.5, 0.6));
    }

    #[test]
    fn persist_drafts_writes_display_section_when_no_saved_layout_is_active() {
        let dir = TempDir::new("display-section");
        let path = dir.path("config.toml");
        std::fs::write(&path, "").unwrap();

        let (cfg, _) = store::load_with_source(&path).unwrap();
        let mut studio = StudioState::new(cfg, Vec::new());
        studio.select_display(1);
        studio.adjust_fill(-15.0);
        studio.adjust_split2(0.10);
        let (cfg, _) = studio.persist_drafts(&path).unwrap();
        assert_eq!(cfg.effective_display_layout("DISPLAY1+DISPLAY2", "DISPLAY2"), (85.0, 0.60, 0.60));
        assert!(cfg.saved_layouts.is_empty());
        assert!(cfg.displays.contains_key("DISPLAY2"));
    }
}
