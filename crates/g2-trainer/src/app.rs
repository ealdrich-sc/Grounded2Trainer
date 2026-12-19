//! The trainer window (port of `MainWindow.xaml` and its event handlers). Fixed-size, borderless window drawn
//! with absolute positions taken from the WPF layout.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use eframe::egui::{
    self, text::LayoutJob, text::TextWrapping, Align2, Color32, CornerRadius, CursorIcon, Event, FontData,
    FontDefinitions, FontFamily, FontId, Galley, Id, Key, Margin, Pos2, Rect, Sense, Stroke, StrokeKind, TextEdit,
    Ui, UiBuilder, Vec2, ViewportCommand,
};
use g2_cheats::CheatDefinition;

use crate::controller::Controller;
use crate::theme::*;
use crate::view::{self, RowView, StatusTone};

const SEMIBOLD: &str = "semibold";
const BOLD: &str = "bold";

fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

/// Segoe UI like the WPF window (regular, semibold, bold), with egui's built-in fonts as fallback.
fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    let mut family = |family: FontFamily, file: &str| {
        let mut chain = Vec::new();
        if let Ok(bytes) = std::fs::read(format!(r"{windir}\Fonts\{file}")) {
            fonts.font_data.insert(file.to_string(), Arc::new(FontData::from_owned(bytes)));
            chain.push(file.to_string());
        }
        chain.extend(fallback.iter().cloned());
        fonts.families.insert(family, chain);
    };
    family(FontFamily::Proportional, "segoeui.ttf");
    family(FontFamily::Name(SEMIBOLD.into()), "seguisb.ttf");
    family(FontFamily::Name(BOLD.into()), "segoeuib.ttf");
    ctx.set_fonts(fonts);
}

fn install_style(ctx: &egui::Context) {
    ctx.all_styles_mut(|style| {
        style.text_styles.insert(egui::TextStyle::Body, regular(FONT_SIZE));
        style.text_styles.insert(egui::TextStyle::Button, regular(FONT_SIZE));
        style.interaction.tooltip_delay = 0.4;
        let v = &mut style.visuals;
        v.dark_mode = true;
        v.override_text_color = Some(TEXT);
        v.panel_fill = WINDOW;
        v.window_fill = PANEL;
        v.window_stroke = Stroke::new(1.0, LINE);
        v.extreme_bg_color = INPUT;
        v.selection.bg_fill = ACCENT;
        v.selection.stroke = Stroke::new(1.0, WINDOW);
        v.text_cursor.stroke = Stroke::new(1.0, TEXT);
        v.popup_shadow = egui::Shadow::NONE;
    });
}

pub struct TrainerApp {
    c: Arc<Controller>,
    rows: Vec<RowView>,
    columns: [Vec<usize>; 2],
    last_change: Option<u64>,
    attached: bool,
    process_name: String,
    process_id: String,
    status_text: String,
    tone: StatusTone,
    summary: String,
}

impl TrainerApp {
    pub fn new(cc: &eframe::CreationContext<'_>, c: Arc<Controller>) -> Self {
        install_fonts(&cc.egui_ctx);
        install_style(&cc.egui_ctx);
        c.ui.set_context(cc.egui_ctx.clone());

        let layout = view::build_layout(&c.host.entries());
        for m in &layout.messages {
            c.ui.show_message(m, true);
        }
        let defs: Vec<&'static CheatDefinition> = layout.rows.iter().map(|r| r.definition).collect();
        c.install_hook(layout.hotkeys, defs);

        let mut app = TrainerApp {
            c,
            rows: layout.rows,
            columns: layout.columns,
            last_change: None,
            attached: false,
            process_name: "-".into(),
            process_id: "-".into(),
            status_text: String::new(),
            tone: StatusTone::Waiting,
            summary: "-".into(),
        };
        app.refresh();
        app.c.host.start();
        app
    }

    /// Pulls the host state into the rows and the left panel (only when the host reported a change).
    fn refresh(&mut self) {
        let count = self.c.host.change_count();
        if self.last_change == Some(count) {
            return;
        }
        self.last_change = Some(count);

        let entries = self.c.host.entries();
        for row in &mut self.rows {
            if let Some(e) = entries.iter().find(|e| e.definition.id == row.definition.id) {
                row.refresh(e);
            }
        }
        let host = &self.c.host;
        self.attached = host.is_attached();
        self.status_text = host.status_text();
        self.process_name = match host.process_name() {
            Some(n) if self.attached && !n.is_empty() => n,
            _ => "-".into(),
        };
        let pid = host.process_id();
        self.process_id = if self.attached && pid != 0 { pid.to_string() } else { "-".into() };
        self.tone = view::status_tone(self.attached, &self.status_text);
        self.summary = view::summary_text(self.attached, &self.rows);
    }

    fn value_box_id(index: usize) -> Id {
        Id::unique(("value-box", index))
    }

    /// Commits a value box that is being edited (C#: LostKeyboardFocus). Rejected text is reset.
    fn commit_edit(&mut self, index: usize) {
        let row = &mut self.rows[index];
        if !row.editing {
            return;
        }
        row.editing = false;
        if self.c.ui.closing() {
            return;
        }
        match view::try_parse(&row.value_text) {
            None => {
                let text = format!(
                    "{}: '{}' is not a number; kept {}.",
                    row.name(),
                    row.value_text,
                    view::format_value(row.value())
                );
                row.reset_text();
                self.c.ui.show_message(&text, true);
            }
            Some(v) => self.c.set_value(row.definition, v),
        }
    }

    /// Toggle / APPLY clicked: commit a value box that is being edited first, then activate.
    fn on_activate_click(&mut self, ui: &Ui, index: usize) {
        if let Some(editing) = self.rows.iter().position(|r| r.editing) {
            self.commit_edit(editing);
            ui.memory_mut(|m| m.surrender_focus(Self::value_box_id(editing)));
        }
        self.c.activate(self.rows[index].definition);
    }

    fn step(&mut self, index: usize, direction: i32) {
        let row = &mut self.rows[index];
        let next = view::step_value(row.definition, &row.value_text, row.value(), direction);
        row.value_text = view::format_value(next);
        self.c.set_value(row.definition, next);
    }

    // ------------------------------------------------------------------ drawing

    fn draw(&mut self, ui: &mut Ui) {
        let full = ui.max_rect();
        let o = full.min;
        let painter = ui.painter().clone();
        painter.rect_filled(full, 0.0, WINDOW);

        let inner = full.shrink(BORDER);
        let footer_top = self.draw_footer(ui, inner);
        self.draw_title_bar(ui, Rect::from_min_size(inner.min, Vec2::new(inner.width(), TITLE_H)));

        let grid = Rect::from_min_max(
            Pos2::new(inner.min.x + GRID_MARGIN_X, inner.min.y + TITLE_H + GRID_MARGIN_Y),
            Pos2::new(inner.max.x - GRID_MARGIN_X, footer_top - GRID_MARGIN_Y),
        );
        self.draw_game_panel(ui, Rect::from_min_size(grid.min, Vec2::new(PANEL_W, grid.height())));
        let left_x = grid.min.x + PANEL_W + PANEL_GAP;
        let right_x = left_x + COLUMN_W + COLUMN_GAP;
        for (col, x) in [(0usize, left_x), (1usize, right_x)] {
            let mut y = grid.min.y;
            for k in 0..self.columns[col].len() {
                let index = self.columns[col][k];
                if self.rows[index].gap_before {
                    y += GROUP_GAP;
                }
                self.draw_row(ui, index, Rect::from_min_size(Pos2::new(x, y), Vec2::new(COLUMN_W, ROW_H)));
                y += ROW_H;
            }
        }

        // Window border (WPF BorderThickness=1), drawn last so nothing covers it.
        painter.rect_stroke(Rect::from_min_size(o, full.size()), 0.0, Stroke::new(BORDER, LINE), StrokeKind::Inside);
    }

    fn draw_title_bar(&mut self, ui: &mut Ui, rect: Rect) {
        let painter = ui.painter().clone();
        painter.rect_filled(rect, 0.0, TITLE);
        painter.hline(rect.x_range(), rect.max.y - 0.5, Stroke::new(1.0, LINE));

        // Drag area first: the buttons added later sit on top of it.
        let drag = ui.interact(rect, Id::unique("title-drag"), Sense::click_and_drag());
        if drag.drag_started_by(egui::PointerButton::Primary) {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }

        let cy = rect.center().y;
        let dot = Pos2::new(rect.min.x + 16.0 + 5.0, cy);
        painter.circle_filled(dot, 5.0, ACCENT);
        let title = painter.layout_no_wrap("Grounded 2 Trainer".into(), semibold(16.0), TEXT);
        put_centered(&painter, dot.x + 5.0 + 10.0, cy, 16.0, title, TEXT);

        let btn = Vec2::new(34.0, 26.0);
        let close = Rect::from_min_size(Pos2::new(rect.max.x - 6.0 - btn.x, cy - btn.y / 2.0), btn);
        let minimize = close.translate(Vec2::new(-btn.x, 0.0));

        let r = title_button(ui, minimize, "title-min").on_hover_text("Minimize");
        let c = r.rect.center();
        painter.hline(c.x - 7.5..=c.x + 7.5, c.y.round() + 0.5, Stroke::new(1.0, TEXT));
        if r.clicked() {
            ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true));
        }

        let r = title_button(ui, close, "title-close").on_hover_text("Close");
        let c = r.rect.center();
        let s = 4.5;
        painter.line_segment([c + Vec2::new(-s, -s), c + Vec2::new(s, s)], Stroke::new(1.1, TEXT));
        painter.line_segment([c + Vec2::new(-s, s), c + Vec2::new(s, -s)], Stroke::new(1.1, TEXT));
        if r.clicked() {
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        }
    }

    /// Footer (hotkey state + last message). Returns its top edge.
    fn draw_footer(&mut self, ui: &mut Ui, inner: Rect) -> f32 {
        let painter = ui.painter().clone();
        let ui_state = &self.c.ui;
        let (state_text, state_color) = if !ui_state.hook_installed.load(Ordering::SeqCst) {
            ("Hotkeys unavailable (keyboard hook could not be installed)", DIM_TEXT)
        } else if ui_state.hotkeys_enabled.load(Ordering::SeqCst) {
            ("Hotkeys ON  -  Press Ctrl+Shift+Home to disable hotkeys", DIM_TEXT)
        } else {
            ("Hotkeys OFF  -  Press Ctrl+Shift+Home to enable hotkeys", ERROR)
        };
        let message = ui_state.message();
        // WPF rounds each TextBlock's height to whole pixels.
        let line_h = line_h(FONT_SIZE).round();
        let height = 1.0 + 6.0 + line_h + 2.0 + line_h + 6.0;
        let rect = Rect::from_min_max(Pos2::new(inner.min.x, inner.max.y - height), inner.max);
        painter.rect_filled(rect, 0.0, TITLE);
        painter.hline(rect.x_range(), rect.min.y + 0.5, Stroke::new(1.0, LINE));

        let x = rect.min.x + 16.0;
        let width = rect.width() - 32.0;
        let y = rect.min.y + 1.0 + 6.0;
        put(&painter, x, y, FONT_SIZE, painter.layout_no_wrap(state_text.into(), regular(FONT_SIZE), state_color), TEXT);
        if let Some(m) = message {
            let color = if m.error { ERROR } else { DIM_TEXT };
            let galley = elided(&painter, &m.text, regular(FONT_SIZE), color, width);
            let pos = Pos2::new(x, y + line_h + 2.0);
            let hover = Rect::from_min_size(pos, Vec2::new(galley.size().x, line_h));
            put(&painter, pos.x, pos.y, FONT_SIZE, galley, color);
            ui.interact(hover, Id::unique("footer-message"), Sense::hover()).on_hover_text(m.tooltip);
        }
        rect.min.y
    }

    fn draw_game_panel(&mut self, ui: &mut Ui, rect: Rect) {
        let painter = ui.painter().clone();
        painter.rect(rect, CornerRadius::same(4), PANEL, Stroke::new(1.0, LINE), StrokeKind::Inside);

        let x = rect.min.x + 1.0 + 14.0;
        let width = rect.width() - 2.0 - 28.0;
        let mut y = rect.min.y + 1.0 + 6.0;
        let label = |y: &mut f32, text: &str| {
            *y += 10.0;
            let g = painter.layout_no_wrap(text.into(), regular(11.0), DIM_TEXT);
            put(&painter, x, *y, 11.0, g, DIM_TEXT);
            *y += line_h(11.0).round() + 2.0;
        };
        let value = |y: &mut f32, x: f32, text: &str, size: f32, width: f32| {
            let mut job = LayoutJob::simple(text.into(), regular(size), TEXT, width);
            for s in &mut job.sections {
                s.format.line_height = Some(line_h(size));
            }
            let g = painter.layout_job(job);
            let lines = g.rows.len().max(1) as f32;
            put(&painter, x, *y, size, g, TEXT);
            *y += (lines * line_h(size)).round();
        };

        label(&mut y, "GAME PROCESS");
        value(&mut y, x, &self.process_name, 13.0, width);
        label(&mut y, "PROCESS ID");
        value(&mut y, x, &self.process_id, 13.0, width);
        label(&mut y, "STATUS");
        let dot_color = match self.tone {
            StatusTone::Attached => ACCENT,
            StatusTone::Failed => ERROR,
            StatusTone::Waiting => DIM_TEXT,
        };
        painter.circle_filled(Pos2::new(x + 4.0, y + 6.0 + 4.0), 4.0, dot_color);
        value(&mut y, x + 8.0 + 7.0, &self.status_text, 13.0, 145.0_f32.min(width - 15.0));
        label(&mut y, "OPTIONS");
        value(&mut y, x, &self.summary, 12.0, width);
    }

    fn draw_row(&mut self, ui: &mut Ui, index: usize, rect: Rect) {
        let row = &self.rows[index];
        let def = row.definition;
        let tooltip = row.tooltip();
        let opacity = row.opacity();
        let can_activate = row.can_activate();
        let can_edit = row.can_edit_value();
        let (is_on, is_error, is_action) = (row.is_on(), row.is_error(), row.is_action());
        let (has_value, has_step) = (row.has_value(), row.has_step());
        let cy = rect.center().y;

        // The row tooltip (unavailable / failed reason) stays fully visible; the cells are dimmed.
        let row_resp = ui.interact(rect, Id::unique(("row", index)), Sense::hover());
        if let Some(tip) = &tooltip {
            row_resp.on_hover_text(tip.as_str());
        }

        let mut activate = false;
        let mut step: Option<i32> = None;
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            ui.multiply_opacity(opacity);
            let painter = ui.painter().clone();

            // Hotkey.
            let hk = painter.layout_no_wrap(def.hotkey.into(), regular(FONT_SIZE), DIM_TEXT);
            put_centered(&painter, rect.min.x, cy, FONT_SIZE, hk, DIM_TEXT);

            // Toggle dot or APPLY button.
            let cell_x = rect.min.x + HOTKEY_COL_W;
            let resp = if is_action {
                let r = Rect::from_min_size(Pos2::new(cell_x, cy - 9.5), Vec2::new(48.0, 19.0));
                flat_button(ui, r, Id::unique(("apply", index)), can_activate, |painter, r, _| {
                    let g = painter.layout_no_wrap("APPLY".into(), semibold(10.5), ACCENT);
                    put_centered(painter, r.center().x - g.size().x / 2.0, r.center().y, 10.5, g, ACCENT);
                })
            } else {
                let r = Rect::from_min_size(Pos2::new(cell_x + 4.0, cy - 11.0), Vec2::splat(22.0));
                toggle_dot(ui, r, Id::unique(("toggle", index)), can_activate, is_on, is_error)
            };
            if let Some(tip) = &tooltip {
                let _ = resp.clone().on_hover_text(tip.as_str());
            }
            activate = resp.clicked();

            // Value cells (right-aligned): [<] [box] [>].
            let value_w = if !has_value {
                0.0
            } else if has_step {
                20.0 + 66.0 + 20.0
            } else {
                66.0
            };
            let mut name_right = rect.max.x;
            if has_value {
                let left = rect.max.x - value_w;
                name_right = left - 6.0;
                let mut x = left;
                if has_step {
                    let r = Rect::from_min_size(Pos2::new(x, cy - 9.5), Vec2::new(20.0, 19.0));
                    if step_button(ui, r, Id::unique(("down", index)), can_edit, "<").clicked() {
                        step = Some(-1);
                    }
                    x += 20.0;
                }
                let box_rect = Rect::from_min_size(Pos2::new(x + 2.0, cy - 9.5), Vec2::new(62.0, 19.0));
                self.value_box(ui, index, box_rect, can_edit);
                x += 66.0;
                if has_step {
                    let r = Rect::from_min_size(Pos2::new(x, cy - 9.5), Vec2::new(20.0, 19.0));
                    if step_button(ui, r, Id::unique(("up", index)), can_edit, ">").clicked() {
                        step = Some(1);
                    }
                }
            }

            // Name (+ note icon).
            let name_x = cell_x + TOGGLE_COL_W;
            let note_w = if def.note.is_some() { 5.0 + 11.0 } else { 0.0 };
            let name_color = if is_error { ERROR } else { TEXT };
            let g = elided(&painter, def.name, regular(FONT_SIZE), name_color, (name_right - name_x - note_w).max(0.0));
            let name_w = g.size().x;
            put_centered(&painter, name_x, cy, FONT_SIZE, g, name_color);
            if let Some(note) = def.note {
                let c = Pos2::new(name_x + name_w + 5.0 + 5.5, cy + 0.5);
                painter.circle_stroke(c, 4.5, Stroke::new(1.0, DIM_TEXT));
                let i = painter.layout_no_wrap("i".into(), semibold(7.5), DIM_TEXT);
                painter.galley(c - i.size() / 2.0 + Vec2::new(0.0, 0.0), i, DIM_TEXT);
                ui.interact(Rect::from_center_size(c, Vec2::new(12.0, 14.0)), Id::unique(("note", index)), Sense::hover())
                    .on_hover_cursor(CursorIcon::Help)
                    .on_hover_text(note);
            }
        });

        if activate {
            self.on_activate_click(ui, index);
        }
        if let Some(dir) = step {
            self.step(index, dir);
        }
    }

    fn value_box(&mut self, ui: &mut Ui, index: usize, rect: Rect, enabled: bool) {
        let id = Self::value_box_id(index);
        let focused = ui.memory(|m| m.has_focus(id));
        let name = self.rows[index].name();

        // Input filtering (C#: PreviewTextInput / Pasting) and Escape, before the text box sees the events.
        let mut escaped = false;
        if focused {
            let (mut bad_typed, mut bad_paste) = (false, false);
            ui.input_mut(|i| {
                escaped = i.key_pressed(Key::Escape);
                i.events.retain(|e| match e {
                    Event::Text(t) if !view::is_allowed_input(t) => {
                        bad_typed = true;
                        false
                    }
                    Event::Paste(t) if view::try_parse(t).is_none() => {
                        bad_paste = true;
                        false
                    }
                    _ => true,
                });
            });
            if bad_typed {
                self.c.ui.show_message(&format!("{name}: only numbers are allowed."), true);
            }
            if bad_paste {
                self.c.ui.show_message(&format!("{name}: pasted text is not a number."), true);
            }
        }

        let painter = ui.painter().clone();
        let border = if focused { ACCENT } else { LINE };
        painter.rect(rect, CornerRadius::same(2), INPUT, Stroke::new(1.0, border), StrokeKind::Inside);

        let row = &mut self.rows[index];
        let output = ui
            .scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                TextEdit::singleline(&mut row.value_text)
                    .id(id)
                    .font(regular(FONT_SIZE))
                    .text_color(TEXT)
                    // (TextEdit::margin only applies without a custom frame.) Bottom margin: centres the text
                    // like the WPF box does; egui's line box is taller than WPF's.
                    .frame(egui::Frame::NONE.inner_margin(Margin { left: 5, right: 5, top: 0, bottom: 4 }))
                    .align(Align2::RIGHT_CENTER)
                    .desired_width(rect.width())
                    .min_size(rect.size())
                    .interactive(enabled)
                    .show(ui)
            })
            .inner;

        let response = &output.response;
        if response.gained_focus() {
            row.editing = true;
            let mut state = output.state.clone();
            let len = row.value_text.chars().count();
            state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(len),
            )));
            state.store(ui.ctx(), id);
        }
        if escaped && row.editing {
            row.reset_text();
            row.editing = false;
            ui.memory_mut(|m| m.surrender_focus(id));
        }
        // Lost focus (Enter, click elsewhere, Tab) commits; `editing` guards against committing twice.
        if row.editing && !ui.memory(|m| m.has_focus(id)) {
            self.commit_edit(index);
        }
    }
}

impl eframe::App for TrainerApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.refresh();
        self.draw(ui);
        let active = ui.input(|i| i.viewport().focused.unwrap_or(false));
        let editing = self.rows.iter().any(|r| r.editing);
        self.c.ui.typing_in_value_box.store(active && editing, Ordering::SeqCst);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Switches everything off and restores the game's code (main also does this after run_native returns).
        self.c.shutdown();
    }
}

// ---------------------------------------------------------------------- widgets

// Text is placed the way WPF lays it out, so that it lands on the same pixels: a line box of
// (ascent + descent) per point of font size whose top is rounded to whole pixels (UseLayoutRounding),
// with the baseline `ascent` below it. Segoe UI: ascender 2210, descender 514, 2048 units per em.
const ASCENT: f32 = 2210.0 / 2048.0;
const LINE_FACTOR: f32 = (2210.0 + 514.0) / 2048.0;

fn line_h(size: f32) -> f32 {
    size * LINE_FACTOR
}

/// Baseline of the galley's first row, relative to the galley.
fn galley_baseline(galley: &Galley) -> f32 {
    galley.rows.first().map_or(0.0, |r| r.pos.y + r.glyphs.first().map_or(r.size.y * 0.8, |g| g.pos.y))
}

/// Draws a galley whose (WPF) line box starts at `top`.
fn put(painter: &egui::Painter, x: f32, top: f32, size: f32, galley: Arc<Galley>, color: Color32) {
    let baseline = (top.round() + ASCENT * size).round();
    let y = baseline - galley_baseline(&galley);
    painter.galley(Pos2::new(x, y), galley, color);
}

/// Draws a single-line galley vertically centred on `cy` (WPF VerticalAlignment="Center").
fn put_centered(painter: &egui::Painter, x: f32, cy: f32, size: f32, galley: Arc<Galley>, color: Color32) {
    put(painter, x, cy - line_h(size) / 2.0, size, galley, color);
}

/// Single-line text truncated with an ellipsis to `width` (WPF TextTrimming="CharacterEllipsis").
fn elided(painter: &egui::Painter, text: &str, font: FontId, color: Color32, width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text.into(), font, color);
    job.wrap = TextWrapping::truncate_at_width(width);
    painter.layout_job(job)
}

/// WPF FlatButton: input background, line border, accent border on hover, dark accent when pressed.
fn flat_button(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    enabled: bool,
    content: impl FnOnce(&egui::Painter, Rect, bool),
) -> egui::Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let mut resp = ui.interact(rect, id, sense);
    let hovered = enabled && resp.hovered();
    let pressed = enabled && resp.is_pointer_button_down_on();
    let bg = if pressed { ACCENT_DARK } else { INPUT };
    let border = if hovered { ACCENT } else { LINE };
    let painter = ui.painter();
    painter.rect(rect, CornerRadius::same(3), bg, Stroke::new(1.0, border), StrokeKind::Inside);
    content(painter, rect, enabled);
    if enabled {
        resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    }
    resp
}

fn step_button(ui: &mut Ui, rect: Rect, id: Id, enabled: bool, label: &str) -> egui::Response {
    flat_button(ui, rect, id, enabled, |painter, r, _| {
        let g = painter.layout_no_wrap(label.into(), bold(FONT_SIZE), TEXT);
        // Padding 0,0,0,1: the glyph sits one point above centre.
        put_centered(painter, r.center().x - g.size().x / 2.0, r.center().y - 0.5, FONT_SIZE, g, TEXT);
    })
}

/// Title-bar button: transparent, accent border on hover, dark accent when pressed.
fn title_button(ui: &mut Ui, rect: Rect, id: &str) -> egui::Response {
    let resp = ui.interact(rect, Id::unique(id), Sense::click());
    let bg = if resp.is_pointer_button_down_on() { ACCENT_DARK } else { Color32::TRANSPARENT };
    let border = if resp.hovered() { ACCENT } else { Color32::TRANSPARENT };
    ui.painter().rect(rect, CornerRadius::same(3), bg, Stroke::new(1.0, border), StrokeKind::Inside);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Round on/off indicator (WPF ToggleDot): 16 px ring, filled with a dark core when on, red ring on error.
fn toggle_dot(ui: &mut Ui, rect: Rect, id: Id, enabled: bool, on: bool, error: bool) -> egui::Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let mut resp = ui.interact(rect, id, sense);
    let hovered = enabled && resp.hovered();
    let mut ring = if hovered { ACCENT } else { DIM_TEXT };
    if on {
        ring = ACCENT;
    }
    if error {
        ring = ERROR;
    }
    let c = rect.center();
    let painter = ui.painter();
    if on {
        painter.circle_filled(c, 8.0, ACCENT);
    }
    painter.circle_stroke(c, 7.0, Stroke::new(2.0, ring));
    if on {
        painter.circle_filled(c, 4.0, WINDOW);
    }
    if enabled {
        resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    }
    resp
}
