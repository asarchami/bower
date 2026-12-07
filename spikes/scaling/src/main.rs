//! The DR-2 spike: one gpui window at the compositor scale factor.
//!
//! It prints the scale, the window size, and the row size, then draws text
//! rows at 13 px with a 1 px divider. A screenshot shows whether a glyph
//! clips at the current scale.

use gpui_kit::*;

struct Spike {
    frames: u32,
}

impl Render for Spike {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let scale = window.scale_factor();
        let size = window.viewport_size();
        self.frames += 1;
        if self.frames <= 8 {
            println!("frame={} scale={scale} viewport={size:?}", self.frames);
        }
        let row = |text: &'static str| {
            div()
                .h(px(22.0))
                .text_size(px(13.0))
                .child(text)
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .p(px(8.0))
            .gap(px(2.0))
            .bg(rgb(0x001b1b1f))
            .text_color(rgb(0x00e6e6e6))
            .child(
                div()
                    .text_size(px(13.0))
                    .child(format!("scale={scale} viewport={size:?}")),
            )
            .child(row("row 1: abcdefghijklmnopqrstuvwxyz 0123456789"))
            .child(row("row 2: ABCDEFGHIJKLMNOPQRSTUVWXYZ |@#%&*()[]{}"))
            .child(row("row 3: the quick brown fox jumps over the lazy dog"))
            .child(div().h(px(1.0)).w_full().bg(rgb(0x008a8a8a)))
            .child(row("row 4: after a 1 px divider, 13 px text, 22 px row"))
    }
}

fn main() {
    gpui_kit::application().run(|cx| {
        gpui_kit::init(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(120.0), px(120.0)),
                size: size(px(720.0), px(260.0)),
            })),
            titlebar: Some(TitlebarOptions {
                title: Some("bower scaling spike".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |_, cx| cx.new(|_| Spike { frames: 0 }))
            .expect("failed to open the window");
    });
}
