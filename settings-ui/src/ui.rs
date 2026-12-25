//! The window: a sidebar of groups, then the group's settings as rows in a card, each with
//! its label and help on the left and its control on the right. Every control is keyed by its
//! setting's id, so `--script` and `--tree` can find it.

use defi::settings::{self, FIELDS, Field, Kind};
use rune::tok::motion;
use rune::{Color, Cx, El, ScrollSpec, TextStyle, Tx, col, el, icon, row, spacer, text};
use rune_kit::{Button, ButtonVariant, Kit, SegmentedControl, Switch, TextArea, TextInput};
use rune_theme_opencode::icons as oc;

use crate::{App, Page, Status, config_path, studio};

const SIDEBAR_W: f32 = 220.0;
const NAV_PITCH: f32 = 30.0;
const NAV_H: f32 = 28.0;
const CONTROL_W: f32 = 220.0;
const TITLE: TextStyle = TextStyle::new(15.0, 640.0).lh(22.0);

pub fn view(s: &App, cx: &mut Cx<App>) -> El {
    let k = rune_theme_opencode::kit(cx.system_dark());
    let hair = 1.0 / cx.env().scale;
    let base = row()
        .key("window")
        .fill(k.c.bg_base)
        .child(sidebar(s, k))
        .child(el().key("sidebar-edge").w(hair).h_full().fill(k.c.border_base))
        .child(content(s, k, hair));
    rune_kit::root(base, Vec::new())
}

fn glyph(group: &str) -> &'static rune::Icon {
    match group {
        "Layout" => &oc::LAYOUT_LEFT,
        "Layout Studio" => &oc::MONITOR,
        "Mouse" => &oc::WINDOW_CURSOR,
        "Animation" => &oc::WAVEFORM,
        "Workspaces" => &oc::WORKSPACE,
        "Shortcuts" => &oc::KEYBOARD,
        _ => &oc::SETTINGS_GEAR,
    }
}

fn sidebar(s: &App, k: &Kit) -> El {
    let c = &k.c;
    let w = SIDEBAR_W - 24.0;
    let groups = settings::groups();
    let total = groups.len() + 1;
    let selected_index = match s.page {
        Page::Settings(i) => i,
        Page::Studio => groups.len(),
    };
    let mut nav = el().key("nav").w(w).h(total as f32 * NAV_PITCH).child(
        el().key("nav-sel")
            .absolute(0.0, selected_index as f32 * NAV_PITCH)
            .size(w, NAV_H)
            .radius(6.0)
            .fill(c.layer_03)
            .lead(motion::LEAD, motion::DEFAULT),
    );
    for (i, name) in groups.into_iter().enumerate() {
        let selected = i == selected_index;
        nav = nav.child(
            row()
                .key(format!("group-{}", name.to_lowercase()))
                .role("tab")
                .label(name)
                .absolute(0.0, i as f32 * NAV_PITCH)
                .size(w, NAV_H)
                .px(8.0)
                .gap(8.0)
                .center_y()
                .radius(6.0)
                .hover(if selected { Color::TRANSPARENT } else { c.hover })
                .on_press(move |s: &mut App| s.page = Page::Settings(i))
                .child(icon(glyph(name), 16.0).key("icon").color(if selected { c.icon_base } else { c.icon_muted }))
                .child(text(name).key("label").font(k.ty.ui).color(if selected { c.text_base } else { c.text_muted })),
        );
    }
    let studio_selected = s.page == Page::Studio;
    let studio_index = total - 1;
    nav = nav.child(
        row()
            .key("group-studio")
            .role("tab")
            .label("Layout Studio")
            .absolute(0.0, studio_index as f32 * NAV_PITCH)
            .size(w, NAV_H)
            .px(8.0)
            .gap(8.0)
            .center_y()
            .radius(6.0)
            .hover(if studio_selected { Color::TRANSPARENT } else { c.hover })
            .on_press(|s: &mut App| s.page = Page::Studio)
            .child(icon(glyph("Layout Studio"), 16.0).key("icon").color(if studio_selected { c.icon_base } else { c.icon_muted }))
            .child(text("Layout Studio").key("label").font(k.ty.ui).color(if studio_selected { c.text_base } else { c.text_muted })),
    );
    col()
        .key("sidebar")
        .w(SIDEBAR_W)
        .h_full()
        .fill(c.page)
        .px(12.0)
        .pt(20.0)
        .pb(16.0)
        .gap(16.0)
        .child(text("Defi").key("app-name").font(TITLE).color(c.text_base).px(8.0))
        .child(nav)
        .child(spacer())
        .child(
            Button::new("Open config file")
                .variant(ButtonVariant::Ghost)
                .on_press_tx(|s: &mut App, tx: &mut Tx| {
                    if let Err(error) = defi::config::store::ensure_starter_file(config_path()) {
                        s.status = Status::Error(error);
                        return;
                    }
                    if let Err(error) = tx.open_path(config_path()) {
                        s.status = Status::Error(format!("Cannot open {}: {error:?}", config_path().display()));
                    }
                })
                .build(k)
                .key("open-file")
                .w(w),
        )
        .child(text(config_path().display().to_string()).key("path").font(k.ty.ui).color(c.text_muted).px(8.0).w(w).truncate_head())
}

fn content(s: &App, k: &Kit, hair: f32) -> El {
    let page = match s.page {
        Page::Studio => studio::view(s, k, hair),
        Page::Settings(group_index) => {
            let name = settings::groups()[group_index];
            let fields: Vec<(usize, &Field)> = FIELDS.iter().enumerate().filter(|(_, f)| f.group == name).collect();
            let inner = if name == "Shortcuts" {
                let (i, field) = fields[0];
                col().child(header(k, name, field.help)).child(card(k, hair, vec![shortcuts(s, k, i, field)]))
            } else {
                let rows = fields.iter().map(|&(i, field)| setting(k, field, control(s, k, i, field))).collect();
                col().child(header(k, name, blurb(name))).child(card(k, hair, rows))
            };
            inner.key(format!("page-{}", name.to_lowercase())).w_full().px(40.0).pt(32.0).pb(24.0).gap(20.0)
        }
    };
    col()
        .key("content")
        .grow(1.0)
        .h_full()
        .min_h(0.0)
        .fill(k.c.bg_base)
        .child(col().key("scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(page))
        .child(el().key("footer-edge").h(hair).w_full().fill(k.c.border_base))
        .child(footer(s, k))
}

fn blurb(group: &str) -> &'static str {
    match group {
        "General" => "The keys every Defi shortcut starts with.",
        "Layout" => "How windows are sized, spaced and placed on each monitor.",
        "Mouse" => "Focus, the pointer, and switching windows with the wheel.",
        "Animation" => "How windows move into place.",
        "Workspaces" => "Named workspaces and where new windows open.",
        _ => "",
    }
}

fn header(k: &Kit, title: &str, desc: &str) -> El {
    col()
        .key("header")
        .gap(2.0)
        .child(text(title).key("title").font(TITLE).color(k.c.text_base))
        .child(text(desc).key("desc").font(k.ty.ui).color(k.c.text_muted).wrap())
}

fn card(k: &Kit, hair: f32, rows: Vec<El>) -> El {
    let mut inner = col().key("rows").w_full();
    let n = rows.len();
    for (i, r) in rows.into_iter().enumerate() {
        inner = inner.child(r);
        if i + 1 < n {
            inner = inner.child(el().key(format!("sep{i}")).h(hair).w_full().fill(k.c.border_base));
        }
    }
    col().key("card").w_full().radius(8.0).fill(k.c.layer_01).border(0.5, k.c.border_muted).px(16.0).child(inner)
}

fn setting(k: &Kit, field: &Field, control: El) -> El {
    row()
        .key(format!("row-{}", field.id()))
        .w_full()
        .py(12.0)
        .gap(16.0)
        .center_y()
        .child(
            col()
                .key("copy")
                .grow(1.0)
                .shrink()
                .gap(1.0)
                .child(text(field.label).key("title").font(k.ty.ui_medium).color(k.c.text_base))
                .child(text(field.help).key("desc").font(k.ty.ui).color(k.c.text_muted).wrap()),
        )
        .child(control)
}

/// How a choice reads in the window; `--get` and the file keep the option itself.
fn option_label(option: &str) -> String {
    let spaced = option.replace('-', " ");
    let mut chars = spaced.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

fn control(s: &App, k: &Kit, i: usize, field: &Field) -> El {
    let id = field.id();
    let invalid = matches!(&s.status, Status::Error(error) if error.starts_with(field.label) || error.starts_with(&id));
    match field.kind {
        Kind::Toggle => {
            let on = s.values[i] == "true";
            Switch::new(on)
                .label(field.label)
                .hide_label()
                .on_toggle(move |s: &mut App| {
                    let flipped = if s.values[i] == "true" { "false" } else { "true" };
                    s.set_value(i, flipped);
                })
                .build(k)
                .key(id)
        }
        Kind::Choice(options) => {
            let labels: Vec<String> = options.iter().map(|o| option_label(o)).collect();
            let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
            let current = options.iter().position(|o| *o == s.values[i]);
            SegmentedControl::new(&labels, current)
                .width(Some(CONTROL_W + 90.0))
                .on_pick(move |s: &mut App, pick: usize, _tx: &mut Tx| s.set_value(i, options[pick]))
                .build(k)
                .key(id)
        }
        _ => {
            let placeholder = match field.kind {
                Kind::Suggest(options) => options.first().copied().unwrap_or(""),
                Kind::Numbers => "0.33, 0.5, 0.66, 0.8",
                Kind::Names if field.key == "floating_apps" => "Raycast.exe, Skry.exe, Scry.exe, Taskmgr.exe",
                Kind::Names => "main, web, chat",
                _ => "",
            };
            TextInput::new(&s.edits[i])
                .label(field.label)
                .placeholder(placeholder)
                .width(Some(CONTROL_W))
                .invalid(invalid)
                .on_edit(move |s: &mut App| &mut s.edits[i])
                .on_submit(|s: &mut App, _tx: &mut Tx| s.save())
                .build(k)
                .key(id)
        }
    }
}

fn shortcuts(s: &App, k: &Kit, i: usize, field: &Field) -> El {
    col().key("row-keys").w_full().py(14.0).child(
        TextArea::new(&s.edits[i])
            .label(field.label)
            .placeholder("mod+shift+h = focus-monitor-left")
            .rows(14)
            .width(None)
            .on_edit(move |s: &mut App| &mut s.edits[i])
            .build(k)
            .key(field.id())
            .w_full(),
    )
}

fn footer(s: &App, k: &Kit) -> El {
    let dirty = s.any_dirty();
    let (message, color) = match &s.status {
        Status::Error(error) => (error.lines().next().unwrap_or_default().to_string(), k.c.text_base),
        Status::Saved => ("Saved. Defi reloads the file on its own.".to_string(), k.c.text_muted),
        Status::Idle if dirty => ("Unsaved changes. Ctrl+S saves.".to_string(), k.c.text_muted),
        Status::Idle => (String::new(), k.c.text_muted),
    };
    let mut status = row().key("status").grow(1.0).shrink().gap(6.0).center_y();
    if let Status::Error(_) = s.status {
        status = status.child(icon(&oc::WARNING, 16.0).key("status-icon").color(k.c.icon_base));
    } else if s.status == Status::Saved {
        status = status.child(icon(&oc::CIRCLE_CHECK, 16.0).key("status-icon").color(k.c.icon_muted));
    }
    row()
        .key("footer")
        .w_full()
        .px(40.0)
        .py(12.0)
        .gap(8.0)
        .center_y()
        .child(status.child(text(message).key("status-text").font(k.ty.ui).color(color)))
        .child(Button::new("Revert").variant(ButtonVariant::Neutral).disabled(!dirty).on_press(|s: &mut App| s.revert()).build(k).key("revert"))
        .child(Button::new("Save").variant(ButtonVariant::Contrast).disabled(!dirty).on_press(|s: &mut App| s.save()).build(k).key("save"))
}
