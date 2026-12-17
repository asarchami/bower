//! The notification area: one row for each notice (R-41, design section 13).
//!
//! A row reads `<kind>: <text>`. A notice with an action adds ` [<action>]`.
//! The area draws an error row in the rejected colour and every other row in
//! the muted colour.

use bower_config::Theme;
use bower_core::{Notice, NoticeKind};

use crate::colour::token;
// An explicit list, because the prelude glob also brings gpui's `test` name.
use crate::gpui_prelude::{
    ClickEvent, Context, Div, InteractiveElement, IntoElement, ParentElement, Render, Rgba,
    StatefulInteractiveElement, Styled, TestSupportExt, Window, div, px,
};
use crate::root::Root;

/// The short name of one notice kind, for a row.
fn kind_label(kind: NoticeKind) -> &'static str {
    match kind {
        NoticeKind::Info => "info",
        NoticeKind::Error => "error",
        NoticeKind::Task => "task",
    }
}

/// The rows of the notification area (R-41).
pub fn rows(notices: &[Notice]) -> Vec<String> {
    notices
        .iter()
        .map(|notice| {
            let mut row = format!("{}: {}", kind_label(notice.kind), notice.text);
            if let Some(action) = &notice.action {
                row.push_str(" [");
                row.push_str(action);
                row.push(']');
            }
            row
        })
        .collect()
}

/// The colour of one notification row (R-242, AG-39).
fn row_colour(theme: &Theme, kind: NoticeKind) -> Rgba {
    match kind {
        NoticeKind::Error => token(theme, "palette", "rejected"),
        _ => token(theme, "palette", "muted"),
    }
}

/// The notification area of the window (R-41).
pub struct NotificationArea {
    /// The notices that the area draws.
    pub notices: Vec<Notice>,
    /// The theme of the window.
    pub theme: Theme,
}

impl NotificationArea {
    /// The column of the notification area.
    pub fn element(&self) -> Div {
        self.rows_element(None)
    }

    /// The column of the notification area with one click hook for each row
    /// (R-180, D-171).
    pub fn element_with(&self, cx: &mut Context<Root>) -> Div {
        self.rows_element(Some(cx))
    }

    /// Draw the rows with or without a root click hook (R-180).
    fn rows_element(&self, mut cx: Option<&mut Context<Root>>) -> Div {
        let mut column = div().flex().flex_col().gap(px(4.0)).px(px(8.0)).py(px(6.0));
        for (index, (notice, row)) in self.notices.iter().zip(rows(&self.notices)).enumerate() {
            let colour = row_colour(&self.theme, notice.kind);
            let row = div().text_size(px(12.0)).text_color(colour).child(row);
            if let Some(context) = cx.as_mut() {
                let context: &mut Context<Root> = context;
                column = column.child(
                    row.id(("notice-row", index))
                        .on_click(context.listener(move |root, _: &ClickEvent, _window, cx| {
                            cx.stop_propagation();
                            root.notifier.dismiss(index);
                            cx.notify();
                        }))
                        .test_support(),
                );
            } else {
                column = column.child(row);
            }
        }
        column
    }
}

impl Render for NotificationArea {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        self.element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::colour::hex;

    fn notice(kind: NoticeKind, text: &str, action: Option<&str>) -> Notice {
        Notice {
            kind,
            text: text.to_string(),
            action: action.map(str::to_string),
        }
    }

    #[test]
    fn the_three_kinds_and_the_action_join_one_row() {
        let notices = [
            notice(NoticeKind::Info, "the copy starts", None),
            notice(NoticeKind::Error, "the copy stops", Some("Retry")),
            notice(NoticeKind::Task, "the copy ends", Some("Open log")),
        ];
        assert_eq!(
            rows(&notices),
            [
                "info: the copy starts",
                "error: the copy stops [Retry]",
                "task: the copy ends [Open log]",
            ]
        );
    }

    #[test]
    fn an_empty_list_gives_no_row() {
        assert!(rows(&[]).is_empty());
        let area = NotificationArea {
            notices: Vec::new(),
            theme: Theme::default(),
        };
        assert!(rows(&area.notices).is_empty());
    }

    #[test]
    fn a_missing_theme_gives_the_shared_fallback_pair() {
        let theme = Theme::default();
        let fallback = hex("#e8e6e3");
        assert_eq!(
            row_colour(&theme, NoticeKind::Error),
            fallback,
            "an error row takes the shared fallback text"
        );
        assert_eq!(
            row_colour(&theme, NoticeKind::Info),
            fallback,
            "an info row takes the shared fallback text"
        );
        assert_eq!(
            row_colour(&theme, NoticeKind::Task),
            fallback,
            "a task row takes the shared fallback text"
        );
    }
}
