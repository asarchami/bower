//! The preview panel: five metadata rows and one kind icon (design sections
//! 5 and 8, R-17, R-58).
//!
//! The panel reads one `PreviewBody`. A body without a view draws one message
//! row, so the window keeps its shape and does not panic (R-23).

use bower_config::Theme;
use bower_core::PreviewState;
use bower_preview::{IconId, PreviewBody};

use crate::colour::token;
// An explicit list, because the prelude glob also brings gpui's `test` name.
use crate::gpui_prelude::{
    Context, Div, IntoElement, ParentElement, Render, Styled, Window, div, px,
};

/// The glyph of one icon token (R-58).
///
/// The panel draws a glyph, so a live entry never shows the token text. An
/// unknown token reads the file mark, because a file is the common entry.
pub fn glyph(icon: &IconId) -> &'static str {
    match icon.as_str() {
        "dir" => "▸",
        "symlink" => "↗",
        "fifo" | "socket" | "char" | "block" => "◦",
        "broken" => "!",
        _ => "·",
    }
}

/// The window view of the preview panel.
pub struct PreviewView {
    pub state: PreviewState,
    pub theme: Theme,
}

impl PreviewView {
    pub fn new(theme: Theme) -> Self {
        Self {
            state: PreviewState::default(),
            theme,
        }
    }

    /// The label and value pairs that the panel draws (R-17).
    ///
    /// A metadata body gives its five rows. Any other body gives one row, so
    /// the panel never draws an empty frame (R-23).
    pub fn rows(&self) -> Vec<(String, String)> {
        match &self.state.body {
            PreviewBody::Meta(view) => view.rows.to_vec(),
            PreviewBody::Message(text) => vec![("Preview".to_string(), text.clone())],
            _ => vec![("Preview".to_string(), "no view for this entry".to_string())],
        }
    }

    /// The icon of the body (R-58).
    pub fn icon(&self) -> IconId {
        match &self.state.body {
            PreviewBody::Meta(view) => view.icon.clone(),
            PreviewBody::Message(_) => IconId::new("broken"),
            _ => IconId::new("file"),
        }
    }

    /// The share of the window that the panel takes.
    ///
    /// A collapsed panel takes no width, and it keeps the stored width for the
    /// next restore (R-9).
    pub fn width(&self) -> f32 {
        if self.state.collapsed {
            0.0
        } else {
            self.state.width
        }
    }

    /// Collapse or restore the panel.
    pub fn toggle(&mut self) -> bool {
        self.state.toggle()
    }

    /// The column of the panel.
    pub fn element(&self) -> Div {
        let label_colour = token(&self.theme, "row", "meta");
        let value_colour = token(&self.theme, "row", "name");
        let mut column = div().flex().flex_col().gap(px(4.0)).px(px(8.0)).py(px(6.0));
        if self.state.collapsed {
            return column;
        }
        let icon = self.icon();
        let mark_colour = match self.theme.color("icon", icon.as_str()) {
            Some(_) => token(&self.theme, "icon", icon.as_str()),
            None => value_colour,
        };
        column = column.child(
            div()
                .text_size(px(12.0))
                .text_color(mark_colour)
                .child(crate::icons::token_icon(&icon)),
        );
        for (label, value) in self.rows() {
            column = column.child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(6.0))
                    .child(
                        div()
                            .w(px(88.0))
                            .text_size(px(11.0))
                            .text_color(label_colour)
                            .child(label),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(12.0))
                            .text_color(value_colour)
                            .whitespace_normal()
                            .child(value),
                    ),
            );
        }
        column
    }
}

impl Render for PreviewView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        self.element()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use bower_preview::{MetaView, PreviewBody};

    use super::*;

    fn meta_body() -> PreviewBody {
        let rows: Vec<(String, String)> = [
            ("Name", "notes.txt"),
            ("Kind", "file"),
            ("Size", "1.5 KiB"),
            ("Changed", "2026-02-27 12:00"),
            ("Permissions", "rw-r--r--"),
        ]
        .into_iter()
        .map(|(label, value)| (label.to_string(), value.to_string()))
        .collect();
        PreviewBody::Meta(MetaView {
            rows: Arc::from(rows),
            icon: IconId::new("file"),
        })
    }

    fn view(body: PreviewBody) -> PreviewView {
        let mut view = PreviewView::new(Theme::default());
        view.state.body = body;
        view.state.width = 0.2;
        view
    }

    #[test]
    fn a_metadata_body_draws_five_rows() {
        let view = view(meta_body());
        let rows = view.rows();
        assert_eq!(rows.len(), 5);
        let labels: Vec<&str> = rows.iter().map(|(label, _)| label.as_str()).collect();
        assert_eq!(labels, ["Name", "Kind", "Size", "Changed", "Permissions"]);
        assert_eq!(view.icon(), IconId::new("file"));
        assert_eq!(view.width(), 0.2);
    }

    #[test]
    fn a_collapse_keeps_the_width_for_the_restore() {
        let mut view = view(meta_body());
        assert!(view.toggle());
        assert_eq!(view.width(), 0.0);
        assert!(!view.toggle());
        assert_eq!(view.width(), 0.2);
        assert_eq!(view.rows().len(), 5);
    }

    #[test]
    fn each_icon_token_reads_one_glyph() {
        let cases = [
            ("dir", "▸"),
            ("file", "·"),
            ("symlink", "↗"),
            ("fifo", "◦"),
            ("socket", "◦"),
            ("char", "◦"),
            ("block", "◦"),
            ("broken", "!"),
        ];
        for (token, mark) in cases {
            assert_eq!(glyph(&IconId::new(token)), mark, "{token}");
        }
    }

    #[test]
    fn an_unknown_icon_token_reads_the_file_glyph() {
        assert_eq!(glyph(&IconId::new("unknown")), "·");
        assert_eq!(glyph(&IconId::new("")), "·");
        assert_eq!(glyph(&IconId::new("Dir")), "·");
    }

    #[test]
    fn a_failure_body_draws_one_row() {
        let view = view(PreviewBody::Message("no preview".to_string()));
        let rows = view.rows();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, "Preview");
        assert_eq!(rows[0].1, "no preview");
        assert_eq!(view.icon(), IconId::new("broken"));
    }
}
