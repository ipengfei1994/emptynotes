//! 无相笔记 (EmptyNotes) — desktop application entry point.
//!
//! GPUI-based desktop shell over the `emptynotes` core library. Boots a window
//! with a two-pane workspace: the capture queue (inbox) on the left, the
//! selected note on the right. This is the product surface; the CLI remains
//! available as `emptynotes-cli` for headless workflows and tests.

use std::env;
use std::path::PathBuf;

use emptynotes::models::zettel::Zettel;
use emptynotes::workflow::inbox::Inbox;

use gpui::{
    div, prelude::*, px, rgb, size, App, Application, Bounds, Context, Entity, FontWeight, Render,
    Window, WindowBounds, WindowOptions, StatefulInteractiveElement,
};

/// Application state shared across the workspace. Stored as a GPUI model so the
/// root view can observe it and re-render on selection changes.
struct AppState {
    items: Vec<Zettel>,
    selected: Option<usize>,
}

impl AppState {
    fn new(inbox_path: &str) -> Self {
        let inbox = Inbox::new(inbox_path);
        let items = inbox.list().unwrap_or_default();
        AppState {
            selected: if items.is_empty() { None } else { Some(0) },
            items,
        }
    }
}

/// Root workspace view: a quiet two-pane reader.
struct RootView {
    state: Entity<AppState>,
}

impl Render for RootView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (items, selected) = cx.read_entity(&self.state, |s, _| (s.items.clone(), s.selected));

        div()
            .flex()
            .flex_row()
            .size_full()
            .bg(rgb(0x1e1e2e))
            .text_color(rgb(0xcdd6f4))
            .font_family("system-ui")
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(300.0))
                    .h_full()
                    .bg(rgb(0x181825))
                    .border_1()
                    .border_color(rgb(0x313244))
                    .child(
                        div()
                            .p_3()
                            .text_xs()
                            .text_color(rgb(0x6c7086))
                            .child(format!("收件箱 · {} 条", items.len())),
                    )
                    .children(items.iter().enumerate().map(|(i, z)| {
                        let is_selected = selected == Some(i);
                        div()
                            .p_3()
                            .cursor_pointer()
                            .id(i)
                            .when(is_selected, |d| d.bg(rgb(0x313244)))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::BOLD)
                                    .child(z.title.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(0x6c7086))
                                    .child(format_created(&z)),
                            )
                            .on_click({
                                let state = self.state.clone();
                                move |_, _window, app| {
                                    app.update_entity(&state, |s, _| {
                                        s.selected = Some(i);
                                    });
                                }
                            })
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .p_8()
                    .gap_4()
                    .child(match selected {
                        Some(i) => {
                            let z = &items[i];
                            div()
                                .flex()
                                .flex_col()
                                .gap_4()
                                .child(
                                    div()
                                        .text_2xl()
                                        .font_weight(FontWeight::BOLD)
                                        .child(z.title.clone()),
                                )
                                .child(
                                    div()
                                        .text_base()
                                        .text_color(rgb(0xa6adc8))
                                        .child(z.content.clone()),
                                )
                        }
                        None => div()
                            .text_base()
                            .text_color(rgb(0x6c7086))
                            .child("无相 · 空"),
                    }),
            )
    }
}

fn format_created(z: &Zettel) -> String {
    z.created_at.format("%Y-%m-%d %H:%M").to_string()
}

fn data_dir() -> PathBuf {
    match env::var("EMPTYNOTES_DATA") {
        Ok(p) => PathBuf::from(p),
        Err(_) => PathBuf::from("data"),
    }
}

fn main() {
    let dir = data_dir();
    let inbox_path = dir.join("inbox");
    let inbox_str = inbox_path.to_string_lossy().into_owned();

    Application::new().run(move |cx: &mut App| {
        let state = cx.new(|_| AppState::new(&inbox_str));
        let bounds = Bounds::centered(None, size(px(1000.0), px(700.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |_, cx| cx.new(|_| RootView { state: state.clone() }),
        )
        .unwrap();
    });
}
