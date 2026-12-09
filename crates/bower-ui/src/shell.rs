//! The window shell: sidebar, main pane, and preview (R-1, R-71).

use bower_config::Theme;

use crate::colour::hex;
// An explicit list, because the prelude glob also brings gpui's `test` name,
// and that name shadows the `#[test]` attribute of this file.
use crate::gpui_prelude::{
    Context, Div, IntoElement, ParentElement, Render, Rgba, Styled, Window, div, px, relative,
};
use crate::preview::PreviewView;

/// The three regions of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionId {
    Sidebar,
    Main,
    Preview,
}

impl RegionId {
    /// The screen reader name of the region (design section 14).
    pub fn label(self) -> &'static str {
        match self {
            RegionId::Sidebar => "Sidebar",
            RegionId::Main => "Files pane",
            RegionId::Preview => "Preview",
        }
    }
}

/// One visible region and its share of the width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region {
    pub id: RegionId,
    pub share: f32,
}

/// The width shares of the three regions (R-1, R-9).
#[derive(Clone, Debug, PartialEq)]
pub struct ShellLayout {
    sidebar: f32,
    main: f32,
    preview: f32,
    pub sidebar_open: bool,
    pub preview_open: bool,
}

impl ShellLayout {
    /// Read the three shares of the config.
    pub fn new(ratio: [f32; 3]) -> Self {
        Self {
            sidebar: ratio[0],
            main: ratio[1],
            preview: ratio[2],
            sidebar_open: true,
            preview_open: true,
        }
    }

    /// The visible regions, left to right.
    pub fn regions(&self) -> Vec<Region> {
        let mut rows = Vec::with_capacity(3);
        if self.sidebar_open {
            rows.push(Region {
                id: RegionId::Sidebar,
                share: self.sidebar,
            });
        }
        rows.push(Region {
            id: RegionId::Main,
            share: self.main,
        });
        if self.preview_open {
            rows.push(Region {
                id: RegionId::Preview,
                share: self.preview,
            });
        }
        rows
    }

    /// The visible share of one region, as a fraction of the used width.
    pub fn fraction(&self, id: RegionId) -> f32 {
        let rows = self.regions();
        let total: f32 = rows.iter().map(|row| row.share).sum();
        if total <= 0.0 {
            return 0.0;
        }
        rows.iter()
            .find(|row| row.id == id)
            .map(|row| row.share / total)
            .unwrap_or(0.0)
    }

    /// Collapse or restore the sidebar (R-9).
    pub fn toggle_sidebar(&mut self) -> bool {
        self.sidebar_open = !self.sidebar_open;
        self.sidebar_open
    }

    /// Collapse or restore the preview (R-9).
    pub fn toggle_preview(&mut self) -> bool {
        self.preview_open = !self.preview_open;
        self.preview_open
    }
}

/// The window shell view.
pub struct Shell {
    pub layout: ShellLayout,
    pub theme: Theme,
    /// The preview panel of the right region (design section 8).
    pub preview: PreviewView,
}

impl Shell {
    pub fn new(layout: ShellLayout, theme: Theme) -> Self {
        Self {
            layout,
            preview: PreviewView::new(theme.clone()),
            theme,
        }
    }

    /// Collapse or restore the preview region (R-9).
    ///
    /// One call keeps the region list and the panel in step.
    pub fn toggle_preview(&mut self) -> bool {
        let open = self.layout.toggle_preview();
        self.preview.state.collapsed = !open;
        open
    }

    fn colour(&self, group: &str, name: &str, fallback: &str) -> Rgba {
        let value = self.theme.color(group, name).unwrap_or(fallback);
        hex(value)
    }
}

fn region_box(region: Region, background: Rgba, border: Rgba, body: Div) -> impl IntoElement {
    let width = (region.share * 100.0).max(1.0);
    div()
        .flex()
        .flex_col()
        .h_full()
        .w(relative(width / 100.0))
        .bg(background)
        .border_l_1()
        .border_color(border)
        .child(body)
}

impl Render for Shell {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let background = self.colour("region", "pane_bg", "#1b1b1f");
        let border = self.colour("region", "border", "#8a8a8a");
        let mut row = div().flex().flex_row().size_full().bg(background);
        for region in self.layout.regions() {
            let body = if region.id == RegionId::Preview {
                self.preview.element()
            } else {
                div()
                    .px(px(8.0))
                    .py(px(4.0))
                    .text_size(px(12.0))
                    .child(region.id.label())
            };
            row = row.child(region_box(region, background, border, body));
        }
        row
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> ShellLayout {
        ShellLayout::new([0.18, 0.62, 0.20])
    }

    #[test]
    fn three_regions_hold_the_config_shares() {
        let layout = layout();
        let regions = layout.regions();
        assert_eq!(regions.len(), 3);
        assert_eq!(regions[0].id, RegionId::Sidebar);
        assert_eq!(regions[1].id, RegionId::Main);
        assert_eq!(regions[2].id, RegionId::Preview);
        assert!((layout.fraction(RegionId::Main) - 0.62).abs() < 0.001);
    }

    #[test]
    fn a_collapsed_region_gives_its_width_to_the_main_pane() {
        let mut layout = layout();
        assert!(!layout.toggle_sidebar());
        let regions = layout.regions();
        assert_eq!(regions.len(), 2);
        assert!((layout.fraction(RegionId::Main) - 0.62 / 0.82).abs() < 0.001);
        assert!(!layout.toggle_preview());
        assert_eq!(layout.regions().len(), 1);
        assert!((layout.fraction(RegionId::Main) - 1.0).abs() < 0.001);
        assert!(layout.toggle_sidebar());
        assert_eq!(layout.regions().len(), 2);
    }
}
