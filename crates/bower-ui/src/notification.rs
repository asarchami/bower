//! The notification area: one row for each notice (R-41, design section 13).
//!
//! A row reads `<kind>: <text>`. A notice with an action adds ` [<action>]`.
//! The area draws an error row in the rejected colour and every other row in
//! the muted colour.
//!
//! The panel in `root/render.rs` applies the notices chrome and the 16/12
//! padding. This view applies the resolved row colours, font, and gap.

use bower_config::Theme;
use bower_core::{Notice, NoticeKind};

// An explicit list, because the prelude glob also brings gpui's `test` name.
use crate::gpui_prelude::{
    ClickEvent, Context, Div, FontWeight, InteractiveElement, IntoElement, ParentElement, Pixels,
    Render, Rgba, StatefulInteractiveElement, Styled, TestSupportExt, Window, base::SelectableText,
    div, px,
};
use crate::layout_metrics::LayoutMetrics;
use crate::root::Root;
use crate::surface::{ResolvedFont, ResolvedSection, ResolvedSurface, SectionId, resolve_section};

/// The row style of one notification section.
///
/// This trait bridges the old flat surface for the W5 caller.
pub trait NoticeStyle {
    /// The foreground colour.
    fn fg(&self) -> Rgba;
    /// The muted foreground colour.
    fn muted(&self) -> Rgba;
    /// The danger colour.
    fn danger(&self) -> Rgba;
    /// The body font.
    fn font(&self) -> &ResolvedFont;
    /// The gap between row containers.
    fn gap(&self) -> Pixels;
}

impl NoticeStyle for ResolvedSection {
    fn fg(&self) -> Rgba {
        self.fg
    }

    fn muted(&self) -> Rgba {
        self.muted
    }

    fn danger(&self) -> Rgba {
        self.danger
    }

    fn font(&self) -> &ResolvedFont {
        &self.font
    }

    fn gap(&self) -> Pixels {
        LayoutMetrics::for_text_size(self.font.size).notices().gap
    }
}

impl NoticeStyle for ResolvedSurface {
    fn fg(&self) -> Rgba {
        self.fg
    }

    fn muted(&self) -> Rgba {
        self.muted_fg
    }

    fn danger(&self) -> Rgba {
        self.rejected
    }

    fn font(&self) -> &ResolvedFont {
        &self.font
    }

    fn gap(&self) -> Pixels {
        self.shape.gap
    }
}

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
fn row_colour<S: NoticeStyle + ?Sized>(style: &S, kind: NoticeKind) -> Rgba {
    match kind {
        NoticeKind::Error => style.danger(),
        _ => style.muted(),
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

    /// The column of the notification area from the panel's resolved style
    /// (N-53).
    pub fn element_with_style<S: NoticeStyle + ?Sized>(
        &self,
        cx: &mut Context<Root>,
        style: &S,
    ) -> Div {
        self.rows_element_with(Some(cx), style)
    }

    /// Draw the rows with or without a root click hook (R-180).
    fn rows_element(&self, cx: Option<&mut Context<Root>>) -> Div {
        let style = resolve_section(&self.theme, SectionId::OverlayNotice);
        self.rows_element_with(cx, &style)
    }

    /// Draw the rows from one resolved style (N-53).
    fn rows_element_with<S: NoticeStyle + ?Sized>(
        &self,
        mut cx: Option<&mut Context<Root>>,
        style: &S,
    ) -> Div {
        let mut column = div()
            .flex()
            .flex_col()
            .gap(style.gap())
            .text_size(px(style.font().size))
            .text_color(style.fg());
        if let Some(family) = &style.font().family {
            column = column.font_family(family.clone());
        }
        if let Some(weight) = style.font().weight {
            column = column.font_weight(FontWeight(weight));
        }
        for (index, (notice, row)) in self.notices.iter().zip(rows(&self.notices)).enumerate() {
            let colour = row_colour(style, notice.kind);
            let row = div()
                .text_color(colour)
                .child(SelectableText::new(("notice-text", index), row));
            if let Some(context) = cx.as_mut() {
                let context: &mut Context<Root> = context;
                column = column.child(
                    row.id(("notice-row", index))
                        .on_click(
                            context.listener(move |root, event: &ClickEvent, _window, cx| {
                                cx.stop_propagation();
                                if click_is_drag(event) {
                                    return;
                                }
                                root.notifier.dismiss(index);
                                cx.notify();
                            }),
                        )
                        .test_support(),
                );
            } else {
                column = column.child(row);
            }
        }
        column
    }
}

/// True when one click moved far enough to select text instead of dismissing
/// the notice row (R-16).
fn click_is_drag(event: &ClickEvent) -> bool {
    match event {
        ClickEvent::Mouse(click) => {
            let dx = (click.up.position.x - click.down.position.x).as_f32().abs();
            let dy = (click.up.position.y - click.down.position.y).as_f32().abs();
            dx > 2.0 || dy > 2.0
        }
        ClickEvent::Keyboard(_) | ClickEvent::Touch(_) => false,
    }
}

impl Render for NotificationArea {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        self.element()
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::colour::hex;
    use crate::gpui_prelude::{MouseClickEvent, MouseDownEvent, MouseUpEvent, Styled, point, px};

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
    fn the_default_notice_rows_use_the_danger_and_muted_colours() {
        let theme = Theme::default();
        let style = resolve_section(&theme, SectionId::OverlayNotice);
        assert_eq!(
            row_colour(&style, NoticeKind::Error),
            style.danger,
            "an error row takes the danger colour"
        );
        assert_eq!(
            row_colour(&style, NoticeKind::Info),
            style.muted,
            "an info row takes the muted colour"
        );
        assert_eq!(
            row_colour(&style, NoticeKind::Task),
            style.muted,
            "a task row takes the muted colour"
        );
    }

    #[test]
    fn the_notice_area_draws_the_default_notices_style() {
        let theme = Theme::default();
        let area = NotificationArea {
            notices: vec![notice(NoticeKind::Info, "the copy starts", None)],
            theme,
        };
        let style = resolve_section(&area.theme, SectionId::OverlayNotice);
        let mut element = area.element();
        let drawn = element.style();
        assert_eq!(drawn.gap.width, Some(px(4.0).into()));
        assert_eq!(drawn.text.font_size, Some(px(13.0).into()));
        assert_eq!(drawn.text.color, Some(style.fg.into()));
        assert_eq!(drawn.text.font_family, Some("monospace".into()));
        assert_eq!(drawn.text.font_weight, Some(FontWeight(400.0)));
        assert_eq!(
            drawn.padding.left, None,
            "the panel supplies the 16/12 padding once"
        );
        assert_eq!(
            drawn.padding.top, None,
            "the panel supplies the 16/12 padding once"
        );
        assert_eq!(row_colour(&style, NoticeKind::Error), style.danger);
        assert_eq!(row_colour(&style, NoticeKind::Info), style.muted);
        assert_eq!(row_colour(&style, NoticeKind::Task), style.muted);
    }

    #[test]
    fn a_notices_section_override_reaches_the_rows_and_column() {
        let theme = Theme::from_text(
            Path::new("/tmp/theme-notices.toml"),
            "[overlay.notice]\n\
             danger = \"#ff0000\"\n\
             muted = \"#00ff00\"\n\
             fg = \"#0000ff\"\n\
             font_family = \"monospace\"\n\
             font_size = 15.0\n\
             font_weight = 600.0\n",
        )
        .unwrap_or_else(|error| panic!("the notices theme parses: {error}"));
        let area = NotificationArea {
            notices: vec![notice(NoticeKind::Error, "the copy stops", Some("Retry"))],
            theme,
        };
        let style = resolve_section(&area.theme, SectionId::OverlayNotice);
        let mut element = area.element();
        let drawn = element.style();
        assert_eq!(row_colour(&style, NoticeKind::Error), hex("#ff0000"));
        assert_eq!(row_colour(&style, NoticeKind::Info), hex("#00ff00"));
        assert_eq!(drawn.gap.width, Some(px(4.0).into()));
        assert_eq!(drawn.text.font_size, Some(px(15.0).into()));
        assert_eq!(drawn.text.font_family, Some("monospace".into()));
        assert_eq!(drawn.text.font_weight, Some(FontWeight(600.0)));
        assert_eq!(drawn.text.color, Some(hex("#0000ff").into()));
    }

    #[test]
    fn the_rows_can_draw_from_one_passed_style() {
        let area = NotificationArea {
            notices: vec![notice(NoticeKind::Info, "the copy starts", None)],
            theme: Theme::default(),
        };
        let theme = Theme::from_text(
            Path::new("/tmp/theme-notices-passed.toml"),
            "[overlay.notice]\n\
             fg = \"#123456\"\n\
             font_size = 17.0\n",
        )
        .unwrap_or_else(|error| panic!("the passed notices theme parses: {error}"));
        let style = resolve_section(&theme, SectionId::OverlayNotice);
        let mut element = area.rows_element_with(None, &style);
        let drawn = element.style();
        assert_eq!(drawn.text.color, Some(hex("#123456").into()));
        assert_eq!(drawn.text.font_size, Some(px(17.0).into()));
    }
    #[test]
    fn a_dragged_mouse_click_keeps_the_notice_for_copy() {
        let down = MouseDownEvent {
            position: point(px(4.0), px(8.0)),
            ..Default::default()
        };
        let up = MouseUpEvent {
            position: point(px(40.0), px(8.0)),
            ..Default::default()
        };
        let drag = ClickEvent::Mouse(MouseClickEvent {
            down: down.clone(),
            up,
        });
        assert!(click_is_drag(&drag));
        let up = MouseUpEvent {
            position: point(px(5.0), px(8.0)),
            ..Default::default()
        };
        let click = ClickEvent::Mouse(MouseClickEvent { down, up });
        assert!(!click_is_drag(&click));
    }
}
