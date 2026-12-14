//! A window with the two regions and the status row, for a manual look
//! (W2-T5).

use std::path::Path;

use bower_config::{Theme, defaults};
use bower_ui::gpui_prelude::{
    AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions, application, init,
    open_window, point, px, size,
};
use bower_ui::shell::{Shell, ShellLayout};

fn main() {
    let theme = Theme::from_text(Path::new("theme.toml"), defaults::THEME_TEXT)
        .unwrap_or_else(|_| Theme::default());
    let layout = ShellLayout::new(&[0.18, 0.82]);
    application().run(|cx| {
        init(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(200.0), px(200.0)),
                size: size(px(900.0), px(380.0)),
            })),
            titlebar: Some(TitlebarOptions {
                title: Some("bower shell".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        open_window(options, cx, move |_, cx| {
            cx.new(|_| Shell::new(layout.clone(), theme.clone()))
        })
        .expect("the window opens");
    });
}
