//! The window shell: sidebar, main pane, and status row (R-1, R-71, R-135).

use bower_config::Theme;

// An explicit list, because the prelude glob also brings gpui's `test` name,
// and that name shadows the `#[test]` attribute of this file.
use crate::gpui_prelude::{
    Context, Div, FontWeight, IntoElement, ParentElement, Render, Styled, Window, div, px, relative,
};
use crate::layout_metrics::LayoutMetrics;
use crate::status::StatusView;
use crate::surface::{ResolvedSection, SectionId, resolve_section};

/// The height of the status row, in logical pixels (R-135).
///
/// The row holds one text line.
pub const STATUS_HEIGHT: f32 = 22.0;

/// The default share of the sidebar (R-1).
const DEFAULT_SIDEBAR_SHARE: f32 = 0.18;

/// The default share of the main pane (R-1).
const DEFAULT_MAIN_SHARE: f32 = 0.82;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// The regions of the window.
///
/// `Status` is the fixed bottom row. It holds no width share, so `regions`
/// never answers it (R-135).
pub enum RegionId {
    /// The sidebar region (R-1).
    Sidebar,
    /// The main pane region (R-1).
    Main,
    /// The fixed status row (R-135).
    Status,
}

impl RegionId {
    /// The screen reader name of the region (design section 14).
    pub fn label(self) -> &'static str {
        match self {
            RegionId::Sidebar => "Sidebar",
            RegionId::Main => "Files pane",
            RegionId::Status => "Status bar",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
/// One visible region and its share of the width.
pub struct Region {
    /// The region of the window.
    pub id: RegionId,
    /// The width share of the region.
    pub share: f32,
}

#[derive(Clone, Debug, PartialEq)]
/// The width shares of the two regions (R-1, R-9).
pub struct ShellLayout {
    sidebar: f32,
    main: f32,
    /// True when the sidebar is open (R-9).
    pub sidebar_open: bool,
}

impl ShellLayout {
    /// Read the two shares of the config (R-1).
    ///
    /// A slice with fewer parts uses the default share for a missing part.
    /// A longer slice drops the extra parts.
    pub fn new(ratio: &[f32]) -> Self {
        Self {
            sidebar: ratio.first().copied().unwrap_or(DEFAULT_SIDEBAR_SHARE),
            main: ratio.get(1).copied().unwrap_or(DEFAULT_MAIN_SHARE),
            sidebar_open: true,
        }
    }

    /// The height of the status row (R-135).
    ///
    /// The row sits below the sidebar and the main pane, and it holds a fixed
    /// height.
    pub fn status_height(&self) -> f32 {
        STATUS_HEIGHT
    }

    /// The visible regions, left to right.
    pub fn regions(&self) -> Vec<Region> {
        let mut rows = Vec::with_capacity(2);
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
}

/// The window shell view.
pub struct Shell {
    /// The width shares of the window regions.
    pub layout: ShellLayout,
    /// The theme of the window.
    pub theme: Theme,
}

/// Apply the resolved body font size, family, and weight to one element
/// (D-258).
fn apply_font(element: Div, style: &ResolvedSection) -> Div {
    let mut element = element.text_size(px(style.font.size));
    if let Some(family) = &style.font.family {
        element = element.font_family(family.clone());
    }
    if let Some(weight) = style.font.weight {
        element = element.font_weight(FontWeight(weight));
    }
    element
}

impl Shell {
    /// Build the window shell from one layout and one theme.
    pub fn new(layout: ShellLayout, theme: Theme) -> Self {
        Self { layout, theme }
    }

    fn region_box(&self, region: Region, window: &ResolvedSection, body: Div) -> Div {
        let width = (region.share * 100.0).max(1.0);
        div()
            .flex()
            .flex_col()
            .h_full()
            .w(relative(width / 100.0))
            .bg(window.bg)
            .border_l(window.border.width)
            .border_color(window.border.color)
            .rounded(window.radius)
            .child(body)
    }

    /// The height of the status row from the resolved `status` section
    /// (R-135).
    fn status_height(&self) -> f32 {
        let style = resolve_section(&self.theme, SectionId::MainStatus);
        LayoutMetrics::for_text_size(style.font.size)
            .status()
            .height
            .as_f32()
    }
}

impl Render for Shell {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let window = resolve_section(&self.theme, SectionId::Window);
        let metrics = LayoutMetrics::for_text_size(window.font.size);
        let role = metrics.window();
        let row = div()
            .flex()
            .flex_row()
            .flex_1()
            .w_full()
            .bg(window.bg)
            .text_color(window.fg);
        let mut row = apply_font(row, &window);
        for region in self.layout.regions() {
            let body = div()
                .px(role.padding_x)
                .py(role.padding_y)
                .text_color(window.fg)
                .child(region.id.label());
            let body = apply_font(body, &window);
            row = row.child(self.region_box(region, &window, body));
        }
        // The status row is the bottom row of the window (R-135, D-110).
        let status = StatusView::empty().element(&self.theme, self.status_height());
        let root = div()
            .flex()
            .flex_col()
            .size_full()
            .bg(window.bg)
            .opacity(window.opacity)
            .shadow(window.shadow.boxes.clone())
            .text_color(window.fg);
        apply_font(root, &window).child(row).child(status)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn layout() -> ShellLayout {
        ShellLayout::new(&[0.18, 0.82])
    }

    fn theme_with(text: &str) -> Theme {
        Theme::from_text(Path::new("/tmp/theme-shell.toml"), text).expect("the theme text parses")
    }

    #[test]
    fn two_width_regions_hold_the_config_shares() {
        let layout = layout();
        let regions = layout.regions();
        assert_eq!(regions.len(), 2);
        assert_eq!(regions[0].id, RegionId::Sidebar);
        assert_eq!(regions[1].id, RegionId::Main);
        assert!((layout.fraction(RegionId::Main) - 0.82).abs() < 0.001);
    }

    #[test]
    fn the_status_row_is_one_fixed_line_with_no_width_share() {
        let layout = layout();
        assert!(
            layout
                .regions()
                .iter()
                .all(|row| row.id != RegionId::Status)
        );
        assert_eq!(layout.fraction(RegionId::Status), 0.0);
        assert_eq!(layout.status_height(), STATUS_HEIGHT);
        assert_eq!(RegionId::Status.label(), "Status bar");
    }

    #[test]
    fn a_missing_ratio_part_uses_the_default_share() {
        let empty = ShellLayout::new(&[]);
        let regions = empty.regions();
        assert!((regions[0].share - 0.18).abs() < 0.001);
        assert!((regions[1].share - 0.82).abs() < 0.001);
        let one = ShellLayout::new(&[0.25]);
        let regions = one.regions();
        assert!((regions[0].share - 0.25).abs() < 0.001);
        assert!((regions[1].share - 0.82).abs() < 0.001);
    }

    #[test]
    fn a_three_part_ratio_drops_the_last_part() {
        let layout = ShellLayout::new(&[0.18, 0.62, 0.20]);
        let regions = layout.regions();
        assert!((regions[1].share - 0.62).abs() < 0.001);
    }

    #[test]
    fn a_theme_border_width_of_three_gives_a_three_px_region_border() {
        let mut theme = Theme::default();
        theme.metrics.border_width = Some(3.0);
        let shell = Shell::new(layout(), theme);
        let window = resolve_section(&shell.theme, SectionId::Window);
        let region = shell.layout.regions()[0];
        let mut boxed = shell.region_box(region, &window, div());
        let left = boxed
            .style()
            .border_widths
            .left
            .map(|length| length.to_pixels(px(16.0)));
        assert_eq!(left, Some(px(3.0)));
    }

    #[test]
    fn the_default_shell_uses_the_window_section_look() {
        let theme = Theme::default();
        let shell = Shell::new(layout(), theme.clone());
        let window = resolve_section(&theme, SectionId::Window);
        let role = LayoutMetrics::for_text_size(window.font.size).window();
        assert_eq!(window.bg, crate::colour::hex("#14161a"));
        assert_eq!(window.fg, crate::colour::hex("#e8e6e3"));
        assert_eq!(window.border.color, crate::colour::hex("#343a42"));
        assert_eq!(window.border.width, px(1.0));
        assert_eq!(role.padding_x, px(8.0));
        assert_eq!(role.padding_y, px(4.0));
        assert_eq!(window.font.size, 13.0);
        assert_eq!(window.radius, px(0.0));
        assert!(window.shadow.boxes.is_empty());
        assert_eq!(shell.status_height(), STATUS_HEIGHT);

        let region = shell.layout.regions()[0];
        let mut boxed = shell.region_box(region, &window, div());
        let style = boxed.style();
        assert_eq!(style.background, Some(window.bg.into()));
        assert_eq!(style.border_widths.left, Some(px(1.0).into()));
        assert_eq!(style.border_color, Some(window.border.color.into()));
        assert_eq!(style.corner_radii.top_left, Some(px(0.0).into()));
    }

    #[test]
    fn a_window_section_override_reaches_the_shell_frame() {
        let theme = theme_with(
            "[window]\n\
             bg = \"#102030\"\n\
             fg = \"#f0f1f2\"\n\
             border_color = \"#405060\"\n\
             border_width = 3.0\n\
             radius = 4.0\n\
             font_size = 15.0\n",
        );
        let shell = Shell::new(layout(), theme);
        let window = resolve_section(&shell.theme, SectionId::Window);
        let role = LayoutMetrics::for_text_size(window.font.size).window();
        assert_eq!(window.bg, crate::colour::hex("#102030"));
        assert_eq!(window.fg, crate::colour::hex("#f0f1f2"));
        assert_eq!(window.border.width, px(3.0));
        assert_eq!(window.border.color, crate::colour::hex("#405060"));
        assert_eq!(role.padding_x, px(8.0));
        assert_eq!(role.padding_y, px(4.0));
        assert_eq!(window.font.size, 15.0);
        assert_eq!(window.radius, px(4.0));

        let region = shell.layout.regions()[0];
        let mut boxed = shell.region_box(region, &window, div());
        let style = boxed.style();
        assert_eq!(style.background, Some(window.bg.into()));
        assert_eq!(style.border_widths.left, Some(px(3.0).into()));
        assert_eq!(style.border_color, Some(window.border.color.into()));
        assert_eq!(style.corner_radii.top_left, Some(px(4.0).into()));
        assert_eq!(shell.status_height(), STATUS_HEIGHT);
    }

    #[test]
    fn the_metrics_shadow_reaches_the_window_section() {
        let theme =
            theme_with("[metrics.shadow]\ncolor = \"#11223380\"\noffset_y = 2.0\nblur = 4.0\n");
        let window = resolve_section(&theme, SectionId::Window);
        assert_eq!(window.shadow.boxes.len(), 1);
        assert_eq!(window.shadow.boxes[0].blur_radius, px(4.0));
    }

    #[test]
    fn a_collapsed_region_gives_its_width_to_the_main_pane() {
        let mut layout = layout();
        assert!(!layout.toggle_sidebar());
        let regions = layout.regions();
        assert_eq!(regions.len(), 1);
        assert!((layout.fraction(RegionId::Main) - 1.0).abs() < 0.001);
        assert!(layout.toggle_sidebar());
        assert_eq!(layout.regions().len(), 2);
    }
}
