use std::sync::Arc;

use chrono::{Local, NaiveDate};
use eframe::egui;

use crate::panels::timeline::format_game_time;
use crate::recording::{HistoryEntry, HistoryEntryKind, RecordingHistory};
use crate::theme;

const HEADER_H: f32 = 22.0;
const ROW_H: f32 = 28.0;
const ROW_GAP: f32 = 3.0;

#[derive(Clone, Copy)]
enum DisplayItem {
    Header {
        date: NaiveDate,
        y: f32,
    },
    Row {
        idx: usize,
        entry_id: u64,
        y: f32,
        header_y: f32,
    },
}

impl DisplayItem {
    fn y(self) -> f32 {
        match self {
            Self::Header { y, .. } | Self::Row { y, .. } => y,
        }
    }

    fn height(self) -> f32 {
        match self {
            Self::Header { .. } => HEADER_H,
            Self::Row { .. } => ROW_H,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
struct LayoutKey {
    revision: u64,
    entry_count: usize,
    level_filter: Option<String>,
    resolving: bool,
    today: NaiveDate,
}

#[derive(Clone)]
struct CachedLayout {
    key: LayoutKey,
    items: Arc<Vec<DisplayItem>>,
    total_h: f32,
    newest: Option<u64>,
}

fn build_layout(
    history: &RecordingHistory,
    level_filter: Option<&str>,
    resolving: bool,
    key: LayoutKey,
) -> CachedLayout {
    let entries = history.entries();
    let mut visible: Vec<(usize, &HistoryEntry)> = if resolving {
        Vec::new()
    } else {
        entries
            .iter()
            .enumerate()
            .filter(|(_, e)| match (level_filter, e.level.as_deref()) {
                (Some(want), Some(have)) => want == have,
                _ => true,
            })
            .collect()
    };
    let newest = visible.iter().map(|(_, e)| e.entry_id).max();
    visible.sort_by(|(a_idx, a), (b_idx, b)| {
        b.created_at
            .date_naive()
            .cmp(&a.created_at.date_naive())
            .then_with(|| b.pinned.cmp(&a.pinned))
            .then_with(|| b.created_at.cmp(&a.created_at))
            .then_with(|| b_idx.cmp(a_idx))
    });
    let mut items = Vec::with_capacity(visible.len() + 8);
    let mut y = 0.0_f32;
    let mut last_date: Option<NaiveDate> = None;
    let mut header_y = 0.0_f32;
    for (idx, entry) in visible {
        let entry_date = entry.created_at.date_naive();
        if last_date != Some(entry_date) {
            if !items.is_empty() {
                y += ROW_GAP;
            }
            header_y = y;
            items.push(DisplayItem::Header {
                date: entry_date,
                y,
            });
            y += HEADER_H;
            last_date = Some(entry_date);
        }
        if !items.is_empty() {
            y += ROW_GAP;
        }
        items.push(DisplayItem::Row {
            idx,
            entry_id: entry.entry_id,
            y,
            header_y,
        });
        y += ROW_H;
    }
    CachedLayout {
        key,
        items: Arc::new(items),
        total_h: y,
        newest,
    }
}

pub enum HistoryAction {
    Restore(usize),
    ClearSelection,
    SetPin(u64, bool),
    Rename(u64, String),
}

pub fn rows_hidden(history: &RecordingHistory, in_menu: bool, game_in_game: bool) -> bool {
    history.level_is_resolving() || (in_menu && !game_in_game && history.live_level().is_none())
}

pub fn visible_count(history: &RecordingHistory, in_menu: bool, game_in_game: bool) -> usize {
    if rows_hidden(history, in_menu, game_in_game) {
        return 0;
    }
    let level_filter = history.live_level();
    history
        .entries()
        .iter()
        .filter(|e| match (level_filter, e.level.as_deref()) {
            (Some(want), Some(have)) => want == have,
            _ => true,
        })
        .count()
}

pub fn show(
    ui: &mut egui::Ui,
    history: &RecordingHistory,
    in_menu: bool,
    game_in_game: bool,
) -> Vec<HistoryAction> {
    let mut actions = Vec::new();
    ui.style_mut().interaction.selectable_labels = false;

    let level_filter = history.live_level().map(str::to_owned);
    let resolving = history.level_is_resolving();
    let hidden = rows_hidden(history, in_menu, game_in_game);

    let level_label: Option<(String, &str)> = if hidden {
        Some(if in_menu {
            if game_in_game {
                (
                    "Level: Menu / Paused".into(),
                    "The engine isn't simulating — the pause menu, a post-race \
                     dialog, or the main menu after leaving a level (they look \
                     identical from outside). Rows are hidden until a level is \
                     running again.",
                )
            } else {
                (
                    "Level: In Menu".into(),
                    "The game is in a menu. Rows are hidden until a level is \
                     entered — restoring a track's snapshot from the menu would \
                     write over the live buffer.",
                )
            }
        } else {
            (
                "Level: resolving…".into(),
                "The level changed and the track hasn't been identified yet \
                 (usually a fraction of a second — the scan polls fast while \
                 unresolved). Rows are hidden until it is — showing the previous \
                 track's entries here would also let you restore one over the \
                 live buffer.",
            )
        })
    } else if let Some(code) = level_filter.as_deref() {
        let any_untagged = history.entries().iter().any(|e| e.level.is_none());
        let code = if code == "PE" { "Practice" } else { code };
        let pause_suffix = if in_menu { " · paused" } else { "" };
        Some(if any_untagged {
            (
                format!("Track: {}{} · +untagged", code, pause_suffix),
                "History is per-level: entries made on this track, plus ones \
                 marked \"untagged\", which belong to no known track and so \
                 appear everywhere. Switches with the game.",
            )
        } else {
            (
                format!("Track: {}{}", code, pause_suffix),
                "History is per-level: only entries made on this track are listed. \
                 Switches with the game.",
            )
        })
    } else {
        None
    };

    if let Some((text, hover)) = level_label {
        ui.label(
            egui::RichText::new(text)
                .size(10.5)
                .color(theme::TEXT_MUTED),
        )
        .on_hover_text(hover);
        ui.add_space(4.0);
    }

    if hidden {
        let msg = if in_menu && !game_in_game {
            "In Menu\n\nEnter a track to browse and restore takes for that level."
        } else if in_menu {
            "Menu / Paused\n\nResume the level to browse and restore takes."
        } else {
            "Identifying track…"
        };
        theme::well_frame().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                egui::RichText::new(msg)
                    .size(11.5)
                    .color(theme::TEXT_SECONDARY),
            );
        });
        return actions;
    }

    if history.is_empty() {
        theme::well_frame().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                egui::RichText::new(
                    "No history yet.\nRecord, continue, save, or load to create entries.",
                )
                .size(11.5)
                .color(theme::TEXT_SECONDARY),
            );
        });
        return actions;
    }

    let current = history.current_index();
    let today = Local::now().date_naive();
    let yesterday = today.pred_opt();

    let rename_key = egui::Id::new("history_rename_state");
    let mut edit: Option<(u64, String)> = ui.data_mut(|d| d.get_temp(rename_key));

    let layout_key = LayoutKey {
        revision: history.revision(),
        entry_count: history.len(),
        level_filter: level_filter.clone(),
        resolving,
        today,
    };
    let cache_id = ui.id().with("history_layout_cache");
    let cached = ui
        .data(|d| d.get_temp::<CachedLayout>(cache_id))
        .filter(|c| c.key == layout_key)
        .unwrap_or_else(|| {
            let built = build_layout(history, level_filter.as_deref(), resolving, layout_key);
            ui.data_mut(|d| d.insert_temp(cache_id, built.clone()));
            built
        });

    let current_visible = current.is_some_and(|c| {
        cached
            .items
            .iter()
            .any(|item| matches!(*item, DisplayItem::Row { idx, .. } if idx == c))
    });

    let mut f2_reveal = None;
    if edit.is_none()
        && current_visible
        && !ui.ctx().wants_keyboard_input()
        && ui.input(|i| i.key_pressed(egui::Key::F2))
    {
        if let Some(e) = current.and_then(|i| history.entries().get(i)) {
            edit = Some((e.entry_id, e.custom_name.clone().unwrap_or_default()));
            f2_reveal = Some(e.entry_id);
            ui.memory_mut(|m| m.request_focus(egui::Id::new(("hist_rename", e.entry_id))));
        }
    }

    egui::ScrollArea::vertical()
        .id_salt("history_runs")
        .animated(false)
        .auto_shrink([false, false])
        .drag_to_scroll(false)
        .show_viewport(ui, |ui, viewport| {
            let entries = history.entries();
            if cached.items.is_empty() && !resolving {
                theme::well_frame().show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(
                        egui::RichText::new("No history for this track yet.")
                            .size(11.5)
                            .color(theme::TEXT_SECONDARY),
                    );
                });
                return;
            }
            let newest = cached.newest;
            let seen_key = ui.id().with("newest_history_entry");
            let previous: Option<u64> = ui.data(|d| d.get_temp(seen_key));
            let reveal = f2_reveal.or_else(|| {
                newest.filter(|id| previous.is_some_and(|seen| *id > seen))
            });
            if let Some(id) = newest {
                ui.data_mut(|d| d.insert_temp(seen_key, id));
            }

            let avail_w = ui.available_width().max(1.0);
            let content_h = (cached.total_h + 40.0).max(viewport.height());
            let (canvas_rect, _) =
                ui.allocate_exact_size(egui::vec2(avail_w, content_h), egui::Sense::hover());
            let origin = canvas_rect.min;

            let view_top = (viewport.min.y - 40.0).max(0.0);
            let view_bot = viewport.max.y + 40.0;
            let first = cached
                .items
                .partition_point(|item| item.y() + item.height() < view_top);

            for item in &cached.items[first..] {
                if item.y() > view_bot {
                    break;
                }
                let rect = egui::Rect::from_min_size(
                    origin + egui::vec2(0.0, item.y()),
                    egui::vec2(avail_w, item.height()),
                );
                match *item {
                    DisplayItem::Header { date, .. } => {
                        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(rect), |ui| {
                            render_day_header(ui, date, today, yesterday);
                        });
                    }
                    DisplayItem::Row { idx, .. } => {
                        if let Some(entry) = entries.get(idx) {
                            let is_current = current == Some(idx);
                            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(rect), |ui| {
                                render_row(
                                    ui,
                                    entry,
                                    idx,
                                    is_current,
                                    &mut edit,
                                    &mut actions,
                                    (history.live_physics(), history.live_rider()),
                                );
                            });
                        }
                    }
                }
            }

            if let Some(reveal_id) = reveal {
                if let Some(DisplayItem::Row { y, header_y, .. }) = cached.items.iter().find(|item| {
                    matches!(**item, DisplayItem::Row { entry_id, .. } if entry_id == reveal_id)
                }) {
                    let row_rect = egui::Rect::from_min_size(
                        origin + egui::vec2(0.0, *y),
                        egui::vec2(avail_w, ROW_H),
                    );
                    let span_rect = egui::Rect::from_min_max(
                        origin + egui::vec2(0.0, *header_y),
                        row_rect.max,
                    );
                    let target = if span_rect.height() > viewport.height() {
                        row_rect
                    } else {
                        span_rect
                    };
                    ui.scroll_to_rect(target, Some(egui::Align::Min));
                    ui.ctx().request_repaint();
                }
            }

            if cached.total_h < content_h {
                let empty_rect = egui::Rect::from_min_max(
                    origin + egui::vec2(0.0, cached.total_h),
                    origin + egui::vec2(avail_w, content_h),
                );
                let resp = ui.interact(
                    empty_rect,
                    ui.id().with("history_empty_space"),
                    egui::Sense::click(),
                );
                if resp.clicked() {
                    actions.push(HistoryAction::ClearSelection);
                }
            }
        });

    ui.data_mut(|d| match &edit {
        Some(e) => d.insert_temp(rename_key, e.clone()),
        None => d.remove::<(u64, String)>(rename_key),
    });

    actions
}

fn render_day_header(
    ui: &mut egui::Ui,
    date: NaiveDate,
    today: NaiveDate,
    yesterday: Option<NaiveDate>,
) -> egui::Rect {
    let top = ui.cursor().min;
    let short = date.format("%-d %b");
    let label = if date == today {
        format!("Today · {}", short)
    } else if Some(date) == yesterday {
        format!("Yesterday · {}", short)
    } else {
        date.format("%a %-d %b %Y").to_string()
    };
    ui.add_space(6.0);
    let label = ui.label(
        egui::RichText::new(label)
            .size(10.0)
            .strong()
            .color(theme::TEXT_MUTED),
    );
    ui.add_space(2.0);
    egui::Rect::from_min_max(top, label.rect.max)
}

fn render_row(
    ui: &mut egui::Ui,
    entry: &HistoryEntry,
    idx: usize,
    is_current: bool,
    edit: &mut Option<(u64, String)>,
    actions: &mut Vec<HistoryAction>,
    live_stamps: (Option<&str>, Option<&str>),
) -> egui::Response {
    let (live_physics, live_rider) = live_stamps;
    let parts = parse_entry(entry);
    let restorable = entry.can_restore();
    let time_str = entry.created_at.format("%H:%M").to_string();

    let unavailable = !restorable && entry.kind != HistoryEntryKind::SaveMarker;
    let row_color = if unavailable {
        theme::TEXT_MUTED
    } else if parts.is_marker {
        match entry.kind {
            HistoryEntryKind::SaveMarker => theme::CHIP_BLUE_FG,
            _ => theme::TEXT_SECONDARY,
        }
    } else {
        theme::TEXT_PRIMARY
    };

    let mut frame = egui::Frame::none()
        .rounding(egui::Rounding::same(5.0))
        .inner_margin(egui::Margin::symmetric(5.0, 3.0));
    if is_current {
        frame = frame
            .fill(egui::Color32::from_rgba_unmultiplied(76, 141, 246, 36))
            .stroke(egui::Stroke::new(1.0_f32, theme::ACCENT_CONT));
    } else if entry.pinned {
        frame = frame
            .fill(theme::BG_CARD)
            .stroke(egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE));
    } else {
        frame = frame.fill(egui::Color32::TRANSPARENT);
    }

    let frame_resp = frame.show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.set_height(ROW_H - 6.0);
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;

            let (glyph, base_color) = if entry.pinned {
                ("★", theme::ACCENT_GOLD)
            } else {
                ("☆", theme::TEXT_MUTED)
            };
            let star = ui.add_sized(
                egui::vec2(20.0, 20.0),
                egui::Label::new(egui::RichText::new(glyph).size(15.0).color(base_color))
                    .sense(egui::Sense::click()),
            );
            let over = star.contains_pointer();
            let down = star.is_pointer_button_down_on();
            if over || down {
                ui.painter().rect_filled(
                    star.rect,
                    3.0,
                    egui::Color32::from_rgba_unmultiplied(
                        255,
                        255,
                        255,
                        if down { 36 } else { 18 },
                    ),
                );
                let hc = if entry.pinned {
                    egui::Color32::from_rgb(255, 214, 112)
                } else {
                    theme::TEXT_PRIMARY
                };
                ui.painter().text(
                    star.rect.center(),
                    egui::Align2::CENTER_CENTER,
                    glyph,
                    egui::FontId::proportional(if down { 14.0 } else { 15.0 }),
                    hc,
                );
            }
            let star = star
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(if entry.pinned {
                    "Unpin"
                } else {
                    "Pin (keep forever)"
                });
            if star.clicked() {
                actions.push(HistoryAction::SetPin(entry.entry_id, !entry.pinned));
            }

            let editing = edit.as_ref().is_some_and(|(id, _)| *id == entry.entry_id);
            let body = ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !editing {
                    ui.label(
                        egui::RichText::new(&time_str)
                            .size(10.5)
                            .color(theme::TEXT_MUTED)
                            .monospace(),
                    );
                    let physics = entry.physics.as_deref().zip(live_physics);
                    let physics =
                        physics
                            .filter(|(stamp, live)| stamp != live)
                            .map(|(stamp, live)| {
                                format!(
                                    "Recorded under {}; the game is running {}. Different x87 \
                                 precision, so this take will not replay bit-exact.",
                                    stamp, live
                                )
                            });
                    let rider = entry.rider.as_deref().zip(live_rider);
                    let rider = rider
                        .filter(|(stamp, live)| stamp != live)
                        .map(|(stamp, live)| {
                            format!(
                                "Recorded as {}; the rider is {}. A different character or \
                                 stance has different physics, so this take will not line up.",
                                stamp, live
                            )
                        });
                    for hover in [physics, rider].into_iter().flatten() {
                        ui.label(
                            egui::RichText::new("\u{26A0}")
                                .size(11.0)
                                .color(theme::ACCENT_WARN),
                        )
                        .on_hover_text(hover);
                    }
                    if entry.level.is_none() {
                        ui.label(
                            egui::RichText::new("untagged")
                                .size(9.0)
                                .color(theme::TEXT_MUTED),
                        )
                        .on_hover_text(
                            "No level tag — this recording is not associated \
                             with a track, so it appears in every track's \
                             history.",
                        );
                    }
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let recovered = entry
                        .custom_name
                        .as_deref()
                        .is_some_and(|n| n == "⟲" || n.starts_with("Recovered ·"));
                    let icon = if recovered {
                        "⟲"
                    } else if entry.kind == HistoryEntryKind::SaveMarker {
                        "◆"
                    } else if unavailable {
                        "⊘"
                    } else {
                        "▶"
                    };
                    ui.label(
                        egui::RichText::new(icon)
                            .color(if unavailable {
                                theme::TEXT_MUTED
                            } else {
                                kind_color(entry.kind)
                            })
                            .size(12.0),
                    );
                    if let Some(cs) = entry.finish_time_cs {
                        let source = if entry.finish_time_exact {
                            "the HUD timer"
                        } else {
                            "the start-line to finish-line ticks of the recording \
                             (the HUD timer feed was empty; within ~0.05 s)"
                        };
                        ui.label(egui::RichText::new("\u{1F3C1}").size(12.5))
                            .on_hover_text(format!(
                                "Crossed the finish line — race time {} from {}; \
                                 the recording was auto-stopped there",
                                crate::recording::format_finish_time(cs, entry.finish_time_exact),
                                source
                            ));
                    }
                    if editing {
                        let id = egui::Id::new(("hist_rename", entry.entry_id));
                        let (done, esc, name) = {
                            let buf = &mut edit.as_mut().unwrap().1;
                            let te = ui.add(
                                egui::TextEdit::singleline(buf)
                                    .id(id)
                                    .desired_width(155.0)
                                    .hint_text("name…"),
                            );
                            let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
                            (te.lost_focus(), esc, buf.clone())
                        };
                        if esc {
                            *edit = None;
                        } else if done {
                            actions.push(HistoryAction::Rename(entry.entry_id, name));
                            *edit = None;
                        }
                    } else if let Some(name) = entry.custom_name.as_deref().filter(|_| !recovered) {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(name)
                                    .size(12.5)
                                    .strong()
                                    .color(row_color),
                            )
                            .truncate(),
                        );
                        if !parts.total.is_empty() {
                            ui.label(
                                egui::RichText::new(parts.total.trim())
                                    .monospace()
                                    .size(10.5)
                                    .color(theme::TEXT_SECONDARY),
                            );
                        }
                    } else {
                        if !parts.total.is_empty() {
                            let mut rt = egui::RichText::new(format!("{:>7}", parts.total))
                                .monospace()
                                .size(11.5)
                                .color(row_color);
                            if parts.is_marker {
                                rt = rt.italics();
                            }
                            ui.label(rt);
                        }
                        let mut ctx_rt = egui::RichText::new(&parts.context).size(11.5).color(
                            if parts.total.is_empty() {
                                row_color
                            } else {
                                theme::TEXT_SECONDARY
                            },
                        );
                        if parts.is_marker {
                            ctx_rt = ctx_rt.italics();
                        }
                        ui.add(egui::Label::new(ctx_rt).truncate());
                    }
                });
            });

            if !editing {
                let hover = if restorable {
                    "Click to restore · right-click or F2 to rename"
                } else if entry.kind == HistoryEntryKind::SaveMarker {
                    "Saved file marker · right-click or F2 to rename"
                } else {
                    "Recording blob unavailable on disk · right-click to rename or unpin"
                };
                let mut r = body
                    .response
                    .interact(egui::Sense::click())
                    .on_hover_text(hover);
                if restorable {
                    r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
                }
                crate::probe::tag_with(&r, || format!("history.row.{}", entry.entry_id));
                let clicked = r.clicked();
                r.context_menu(|ui| {
                    if restorable && ui.button("▶  Restore").clicked() {
                        actions.push(HistoryAction::Restore(idx));
                        ui.close_menu();
                    }
                    let pin_label = if entry.pinned {
                        "☆  Unpin"
                    } else {
                        "★  Pin"
                    };
                    if ui.button(pin_label).clicked() {
                        actions.push(HistoryAction::SetPin(entry.entry_id, !entry.pinned));
                        ui.close_menu();
                    }
                    if ui.button("✏  Rename…").clicked() {
                        *edit = Some((
                            entry.entry_id,
                            entry.custom_name.clone().unwrap_or_default(),
                        ));
                        ui.memory_mut(|m| {
                            m.request_focus(egui::Id::new(("hist_rename", entry.entry_id)))
                        });
                        ui.close_menu();
                    }
                });
                if restorable && clicked {
                    actions.push(HistoryAction::Restore(idx));
                }
            }
        });
    });

    if entry.pinned && !is_current {
        let bar = egui::Rect::from_min_max(
            frame_resp.response.rect.min + egui::vec2(0.0, 2.0),
            egui::pos2(
                frame_resp.response.rect.left() + 2.5,
                frame_resp.response.rect.bottom() - 2.0,
            ),
        );
        ui.painter().rect_filled(bar, 1.5, theme::ACCENT_GOLD);
    } else if !is_current && frame_resp.response.contains_pointer() {
        ui.painter().rect_stroke(
            frame_resp.response.rect,
            5.0,
            egui::Stroke::new(1.0_f32, theme::BORDER),
        );
    }

    frame_resp.response
}

fn kind_color(kind: HistoryEntryKind) -> egui::Color32 {
    match kind {
        HistoryEntryKind::Snapshot => theme::ACCENT_GOLD,
        HistoryEntryKind::SaveMarker => theme::ACCENT_CONT,
        HistoryEntryKind::LoadSnapshot => theme::ACCENT_PLAY,
    }
}

struct Parts {
    total: String,
    context: String,
    is_marker: bool,
}

fn parse_entry(entry: &HistoryEntry) -> Parts {
    match entry.kind {
        HistoryEntryKind::SaveMarker => Parts {
            total: String::new(),
            context: entry
                .label
                .strip_prefix("Save: ")
                .map(|name| format!("Saved {}", name))
                .unwrap_or_else(|| entry.label.clone()),
            is_marker: true,
        },
        HistoryEntryKind::LoadSnapshot => Parts {
            total: String::new(),
            context: entry
                .label
                .strip_prefix("Load: ")
                .map(|name| format!("Loaded {}", name))
                .unwrap_or_else(|| entry.label.clone()),
            is_marker: false,
        },
        HistoryEntryKind::Snapshot => parse_snapshot(entry),
    }
}

fn finished_parts(cs: u32, exact: bool) -> Parts {
    Parts {
        total: format!("Finish {}", crate::recording::format_finish_time(cs, exact)),
        context: String::new(),
        is_marker: false,
    }
}

fn parse_snapshot(entry: &HistoryEntry) -> Parts {
    if entry.end_tick == 0 && !entry.label.is_empty() {
        return Parts {
            total: String::new(),
            context: entry.label.clone(),
            is_marker: false,
        };
    }
    let clock_start = entry.clock_start.or(entry.first_moving).unwrap_or(0);
    let total = format_game_time(entry.end_tick, clock_start);
    if let Some(cs) = entry.finish_time_cs {
        return finished_parts(cs, entry.finish_time_exact);
    }
    if entry.start_tick > 0 {
        return Parts {
            total,
            context: format!(
                "from {} · {}",
                entry.start_tick,
                format_game_time(entry.start_tick, clock_start)
            ),
            is_marker: false,
        };
    }
    Parts {
        total,
        context: String::new(),
        is_marker: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn history_frame(ctx: &egui::Context, history: &RecordingHistory, offset: Option<f32>) -> f32 {
        let mut scroll_y = 0.0;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(340.0, 240.0),
            )),
            focused: false,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let id = ui.make_persistent_id(egui::Id::new("history_runs"));
                if let Some(y) = offset {
                    let mut state = egui::scroll_area::State::load(ctx, id).unwrap_or_default();
                    state.offset.y = y;
                    state.store(ctx, id);
                }
                assert!(show(ui, history, false, true).is_empty());
                scroll_y = egui::scroll_area::State::load(ctx, id).unwrap().offset.y;
            });
        });
        scroll_y
    }

    fn full_history() -> (RecordingHistory, crate::recording::RecordingSnapshot) {
        let mut state = tas_shared::zeroed_boxed();
        state.recorded_count = 10;
        let snapshot = crate::recording::RecordingSnapshot::from_state(&state);
        let mut history = RecordingHistory::new(20);
        for _ in 0..20 {
            history.push_snapshot_data(snapshot.clone(), "Recorded 0:00.10");
        }
        (history, snapshot)
    }

    #[test]
    fn new_run_at_capacity_is_revealed_without_focus_or_clicks() {
        let ctx = egui::Context::default();
        let (mut history, snapshot) = full_history();
        history_frame(&ctx, &history, None);
        assert!(history_frame(&ctx, &history, Some(250.0)) > 200.0);
        let count = history.len();
        history.push_snapshot_data(snapshot, "Recorded 0:00.11");
        assert_eq!(history.len(), count, "eviction keeps the count unchanged");
        history_frame(&ctx, &history, None);
        assert!(
            history_frame(&ctx, &history, None) < 1.0,
            "new run must be visible together with its day header"
        );
    }

    #[test]
    fn reveal_from_the_top_keeps_the_day_header_in_view() {
        let ctx = egui::Context::default();
        let (mut history, snapshot) = full_history();
        let pinned = history.entries()[0].entry_id;
        history.set_pinned(pinned, true);
        for _ in 0..3 {
            assert_eq!(history_frame(&ctx, &history, None), 0.0);
        }
        history.push_snapshot_data(snapshot, "Recorded 0:00.11");
        let offsets: Vec<f32> = (0..4)
            .map(|_| history_frame(&ctx, &history, None))
            .collect();
        assert!(
            offsets.iter().all(|y| *y < 1.0),
            "reveal scrolled the header away: {offsets:?}"
        );
    }

    #[test]
    fn history_refresh_and_rename_preserve_manual_scroll() {
        let ctx = egui::Context::default();
        let (mut history, _) = full_history();
        history_frame(&ctx, &history, None);
        let offset = history_frame(&ctx, &history, Some(250.0));
        let newest = history.entries().last().unwrap().entry_id;
        history.rename(newest, "My run");
        history.clear_selection();
        for _ in 0..3 {
            assert_eq!(history_frame(&ctx, &history, None), offset);
        }
    }

    #[test]
    fn finished_run_has_one_race_time() {
        let exact = finished_parts(4_690, true);
        assert_eq!(exact.total, "Finish 0:46.90");
        assert!(exact.context.is_empty());

        let estimated = finished_parts(4_690, false);
        assert_eq!(estimated.total, "Finish ~0:46.90");
        assert!(estimated.context.is_empty());
    }

    #[test]
    fn times_count_from_the_start_line() {
        let mut state = tas_shared::zeroed_boxed();
        state.recorded_count = 3;
        state.rec_coords[0] = [519.2, -1401.6, 53.6];
        state.rec_coords[1] = [519.2, -1401.1, 99.0];
        state.rec_coords[2] = [519.2, -1400.6, 100.0];
        let snapshot = crate::recording::RecordingSnapshot::from_state(&state);
        let mut history = RecordingHistory::new(4);
        history.set_live_level(Some("FE"));
        history.push_snapshot_data(snapshot, "Recorded");
        let entry = &history.entries()[0];
        assert_eq!(entry.first_moving, Some(1));
        assert_eq!(entry.clock_start, Some(2));
        assert_eq!(
            parse_entry(entry).total,
            crate::recording::format_recording_duration(1)
        );
    }

    #[test]
    fn a_tick_before_the_clock_start_reads_negative() {
        assert_eq!(format_game_time(1000, 1147), "-0:01.47");
        assert_eq!(format_game_time(1147, 1147), "0:00.00");
    }

    #[test]
    fn an_edit_entry_shows_its_action() {
        let mut state = tas_shared::zeroed_boxed();
        state.recorded_count = 1456;
        let snapshot = crate::recording::RecordingSnapshot::from_state(&state);
        let mut history = RecordingHistory::new(4);
        history.push_snapshot_data_with_session(snapshot, "Deleted D 1235-1307t", 0, 0, None);
        let parts = parse_entry(&history.entries()[0]);
        assert_eq!(parts.context, "Deleted D 1235-1307t");
        assert!(parts.total.is_empty(), "not 0:00.00");
    }

    #[test]
    fn main_menu_without_live_level_hides_unfiltered_rows() {
        let (history, _) = full_history();
        assert!(rows_hidden(&history, true, false));
        assert_eq!(visible_count(&history, true, false), 0);
        assert!(!rows_hidden(&history, false, true));
        assert_eq!(visible_count(&history, false, true), history.len());
    }

    #[test]
    fn virtualized_layout_handles_600_entries_pin_filter_and_slice() {
        let mut state = tas_shared::zeroed_boxed();
        state.recorded_count = 50;
        let snap = crate::recording::RecordingSnapshot::from_state(&state);
        let mut history = RecordingHistory::new(650);
        history.set_live_level(Some("FE"));
        for i in 0..600 {
            history.push_snapshot_data(snap.clone(), format!("Run {i}"));
        }
        let today = chrono::Local::now().date_naive();
        let key1 = LayoutKey {
            revision: history.revision(),
            entry_count: history.len(),
            level_filter: Some("FE".to_string()),
            resolving: false,
            today,
        };
        let layout1 = build_layout(&history, Some("FE"), false, key1.clone());
        assert_eq!(layout1.items.len(), 601);
        let first_mid = layout1
            .items
            .partition_point(|item| item.y() + item.height() < 5000.0);
        assert!(first_mid > 50 && first_mid < 550);
        assert!(layout1.items[first_mid].y() + layout1.items[first_mid].height() >= 5000.0);

        let first_id = history.entries()[0].entry_id;
        history.set_pinned(first_id, true);
        assert_ne!(history.revision(), key1.revision);
        let layout_pinned = build_layout(
            &history,
            Some("FE"),
            false,
            LayoutKey {
                revision: history.revision(),
                ..key1.clone()
            },
        );
        let first_row = layout_pinned
            .items
            .iter()
            .find_map(|item| match *item {
                DisplayItem::Row { entry_id, .. } => Some(entry_id),
                _ => None,
            })
            .unwrap();
        assert_eq!(first_row, first_id);

        let layout_other_level = build_layout(
            &history,
            Some("AH"),
            false,
            LayoutKey {
                level_filter: Some("AH".to_string()),
                ..key1
            },
        );
        assert!(layout_other_level.items.is_empty());
    }
}
