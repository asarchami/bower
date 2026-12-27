//! The built-in styles and the resolver of one named surface (D-254, D-255,
//! D-261, A-129).
//!
//! One built-in style covers each known surface. A missing surface override
//! or key keeps the built-in value, so an old theme file keeps the current
//! look (R-259, AG-44).

use std::collections::BTreeMap;

use bower_config::Theme;
use bower_config::theme::{ShadowTokens, SurfaceShadow, SurfaceStyle};

use crate::colour::{self, token};
use crate::gpui_prelude::{BoxShadow, Pixels, Rgba, px};

/// The concrete style of one named surface (R-251 to R-263).
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedSurface {
    /// The background colour.
    pub bg: Rgba,
    /// The foreground colour.
    pub fg: Rgba,
    /// The muted foreground colour.
    pub muted_fg: Rgba,
    /// The accent colour.
    pub accent: Rgba,
    /// The rejected colour.
    pub rejected: Rgba,
    /// The hidden foreground colour.
    pub hidden_fg: Rgba,
    /// The hover background colour.
    pub hover_bg: Rgba,
    /// The active background colour.
    pub active_bg: Rgba,
    /// The marked background colour.
    pub marked_bg: Rgba,
    /// The surface opacity.
    pub opacity: f32,
    /// The icon colours by icon class.
    pub icon: BTreeMap<String, Rgba>,
    /// The body font.
    pub font: ResolvedFont,
    /// The heading style.
    pub heading: ResolvedHeading,
    /// The border style.
    pub border: ResolvedBorder,
    /// The corner radius.
    pub radius: Pixels,
    /// The shape and spacing values.
    pub shape: ResolvedShape,
    /// The caret style.
    pub caret: ResolvedCaret,
    /// The separator style.
    pub separator: ResolvedSeparator,
    /// The panel shadow.
    pub shadow: ResolvedShadow,
}

/// The resolved body font of one surface.
///
/// The family and weight stay `None` until a surface table sets them (D-258).
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedFont {
    /// The font family name.
    pub family: Option<String>,
    /// The font size.
    pub size: f32,
    /// The font weight.
    pub weight: Option<f32>,
}

/// The resolved heading style of one surface.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedHeading {
    /// The heading font size.
    pub size: f32,
    /// The heading colour.
    pub color: Rgba,
    /// The top margin.
    pub margin_top: Pixels,
    /// The top padding.
    pub padding_top: Pixels,
    /// The heading border colour.
    pub border_color: Rgba,
    /// The heading border width.
    pub border_width: Pixels,
}

/// The resolved border style of one surface.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedBorder {
    /// The normal border colour.
    pub color: Rgba,
    /// The normal border width.
    pub width: Pixels,
    /// The focus and active marker colour.
    pub focus_color: Rgba,
    /// The focus and active marker width.
    pub focus_width: Pixels,
}

/// The resolved shape and spacing of one surface.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedShape {
    /// The horizontal container padding.
    pub padding_x: Pixels,
    /// The vertical container padding.
    pub padding_y: Pixels,
    /// The horizontal row padding.
    pub item_padding_x: Pixels,
    /// The vertical row padding.
    pub item_padding_y: Pixels,
    /// The horizontal control padding.
    pub control_padding_x: Pixels,
    /// The vertical control padding.
    pub control_padding_y: Pixels,
    /// The horizontal option padding.
    pub option_padding_x: Pixels,
    /// The vertical option padding.
    pub option_padding_y: Pixels,
    /// The horizontal button padding.
    pub button_padding_x: Pixels,
    /// The vertical button padding.
    pub button_padding_y: Pixels,
    /// The gap between containers.
    pub gap: Pixels,
    /// The gap between rows.
    pub item_gap: Pixels,
    /// The gap between controls.
    pub control_gap: Pixels,
    /// The gap between options.
    pub option_gap: Pixels,
    /// The horizontal margin.
    pub margin_x: Pixels,
    /// The vertical margin.
    pub margin_y: Pixels,
    /// The top margin.
    pub margin_top: Pixels,
    /// The container height.
    pub height: Pixels,
    /// The minimum width.
    pub min_width: Pixels,
    /// The minimum height.
    pub min_height: Pixels,
    /// The row height.
    pub row_height: Pixels,
    /// The width of one icon tile.
    pub tile_width: Pixels,
    /// The glyph size of one icon tile.
    pub tile_icon_size: f32,
    /// The height of one icon tile.
    pub tile_height: Pixels,
    /// The width of the Details size column.
    pub details_size_width: Pixels,
    /// The width of the Details change-time column.
    pub details_modified_width: Pixels,
    /// The width of the Details permissions column.
    pub details_permissions_width: Pixels,
    /// The width of the Details owner column.
    pub details_owner_width: Pixels,
    /// The width of the Details group column.
    pub details_group_width: Pixels,
    /// The width of the Details type column.
    pub details_type_width: Pixels,
    /// The width of one Miller column.
    pub miller_column_width: Pixels,
    /// The icon width.
    pub icon_width: Pixels,
    /// The icon glyph size.
    pub icon_size: f32,
    /// The edge size of a pane header toolbar button.
    pub toolbar_button_size: Pixels,
    /// The edge size of the tab bar add button.
    pub add_button_size: Pixels,
    /// The width of the properties label column.
    pub label_column_width: Pixels,
    /// The diameter of a status indicator.
    pub indicator_size: Pixels,
    /// The gap before a status indicator.
    pub indicator_gap: Pixels,
    /// The gap between a hovered row and its tooltip.
    pub tooltip_gap: Pixels,
    /// The key width.
    pub key_width: Pixels,
    /// The width share between 0 and 1.
    pub width_share: f32,
}

/// The resolved caret style of one surface.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedCaret {
    /// The caret colour.
    pub color: Rgba,
    /// The caret width.
    pub width: Pixels,
    /// The caret height.
    pub height: Pixels,
}

/// The resolved separator style of one surface.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedSeparator {
    /// The separator colour.
    pub color: Rgba,
    /// The separator height.
    pub height: Pixels,
    /// The horizontal separator margin.
    pub margin_x: Pixels,
    /// The vertical separator margin.
    pub margin_y: Pixels,
}

/// The resolved shadow of one surface.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedShadow {
    /// The box shadows to draw, empty when no shadow draws.
    pub boxes: Vec<BoxShadow>,
}

/// Resolve one surface style from the theme and the built-in table.
///
/// The resolver reads the surface map one time. Each `Some` override replaces
/// the built-in value, and a missing key keeps the built-in value (D-255,
/// N-53). A surface shadow field merges over `[shadow]` (D-256, R-260).
pub fn resolve(theme: &Theme, name: &str) -> ResolvedSurface {
    let over: Option<&SurfaceStyle> = theme.surface.get(name);
    let mut style = builtin(theme, name);
    if let Some(over) = over {
        apply_overrides(theme, &mut style, over);
    }
    if name == "sidebar" {
        if let Some(colour) = style.icon.get_mut("sidebar")
            && !over.is_some_and(|over| over.icon.contains_key("sidebar"))
        {
            *colour = style.muted_fg;
        }
    } else {
        style.shape.icon_size = style.font.size;
    }
    let has_shadow_field = over.is_some_and(shadow_override_set);
    style.shadow = if draws_shadow(name) || has_shadow_field {
        merged_shadow(theme, over.map(|style| &style.shadow))
    } else {
        ResolvedShadow { boxes: Vec::new() }
    };
    style
}

/// True when a surface is a floating panel that draws the global shadow.
fn draws_shadow(name: &str) -> bool {
    matches!(
        name,
        "notices"
            | "hint"
            | "palette"
            | "favorite_files"
            | "tasks"
            | "history"
            | "properties"
            | "checksum"
            | "menu"
            | "input"
            | "search_bar"
            | "search_modal"
    )
}

/// True when a surface table sets at least one shadow field.
fn shadow_override_set(style: &SurfaceStyle) -> bool {
    style.shadow.color.is_some()
        || style.shadow.offset_x.is_some()
        || style.shadow.offset_y.is_some()
        || style.shadow.blur.is_some()
        || style.shadow.spread.is_some()
}

/// Build the built-in style of one surface from the shared tokens and the
/// current view constants.
fn builtin(theme: &Theme, name: &str) -> ResolvedSurface {
    let mut style = base_surface(theme);
    match name {
        "window" => {
            style.shape.padding_x = px(8.0);
            style.shape.padding_y = px(4.0);
        }
        "sidebar" => {
            style.bg = token(theme, "region", "sidebar_bg");
            style.shape = panel_shape();
            style.shape.item_gap = px(6.0);
            style.shape.icon_width = px(18.0);
            style.shape.icon_size = 15.0;
            style.shape.indicator_size = px(6.0);
            style.shape.indicator_gap = px(4.0);
            style.shape.tooltip_gap = px(4.0);
            style.icon.insert("sidebar".to_string(), style.muted_fg);
            style.radius = colour::radius(theme, "row");
        }
        "pane" => {
            style.font.size = theme.text.size;
            style.shape.row_height = px(theme.text.size + 9.0);
            style.shape.tile_width = px(96.0);
            style.shape.tile_icon_size = 32.0;
            style.shape.tile_height = px(88.0);
            style.shape.details_size_width = px(80.0);
            style.shape.details_modified_width = px(140.0);
            style.shape.details_permissions_width = px(100.0);
            style.shape.details_owner_width = px(90.0);
            style.shape.details_group_width = px(90.0);
            style.shape.details_type_width = px(80.0);
            style.shape.miller_column_width = px(240.0);
            style.shape.item_gap = px(6.0);
            style.shape.icon_width = px(14.0);
            style.radius = colour::radius(theme, "row");
        }
        "pane_empty" => {
            style.shape.padding_x = px(8.0);
            style.shape.padding_y = px(4.0);
        }
        "pane_header" => {
            style.fg = token(theme, "row", "meta");
            style.shape.padding_x = px(8.0);
            style.shape.padding_y = px(2.0);
            style.shape.item_padding_x = px(6.0);
            style.shape.item_padding_y = px(2.0);
            style.shape.item_gap = px(6.0);
            style.shape.gap = px(2.0);
            style.shape.toolbar_button_size = px(22.0);
        }
        "prompt" => {
            style.fg = token(theme, "palette", "accent");
            style.shape.height = px(20.0);
            style.shape.padding_x = px(8.0);
        }
        "tabbar" => {
            style.shape.padding_x = px(8.0);
            style.shape.padding_y = px(4.0);
            style.shape.gap = px(4.0);
            style.shape.item_padding_x = px(8.0);
            style.shape.item_padding_y = px(2.0);
            style.shape.add_button_size = px(22.0);
        }
        "status" => {
            style.bg = token(theme, "region", "status_bg");
            style.fg = token(theme, "row", "meta");
            style.font.size = theme.text.size;
            style.shape.height = px(crate::shell::STATUS_HEIGHT);
            style.shape.padding_x = px(8.0);
        }
        "notices" => {
            style.muted_fg = token(theme, "palette", "muted");
            style.shape = panel_shape();
            style.shape.padding_x = px(16.0);
            style.shape.padding_y = px(12.0);
            style.shape.gap = px(4.0);
            style.radius = colour::radius(theme, "panel");
        }
        "hint" => {
            style.shape = panel_shape();
            style.shape.width_share = 0.5;
            style.shape.item_gap = px(10.0);
            style.shape.key_width = px(60.0);
            style.radius = colour::radius(theme, "panel");
        }
        "palette" => {
            style.shape = panel_shape();
            style.shape.width_share = 0.55;
            style.shape.item_padding_x = px(6.0);
            style.shape.item_gap = px(8.0);
            style.radius = colour::radius(theme, "panel");
        }
        "favorite_files" => {
            style.shape = panel_shape();
            style.shape.width_share = 0.55;
            style.shape.item_padding_x = px(6.0);
            style.shape.item_gap = px(8.0);
            style.radius = colour::radius(theme, "panel");
        }
        "tasks" => {
            style.shape = panel_shape();
            style.shape.padding_x = px(16.0);
            style.shape.padding_y = px(12.0);
            style.shape.gap = px(4.0);
            style.shape.width_share = 0.30;
            style.shape.control_gap = px(8.0);
            style.radius = colour::radius(theme, "panel");
        }
        "history" | "checksum" => {
            style.shape = panel_shape();
            style.shape.width_share = 0.55;
            style.shape.item_padding_x = px(6.0);
            style.radius = colour::radius(theme, "panel");
        }
        "properties" => {
            style.shape = panel_shape();
            style.shape.width_share = 0.55;
            style.shape.item_padding_x = px(6.0);
            style.shape.label_column_width = px(110.0);
            style.radius = colour::radius(theme, "panel");
        }
        "menu" => {
            style.shape = panel_shape();
            style.shape.min_width = px(220.0);
            style.shape.item_padding_x = px(6.0);
            style.shape.item_padding_y = px(2.0);
            style.shape.item_gap = px(16.0);
            style.radius = colour::radius(theme, "panel");
            style.separator.color = token(theme, "region", "border");
            style.separator.height = px(theme.border.width);
            style.separator.margin_x = px(4.0);
            style.separator.margin_y = px(2.0);
        }
        "input" => {
            style.shape = panel_shape();
            style.shape.width_share = 0.45;
            style.shape.button_padding_x = px(12.0);
            style.shape.button_padding_y = px(4.0);
            style.shape.control_gap = px(12.0);
            style.radius = colour::radius(theme, "panel");
        }
        "input_field" | "search_field" => {
            style.bg = token(theme, "region", "sidebar_bg");
            style.border.color = token(theme, "palette", "accent");
            style.border.focus_color = token(theme, "palette", "accent");
            style.shape.min_height = px(22.0);
            style.shape.padding_x = px(8.0);
            style.shape.padding_y = px(4.0);
            style.caret.color = token(theme, "palette", "accent");
            style.caret.width = px(2.0);
            style.caret.height = px(16.0);
        }
        "search_bar" => {
            style.bg = token(theme, "palette", "bg");
            style.opacity = 0.92;
            style.shape = panel_shape();
            style.shape.width_share = 0.55;
            style.shape.button_padding_x = px(12.0);
            style.shape.button_padding_y = px(4.0);
            style.shape.control_gap = px(8.0);
            style.radius = colour::radius(theme, "panel");
        }
        "search_modal" => {
            style.shape = panel_shape();
            style.shape.width_share = 0.72;
            style.shape.item_padding_x = px(6.0);
            style.shape.item_padding_y = px(2.0);
            style.shape.item_gap = px(8.0);
            style.radius = colour::radius(theme, "panel");
        }
        "drag" => {}
        "picker_window" => {
            style.shape.padding_x = px(8.0);
            style.shape.padding_y = px(6.0);
            style.shape.gap = px(4.0);
        }
        "picker_path" => {
            style.bg = token(theme, "region", "sidebar_bg");
            style.border.color = token(theme, "row", "hover_bg");
            style.radius = colour::radius(theme, "control");
            style.shape.padding_x = px(10.0);
            style.shape.padding_y = px(4.0);
            style.shape.gap = px(4.0);
            style.shape.control_padding_x = px(6.0);
            style.shape.min_height = px(22.0);
        }
        "picker_places" => {
            style.bg = token(theme, "region", "sidebar_bg");
            style.radius = colour::radius(theme, "row");
            style.shape.width_share = 0.18;
            style.shape.min_width = px(120.0);
            style.shape.padding_x = px(8.0);
            style.shape.padding_y = px(6.0);
            style.shape.gap = px(2.0);
            style.shape.item_padding_x = px(8.0);
            style.shape.item_padding_y = px(2.0);
            style.shape.item_gap = px(6.0);
            style.shape.icon_width = px(16.0);
        }
        "picker_entries" => {
            style.font.size = theme.text.size;
            style.radius = colour::radius(theme, "row");
            style.shape.row_height = px(theme.text.size + 9.0);
            style.shape.item_padding_x = px(8.0);
            style.shape.item_gap = px(6.0);
            style.shape.padding_x = px(6.0);
            style.shape.padding_y = px(4.0);
            style.shape.min_height = px(40.0);
            style.shape.icon_width = px(14.0);
        }
        "picker_filter" => {
            style.border.color = token(theme, "row", "hover_bg");
            style.radius = colour::radius(theme, "control");
            style.shape.padding_x = px(6.0);
            style.shape.padding_y = px(2.0);
            style.shape.gap = px(8.0);
            style.shape.item_gap = px(2.0);
            style.shape.option_padding_x = px(12.0);
            style.shape.option_padding_y = px(2.0);
            style.shape.option_gap = px(1.0);
        }
        "picker_choices" => {
            style.border.color = token(theme, "row", "hover_bg");
            style.radius = colour::radius(theme, "control");
            style.shape.padding_x = px(6.0);
            style.shape.padding_y = px(2.0);
            style.shape.gap = px(8.0);
            style.shape.item_gap = px(2.0);
            style.shape.option_padding_x = px(14.0);
            style.shape.option_padding_y = px(2.0);
            style.shape.option_gap = px(1.0);
        }
        "picker_save" => {
            style.border.color = token(theme, "row", "hover_bg");
            style.radius = colour::radius(theme, "control");
            style.shape.padding_x = px(6.0);
            style.shape.padding_y = px(2.0);
            style.shape.gap = px(8.0);
            style.shape.control_padding_x = px(6.0);
            style.shape.control_padding_y = px(2.0);
        }
        "picker_new_folder" => {
            style.border.color = token(theme, "row", "hover_bg");
            style.radius = colour::radius(theme, "control");
            style.shape.padding_x = px(6.0);
            style.shape.padding_y = px(2.0);
            style.shape.gap = px(8.0);
            style.shape.control_padding_x = px(6.0);
            style.shape.button_padding_x = px(8.0);
            style.shape.button_padding_y = px(2.0);
        }
        "picker_dialog" => {
            style.bg = token(theme, "region", "sidebar_bg");
            style.border.color = token(theme, "row", "hover_bg");
            style.radius = colour::radius(theme, "control");
            style.shape.padding_x = px(10.0);
            style.shape.padding_y = px(6.0);
            style.shape.gap = px(8.0);
            style.shape.button_padding_x = px(12.0);
            style.shape.button_padding_y = px(4.0);
        }
        "picker_messages" => {
            style.border.color = token(theme, "row", "hover_bg");
            style.radius = colour::radius(theme, "control");
            style.shape.padding_x = px(10.0);
            style.shape.padding_y = px(4.0);
            style.shape.item_padding_x = px(6.0);
            style.shape.item_padding_y = px(4.0);
            style.shape.gap = px(8.0);
        }
        _ => {}
    }
    style
}

/// The safe base style that every surface starts from.
fn base_surface(theme: &Theme) -> ResolvedSurface {
    let mut icon = BTreeMap::new();
    for class in theme.icon.keys() {
        icon.insert(class.clone(), crate::colour::token(theme, "icon", class));
    }
    ResolvedSurface {
        bg: token(theme, "region", "pane_bg"),
        fg: token(theme, "row", "name"),
        muted_fg: token(theme, "row", "meta"),
        accent: token(theme, "palette", "accent"),
        rejected: token(theme, "palette", "rejected"),
        hidden_fg: token(theme, "row", "hidden"),
        hover_bg: token(theme, "row", "hover_bg"),
        active_bg: token(theme, "row", "cursor_bg"),
        marked_bg: token(theme, "row", "marked_bg"),
        opacity: 1.0,
        icon,
        font: ResolvedFont {
            family: None,
            size: 12.0,
            weight: None,
        },
        heading: ResolvedHeading {
            size: 11.0,
            color: token(theme, "row", "meta"),
            margin_top: px(4.0),
            padding_top: px(6.0),
            border_color: token(theme, "region", "border"),
            border_width: px(theme.border.width),
        },
        border: ResolvedBorder {
            color: token(theme, "region", "border"),
            width: px(theme.border.width),
            focus_color: token(theme, "palette", "accent"),
            focus_width: px(theme.border.focus_width),
        },
        radius: px(0.0),
        shape: zero_shape(),
        caret: ResolvedCaret {
            color: token(theme, "palette", "accent"),
            width: px(2.0),
            height: px(16.0),
        },
        separator: ResolvedSeparator {
            color: token(theme, "region", "border"),
            height: px(theme.border.width),
            margin_x: px(4.0),
            margin_y: px(2.0),
        },
        shadow: ResolvedShadow { boxes: Vec::new() },
    }
}

/// The shape of a panel surface.
fn panel_shape() -> ResolvedShape {
    let mut shape = zero_shape();
    shape.padding_x = px(8.0);
    shape.padding_y = px(6.0);
    shape.gap = px(2.0);
    shape
}

/// A shape with zero values.
fn zero_shape() -> ResolvedShape {
    ResolvedShape {
        padding_x: px(0.0),
        padding_y: px(0.0),
        item_padding_x: px(0.0),
        item_padding_y: px(0.0),
        control_padding_x: px(0.0),
        control_padding_y: px(0.0),
        option_padding_x: px(0.0),
        option_padding_y: px(0.0),
        button_padding_x: px(0.0),
        button_padding_y: px(0.0),
        gap: px(0.0),
        item_gap: px(0.0),
        control_gap: px(0.0),
        option_gap: px(0.0),
        margin_x: px(0.0),
        margin_y: px(0.0),
        margin_top: px(0.0),
        height: px(0.0),
        min_width: px(0.0),
        min_height: px(0.0),
        row_height: px(0.0),
        tile_width: px(0.0),
        tile_icon_size: 0.0,
        tile_height: px(0.0),
        details_size_width: px(0.0),
        details_modified_width: px(0.0),
        details_permissions_width: px(0.0),
        details_owner_width: px(0.0),
        details_group_width: px(0.0),
        details_type_width: px(0.0),
        miller_column_width: px(0.0),
        icon_width: px(0.0),
        icon_size: 0.0,
        toolbar_button_size: px(0.0),
        add_button_size: px(0.0),
        label_column_width: px(0.0),
        indicator_size: px(0.0),
        indicator_gap: px(0.0),
        tooltip_gap: px(0.0),
        key_width: px(0.0),
        width_share: 0.0,
    }
}

/// Apply each set surface key over the built-in style.
fn apply_overrides(theme: &Theme, style: &mut ResolvedSurface, over: &SurfaceStyle) {
    set_colour(theme, &mut style.bg, over.bg.as_deref());
    set_colour(theme, &mut style.fg, over.fg.as_deref());
    set_colour(theme, &mut style.muted_fg, over.muted_fg.as_deref());
    set_colour(theme, &mut style.accent, over.accent.as_deref());
    set_colour(theme, &mut style.rejected, over.rejected.as_deref());
    set_colour(theme, &mut style.hidden_fg, over.hidden_fg.as_deref());
    set_colour(theme, &mut style.hover_bg, over.hover_bg.as_deref());
    set_colour(theme, &mut style.active_bg, over.active_bg.as_deref());
    set_colour(theme, &mut style.marked_bg, over.marked_bg.as_deref());
    if let Some(opacity) = over.opacity {
        style.opacity = opacity;
    }
    for (class, value) in &over.icon {
        let fallback = crate::colour::token(theme, "icon", class);
        style
            .icon
            .insert(class.clone(), override_colour(theme, value, fallback));
    }
    if let Some(family) = &over.font.family {
        style.font.family = Some(family.clone());
    }
    if let Some(size) = over.font.size {
        style.font.size = size;
    }
    if let Some(weight) = over.font.weight {
        style.font.weight = Some(weight);
    }
    if let Some(size) = over.heading.size {
        style.heading.size = size;
    }
    set_colour(
        theme,
        &mut style.heading.color,
        over.heading.color.as_deref(),
    );
    if let Some(value) = over.heading.margin_top {
        style.heading.margin_top = px(value);
    }
    if let Some(value) = over.heading.padding_top {
        style.heading.padding_top = px(value);
    }
    set_colour(
        theme,
        &mut style.heading.border_color,
        over.heading.border_color.as_deref(),
    );
    if let Some(value) = over.heading.border_width {
        style.heading.border_width = px(value);
    }
    set_colour(theme, &mut style.border.color, over.border.color.as_deref());
    if let Some(value) = over.border.width {
        style.border.width = px(value);
    }
    set_colour(
        theme,
        &mut style.border.focus_color,
        over.border.focus_color.as_deref(),
    );
    if let Some(value) = over.border.focus_width {
        style.border.focus_width = px(value);
    }
    if let Some(value) = over.radius {
        style.radius = px(value);
    }
    let shape = &over.shape;
    if let Some(value) = shape.padding_x {
        style.shape.padding_x = px(value);
    }
    if let Some(value) = shape.padding_y {
        style.shape.padding_y = px(value);
    }
    if let Some(value) = shape.item_padding_x {
        style.shape.item_padding_x = px(value);
    }
    if let Some(value) = shape.item_padding_y {
        style.shape.item_padding_y = px(value);
    }
    if let Some(value) = shape.control_padding_x {
        style.shape.control_padding_x = px(value);
    }
    if let Some(value) = shape.control_padding_y {
        style.shape.control_padding_y = px(value);
    }
    if let Some(value) = shape.option_padding_x {
        style.shape.option_padding_x = px(value);
    }
    if let Some(value) = shape.option_padding_y {
        style.shape.option_padding_y = px(value);
    }
    if let Some(value) = shape.button_padding_x {
        style.shape.button_padding_x = px(value);
    }
    if let Some(value) = shape.button_padding_y {
        style.shape.button_padding_y = px(value);
    }
    if let Some(value) = shape.gap {
        style.shape.gap = px(value);
    }
    if let Some(value) = shape.item_gap {
        style.shape.item_gap = px(value);
    }
    if let Some(value) = shape.control_gap {
        style.shape.control_gap = px(value);
    }
    if let Some(value) = shape.option_gap {
        style.shape.option_gap = px(value);
    }
    if let Some(value) = shape.margin_x {
        style.shape.margin_x = px(value);
    }
    if let Some(value) = shape.margin_y {
        style.shape.margin_y = px(value);
    }
    if let Some(value) = shape.margin_top {
        style.shape.margin_top = px(value);
    }
    if let Some(value) = shape.height {
        style.shape.height = px(value);
    }
    if let Some(value) = shape.min_width {
        style.shape.min_width = px(value);
    }
    if let Some(value) = shape.min_height {
        style.shape.min_height = px(value);
    }
    if let Some(value) = shape.row_height {
        style.shape.row_height = px(value);
    }
    if let Some(value) = shape.icon_width {
        style.shape.icon_width = px(value);
    }
    if let Some(value) = shape.key_width {
        style.shape.key_width = px(value);
    }
    if let Some(value) = shape.width_share {
        style.shape.width_share = value;
    }
    set_colour(theme, &mut style.caret.color, over.caret.color.as_deref());
    if let Some(value) = over.caret.width {
        style.caret.width = px(value);
    }
    if let Some(value) = over.caret.height {
        style.caret.height = px(value);
    }
    set_colour(
        theme,
        &mut style.separator.color,
        over.separator.color.as_deref(),
    );
    if let Some(value) = over.separator.height {
        style.separator.height = px(value);
    }
    if let Some(value) = over.separator.margin_x {
        style.separator.margin_x = px(value);
    }
    if let Some(value) = over.separator.margin_y {
        style.separator.margin_y = px(value);
    }
}

/// Replace one colour field when the surface sets it.
fn set_colour(theme: &Theme, field: &mut Rgba, value: Option<&str>) {
    if let Some(value) = value {
        *field = override_colour(theme, value, *field);
    }
}

/// Resolve one surface colour over a fallback.
fn override_colour(theme: &Theme, value: &str, fallback: Rgba) -> Rgba {
    theme.resolve(value).map(colour::hex).unwrap_or(fallback)
}

/// Build the merged shadow of one surface.
///
/// Each set surface shadow field replaces the matching `[shadow]` value, and
/// the merged table builds through `colour::shadow_tokens` (R-260, D-256).
fn merged_shadow(theme: &Theme, shadow: Option<&SurfaceShadow>) -> ResolvedShadow {
    let base = &theme.shadow;
    let merged = ShadowTokens {
        color: shadow
            .and_then(|shadow| shadow.color.clone())
            .unwrap_or_else(|| base.color.clone()),
        offset_x: shadow
            .and_then(|shadow| shadow.offset_x)
            .unwrap_or(base.offset_x),
        offset_y: shadow
            .and_then(|shadow| shadow.offset_y)
            .unwrap_or(base.offset_y),
        blur: shadow.and_then(|shadow| shadow.blur).unwrap_or(base.blur),
        spread: shadow
            .and_then(|shadow| shadow.spread)
            .unwrap_or(base.spread),
    };
    ResolvedShadow {
        boxes: colour::shadow_tokens(theme, &merged),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use bower_config::defaults;
    use bower_config::theme::KNOWN_SURFACES;

    use super::*;

    fn shipped() -> Theme {
        Theme::from_text(Path::new("/tmp/theme.toml"), defaults::THEME_TEXT)
            .expect("the shipped theme parses")
    }

    fn inline(text: &str) -> Theme {
        Theme::from_text(Path::new("/tmp/theme-inline.toml"), text)
            .expect("the inline theme parses")
    }

    fn rgba_of(value: &str) -> Rgba {
        colour::hex(value)
    }

    #[test]
    fn every_known_surface_resolves_a_built_in_style() {
        let theme = Theme::default();
        assert_eq!(KNOWN_SURFACES.len(), 33);
        for &name in KNOWN_SURFACES {
            let style = resolve(&theme, name);
            assert_eq!(style.font.family, None, "{name} keeps no font family");
            assert_eq!(style.font.weight, None, "{name} keeps no font weight");
            assert!(style.opacity > 0.0, "{name} has a positive opacity");
            assert!(style.font.size > 0.0, "{name} has a positive font size");
            assert!(style.heading.size > 0.0, "{name} has a heading size");
        }
    }

    #[test]
    fn the_shipped_theme_keeps_the_current_view_defaults() {
        let theme = shipped();
        assert!(
            theme.surface.is_empty(),
            "the shipped theme has no active surface key"
        );

        let window = resolve(&theme, "window");
        assert_eq!(window.bg, token(&theme, "region", "pane_bg"));
        assert_eq!(window.border.color, token(&theme, "region", "border"));
        assert_eq!(window.border.width, px(1.0));
        assert_eq!(window.shape.padding_x, px(8.0));
        assert_eq!(window.shape.padding_y, px(4.0));
        assert_eq!(window.font.size, 12.0);
        assert_eq!(window.radius, px(0.0));
        assert!(window.shadow.boxes.is_empty());

        let sidebar = resolve(&theme, "sidebar");
        assert_eq!(sidebar.bg, token(&theme, "region", "sidebar_bg"));
        assert_eq!(sidebar.fg, token(&theme, "row", "name"));
        assert_eq!(sidebar.muted_fg, token(&theme, "row", "meta"));
        assert_eq!(sidebar.shape.padding_x, px(8.0));
        assert_eq!(sidebar.shape.padding_y, px(6.0));
        assert_eq!(sidebar.shape.gap, px(2.0));
        assert_eq!(sidebar.shape.item_gap, px(6.0));
        assert_eq!(sidebar.shape.icon_width, px(18.0));
        assert_eq!(sidebar.shape.icon_size, 15.0);
        assert_eq!(sidebar.shape.indicator_size, px(6.0));
        assert_eq!(sidebar.shape.indicator_gap, px(4.0));
        assert_eq!(sidebar.shape.tooltip_gap, px(4.0));
        assert_eq!(sidebar.heading.size, 11.0);
        assert_eq!(sidebar.heading.color, token(&theme, "row", "meta"));
        assert_eq!(sidebar.heading.margin_top, px(4.0));
        assert_eq!(sidebar.heading.padding_top, px(6.0));
        assert_eq!(sidebar.heading.border_width, px(1.0));
        assert_eq!(sidebar.border.focus_width, px(2.0));
        assert_eq!(sidebar.font.size, 12.0);
        assert_eq!(sidebar.radius, px(0.0));
        assert_eq!(sidebar.icon.get("dir"), Some(&rgba_of("#d7a86e")));
        assert_eq!(sidebar.icon.get("sidebar"), Some(&sidebar.muted_fg));

        let pane = resolve(&theme, "pane");
        assert_eq!(pane.bg, token(&theme, "region", "pane_bg"));
        assert_eq!(pane.fg, token(&theme, "row", "name"));
        assert_eq!(pane.marked_bg, token(&theme, "row", "marked_bg"));
        assert_eq!(pane.font.size, theme.text.size);
        assert_eq!(pane.shape.row_height, px(theme.text.size + 9.0));
        assert_eq!(pane.shape.item_gap, px(6.0));
        assert_eq!(pane.shape.icon_width, px(14.0));
        assert_eq!(pane.shape.icon_size, pane.font.size);
        assert_eq!(pane.radius, px(0.0));
        assert!(pane.shadow.boxes.is_empty());

        let pane_empty = resolve(&theme, "pane_empty");
        assert_eq!(pane_empty.fg, token(&theme, "row", "name"));
        assert_eq!(pane_empty.shape.padding_x, px(8.0));
        assert_eq!(pane_empty.shape.padding_y, px(4.0));
        assert_eq!(pane_empty.font.size, 12.0);

        let pane_header = resolve(&theme, "pane_header");
        assert_eq!(pane_header.fg, token(&theme, "row", "meta"));
        assert_eq!(pane_header.shape.padding_x, px(8.0));
        assert_eq!(pane_header.shape.padding_y, px(2.0));
        assert_eq!(pane_header.border.width, px(1.0));
        assert_eq!(pane_header.font.size, 12.0);

        let prompt = resolve(&theme, "prompt");
        assert_eq!(prompt.fg, token(&theme, "palette", "accent"));
        assert_eq!(prompt.shape.height, px(20.0));
        assert_eq!(prompt.shape.padding_x, px(8.0));
        assert_eq!(prompt.font.size, 12.0);

        let tabbar = resolve(&theme, "tabbar");
        assert_eq!(tabbar.shape.padding_x, px(8.0));
        assert_eq!(tabbar.shape.padding_y, px(4.0));
        assert_eq!(tabbar.shape.gap, px(4.0));
        assert_eq!(tabbar.shape.item_padding_x, px(8.0));
        assert_eq!(tabbar.shape.item_padding_y, px(2.0));
        assert_eq!(tabbar.fg, token(&theme, "row", "name"));
        assert_eq!(tabbar.muted_fg, token(&theme, "row", "meta"));
        assert_eq!(tabbar.active_bg, token(&theme, "row", "cursor_bg"));
        assert_eq!(tabbar.radius, px(0.0));
        assert_eq!(tabbar.font.size, 12.0);

        let status = resolve(&theme, "status");
        assert_eq!(status.bg, token(&theme, "region", "status_bg"));
        assert_eq!(status.fg, token(&theme, "row", "meta"));
        assert_eq!(status.shape.height, px(crate::shell::STATUS_HEIGHT));
        assert_eq!(status.shape.padding_x, px(8.0));
        assert_eq!(status.font.size, theme.text.size);
        assert_eq!(status.border.color, token(&theme, "region", "border"));
        assert_eq!(status.border.width, px(1.0));
        assert_eq!(status.radius, px(0.0));
        assert!(status.shadow.boxes.is_empty());

        let notices = resolve(&theme, "notices");
        assert_eq!(notices.muted_fg, token(&theme, "palette", "muted"));
        assert_eq!(notices.shape.padding_x, px(16.0));
        assert_eq!(notices.shape.padding_y, px(12.0));
        assert_eq!(notices.shape.gap, px(4.0));
        assert_eq!(notices.font.size, 12.0);

        let hint = resolve(&theme, "hint");
        assert_eq!(hint.shape.padding_x, px(8.0));
        assert_eq!(hint.shape.padding_y, px(6.0));
        assert_eq!(hint.shape.gap, px(2.0));
        assert!((hint.shape.width_share - 0.5).abs() < 0.001);
        assert_eq!(hint.shape.item_gap, px(10.0));
        assert_eq!(hint.shape.key_width, px(60.0));

        let palette = resolve(&theme, "palette");
        assert_eq!(palette.shape.padding_x, px(8.0));
        assert_eq!(palette.shape.padding_y, px(6.0));
        assert_eq!(palette.shape.gap, px(2.0));
        assert_eq!(palette.shape.item_padding_x, px(6.0));
        assert_eq!(palette.shape.item_gap, px(8.0));
        assert!((palette.shape.width_share - 0.55).abs() < 0.001);
        assert_eq!(palette.active_bg, token(&theme, "row", "cursor_bg"));

        let favorite_files = resolve(&theme, "favorite_files");
        assert_eq!(favorite_files.shape, palette.shape);
        assert_eq!(favorite_files.active_bg, token(&theme, "row", "cursor_bg"));

        let tasks = resolve(&theme, "tasks");
        assert_eq!(tasks.shape.padding_x, px(16.0));
        assert_eq!(tasks.shape.padding_y, px(12.0));
        assert_eq!(tasks.shape.gap, px(4.0));
        assert!((tasks.shape.width_share - 0.30).abs() < 0.001);
        assert_eq!(tasks.shape.control_gap, px(8.0));
        assert_eq!(tasks.font.size, 12.0);
        assert_eq!(tasks.heading.size, 11.0);

        for name in ["history", "properties", "checksum"] {
            let style = resolve(&theme, name);
            assert_eq!(style.shape.padding_x, px(8.0), "{name}");
            assert_eq!(style.shape.padding_y, px(6.0), "{name}");
            assert_eq!(style.shape.gap, px(2.0), "{name}");
            assert_eq!(style.shape.item_padding_x, px(6.0), "{name}");
            assert!((style.shape.width_share - 0.55).abs() < 0.001, "{name}");
            assert_eq!(style.active_bg, token(&theme, "row", "cursor_bg"), "{name}");
        }

        let menu = resolve(&theme, "menu");
        assert_eq!(menu.shape.min_width, px(220.0));
        assert_eq!(menu.shape.item_padding_x, px(6.0));
        assert_eq!(menu.shape.item_padding_y, px(2.0));
        assert_eq!(menu.shape.item_gap, px(16.0));
        assert_eq!(menu.separator.color, token(&theme, "region", "border"));
        assert_eq!(menu.separator.height, px(1.0));
        assert_eq!(menu.separator.margin_x, px(4.0));
        assert_eq!(menu.separator.margin_y, px(2.0));

        let input = resolve(&theme, "input");
        assert!((input.shape.width_share - 0.45).abs() < 0.001);
        assert_eq!(input.shape.button_padding_x, px(12.0));
        assert_eq!(input.shape.button_padding_y, px(4.0));
        assert_eq!(input.shape.control_gap, px(12.0));
        assert_eq!(input.active_bg, token(&theme, "row", "cursor_bg"));

        for name in ["input_field", "search_field"] {
            let style = resolve(&theme, name);
            assert_eq!(style.bg, token(&theme, "region", "sidebar_bg"), "{name}");
            assert_eq!(
                style.border.color,
                token(&theme, "palette", "accent"),
                "{name}"
            );
            assert_eq!(style.border.width, px(1.0), "{name}");
            assert_eq!(style.shape.min_height, px(22.0), "{name}");
            assert_eq!(style.shape.padding_x, px(8.0), "{name}");
            assert_eq!(style.shape.padding_y, px(4.0), "{name}");
            assert_eq!(
                style.caret.color,
                token(&theme, "palette", "accent"),
                "{name}"
            );
            assert_eq!(style.caret.width, px(2.0), "{name}");
            assert_eq!(style.caret.height, px(16.0), "{name}");
            assert_eq!(style.radius, px(0.0), "{name}");
        }

        let search_bar = resolve(&theme, "search_bar");
        assert_eq!(search_bar.bg, token(&theme, "palette", "bg"));
        assert!((search_bar.opacity - 0.92).abs() < 0.001);
        assert!((search_bar.shape.width_share - 0.55).abs() < 0.001);
        assert_eq!(search_bar.shape.button_padding_x, px(12.0));
        assert_eq!(search_bar.shape.button_padding_y, px(4.0));
        assert_eq!(search_bar.shape.control_gap, px(8.0));

        let search_modal = resolve(&theme, "search_modal");
        assert!((search_modal.shape.width_share - 0.72).abs() < 0.001);
        assert_eq!(search_modal.shape.item_padding_x, px(6.0));
        assert_eq!(search_modal.shape.item_padding_y, px(2.0));
        assert_eq!(search_modal.shape.item_gap, px(8.0));

        let drag = resolve(&theme, "drag");
        assert_eq!(drag.marked_bg, token(&theme, "row", "marked_bg"));
        assert_eq!(drag.rejected, token(&theme, "palette", "rejected"));
        assert_eq!(drag.accent, token(&theme, "palette", "accent"));

        let picker_window = resolve(&theme, "picker_window");
        assert_eq!(picker_window.bg, token(&theme, "region", "pane_bg"));
        assert_eq!(picker_window.fg, token(&theme, "row", "name"));
        assert_eq!(picker_window.shape.padding_x, px(8.0));
        assert_eq!(picker_window.shape.padding_y, px(6.0));
        assert_eq!(picker_window.shape.gap, px(4.0));
        assert_eq!(picker_window.font.size, 12.0);

        let picker_path = resolve(&theme, "picker_path");
        assert_eq!(picker_path.border.color, token(&theme, "row", "hover_bg"));
        assert_eq!(picker_path.shape.padding_x, px(10.0));
        assert_eq!(picker_path.shape.padding_y, px(4.0));
        assert_eq!(picker_path.shape.gap, px(4.0));
        assert_eq!(picker_path.shape.control_padding_x, px(6.0));
        assert_eq!(picker_path.shape.min_height, px(22.0));
        assert_eq!(picker_path.radius, px(0.0));

        let picker_places = resolve(&theme, "picker_places");
        assert_eq!(picker_places.bg, token(&theme, "region", "sidebar_bg"));
        assert!((picker_places.shape.width_share - 0.18).abs() < 0.001);
        assert_eq!(picker_places.shape.min_width, px(120.0));
        assert_eq!(picker_places.shape.padding_x, px(8.0));
        assert_eq!(picker_places.shape.padding_y, px(6.0));
        assert_eq!(picker_places.shape.gap, px(2.0));
        assert_eq!(picker_places.shape.item_padding_x, px(8.0));
        assert_eq!(picker_places.shape.item_padding_y, px(2.0));
        assert_eq!(picker_places.shape.item_gap, px(6.0));
        assert_eq!(picker_places.shape.icon_width, px(16.0));
        assert_eq!(picker_places.font.size, 12.0);
        assert_eq!(picker_places.heading.size, 11.0);
        assert_eq!(picker_places.radius, px(0.0));

        let picker_entries = resolve(&theme, "picker_entries");
        assert_eq!(picker_entries.font.size, theme.text.size);
        assert_eq!(picker_entries.shape.row_height, px(theme.text.size + 9.0));
        assert_eq!(picker_entries.shape.item_padding_x, px(8.0));
        assert_eq!(picker_entries.shape.item_padding_y, px(0.0));
        assert_eq!(picker_entries.shape.item_gap, px(6.0));
        assert_eq!(picker_entries.shape.padding_x, px(6.0));
        assert_eq!(picker_entries.shape.padding_y, px(4.0));
        assert_eq!(picker_entries.shape.min_height, px(40.0));
        assert_eq!(picker_entries.shape.icon_width, px(14.0));
        assert_eq!(picker_entries.radius, px(0.0));

        let picker_filter = resolve(&theme, "picker_filter");
        assert_eq!(picker_filter.shape.padding_x, px(6.0));
        assert_eq!(picker_filter.shape.padding_y, px(2.0));
        assert_eq!(picker_filter.shape.gap, px(8.0));
        assert_eq!(picker_filter.shape.option_padding_x, px(12.0));
        assert_eq!(picker_filter.shape.option_padding_y, px(2.0));
        assert_eq!(picker_filter.font.size, 12.0);
        assert_eq!(picker_filter.radius, px(0.0));

        let picker_choices = resolve(&theme, "picker_choices");
        assert_eq!(picker_choices.shape.padding_x, px(6.0));
        assert_eq!(picker_choices.shape.padding_y, px(2.0));
        assert_eq!(picker_choices.shape.gap, px(8.0));
        assert_eq!(picker_choices.shape.option_padding_x, px(14.0));
        assert_eq!(picker_choices.shape.option_padding_y, px(2.0));
        assert_eq!(picker_choices.font.size, 12.0);

        let picker_save = resolve(&theme, "picker_save");
        assert_eq!(picker_save.shape.padding_x, px(6.0));
        assert_eq!(picker_save.shape.padding_y, px(2.0));
        assert_eq!(picker_save.shape.gap, px(8.0));
        assert_eq!(picker_save.shape.control_padding_x, px(6.0));
        assert_eq!(picker_save.shape.control_padding_y, px(2.0));

        let picker_new_folder = resolve(&theme, "picker_new_folder");
        assert_eq!(picker_new_folder.shape.padding_x, px(6.0));
        assert_eq!(picker_new_folder.shape.padding_y, px(2.0));
        assert_eq!(picker_new_folder.shape.gap, px(8.0));
        assert_eq!(picker_new_folder.shape.control_padding_x, px(6.0));
        assert_eq!(picker_new_folder.shape.control_padding_y, px(0.0));
        assert_eq!(picker_new_folder.shape.button_padding_x, px(8.0));
        assert_eq!(picker_new_folder.shape.button_padding_y, px(2.0));

        let picker_dialog = resolve(&theme, "picker_dialog");
        assert_eq!(picker_dialog.bg, token(&theme, "region", "sidebar_bg"));
        assert_eq!(picker_dialog.border.color, token(&theme, "row", "hover_bg"));
        assert_eq!(picker_dialog.shape.padding_x, px(10.0));
        assert_eq!(picker_dialog.shape.padding_y, px(6.0));
        assert_eq!(picker_dialog.shape.gap, px(8.0));
        assert_eq!(picker_dialog.shape.button_padding_x, px(12.0));
        assert_eq!(picker_dialog.shape.button_padding_y, px(4.0));

        let picker_messages = resolve(&theme, "picker_messages");
        assert_eq!(picker_messages.shape.padding_x, px(10.0));
        assert_eq!(picker_messages.shape.padding_y, px(4.0));
        assert_eq!(picker_messages.shape.item_padding_x, px(6.0));
        assert_eq!(picker_messages.shape.item_padding_y, px(4.0));
        assert_eq!(picker_messages.shape.gap, px(8.0));
        assert_eq!(picker_messages.hover_bg, token(&theme, "row", "hover_bg"));
    }

    #[test]
    fn main_panel_tokens_keep_their_builtin_values() {
        let theme = shipped();

        let pane = resolve(&theme, "pane");
        assert_eq!(pane.shape.tile_width, px(96.0));
        assert_eq!(pane.shape.tile_icon_size, 32.0);
        assert_eq!(pane.shape.tile_height, px(88.0));
        assert_eq!(pane.shape.details_size_width, px(80.0));
        assert_eq!(pane.shape.details_modified_width, px(140.0));
        assert_eq!(pane.shape.details_permissions_width, px(100.0));
        assert_eq!(pane.shape.details_owner_width, px(90.0));
        assert_eq!(pane.shape.details_group_width, px(90.0));
        assert_eq!(pane.shape.details_type_width, px(80.0));
        assert_eq!(pane.shape.miller_column_width, px(240.0));
        assert_eq!(pane.shape.toolbar_button_size, px(0.0));
        assert_eq!(pane.shape.add_button_size, px(0.0));
        assert_eq!(pane.shape.label_column_width, px(0.0));

        let header = resolve(&theme, "pane_header");
        assert_eq!(header.shape.toolbar_button_size, px(22.0));
        assert_eq!(header.shape.tile_width, px(0.0));
        assert_eq!(header.shape.add_button_size, px(0.0));
        assert_eq!(header.shape.label_column_width, px(0.0));

        let tabbar = resolve(&theme, "tabbar");
        assert_eq!(tabbar.shape.add_button_size, px(22.0));
        assert_eq!(tabbar.shape.tile_width, px(0.0));
        assert_eq!(tabbar.shape.toolbar_button_size, px(0.0));
        assert_eq!(tabbar.shape.label_column_width, px(0.0));

        let properties = resolve(&theme, "properties");
        assert_eq!(properties.shape.label_column_width, px(110.0));
        assert_eq!(properties.shape.tile_width, px(0.0));
        assert_eq!(properties.shape.toolbar_button_size, px(0.0));
        assert_eq!(properties.shape.add_button_size, px(0.0));

        for name in ["history", "checksum", "window", "sidebar"] {
            let shape = resolve(&theme, name).shape;
            assert_eq!(shape.tile_width, px(0.0), "{name}");
            assert_eq!(shape.tile_icon_size, 0.0, "{name}");
            assert_eq!(shape.tile_height, px(0.0), "{name}");
            assert_eq!(shape.details_size_width, px(0.0), "{name}");
            assert_eq!(shape.details_modified_width, px(0.0), "{name}");
            assert_eq!(shape.details_permissions_width, px(0.0), "{name}");
            assert_eq!(shape.details_owner_width, px(0.0), "{name}");
            assert_eq!(shape.details_group_width, px(0.0), "{name}");
            assert_eq!(shape.details_type_width, px(0.0), "{name}");
            assert_eq!(shape.miller_column_width, px(0.0), "{name}");
            assert_eq!(shape.toolbar_button_size, px(0.0), "{name}");
            assert_eq!(shape.add_button_size, px(0.0), "{name}");
            assert_eq!(shape.label_column_width, px(0.0), "{name}");
        }
    }

    #[test]
    fn a_surface_override_changes_only_its_surface() {
        let base = shipped();
        let before: Vec<ResolvedSurface> = KNOWN_SURFACES
            .iter()
            .map(|name| resolve(&base, name))
            .collect();
        let theme = inline(&format!(
            "{}\n[surface.palette]\nbg = \"#010203\"\nfg = \"palette.accent\"\nfont.size = 14.0\n",
            defaults::THEME_TEXT
        ));
        for (index, &name) in KNOWN_SURFACES.iter().enumerate() {
            let expected = &before[index];
            let got = resolve(&theme, name);
            if name == "palette" {
                assert_eq!(got.bg, rgba_of("#010203"));
                assert_eq!(got.fg, token(&theme, "palette", "accent"));
                assert_eq!(got.font.size, 14.0);
                assert_eq!(got.marked_bg, expected.marked_bg);
            } else {
                assert_eq!(&got, expected, "{name} keeps its built-in style");
            }
        }
    }

    #[test]
    fn a_full_surface_table_sets_every_style_group() {
        let theme = inline(
            "[surface.sidebar]\n\
             bg = \"#101112\"\n\
             fg = \"#202122\"\n\
             muted_fg = \"#303132\"\n\
             accent = \"#404142\"\n\
             rejected = \"#505152\"\n\
             hidden_fg = \"#606162\"\n\
             hover_bg = \"#707172\"\n\
             active_bg = \"#808182\"\n\
             marked_bg = \"#909192\"\n\
             opacity = 0.5\n\
             icon.dir = \"#a0a1a2\"\n\
             font.family = \"monospace\"\n\
             font.size = 15.0\n\
             font.weight = 500.0\n\
             heading.size = 10.0\n\
             heading.color = \"#b0b1b2\"\n\
             heading.margin_top = 2.0\n\
             heading.padding_top = 3.0\n\
             heading.border_color = \"#c0c1c2\"\n\
             heading.border_width = 4.0\n\
             border.color = \"#d0d1d2\"\n\
             border.width = 5.0\n\
             border.focus_color = \"#e0e1e2\"\n\
             border.focus_width = 6.0\n\
             radius = 7.0\n\
             shape.padding_x = 11.0\n\
             shape.padding_y = 12.0\n\
             shape.item_padding_x = 13.0\n\
             shape.item_padding_y = 14.0\n\
             shape.control_padding_x = 15.0\n\
             shape.control_padding_y = 16.0\n\
             shape.option_padding_x = 17.0\n\
             shape.option_padding_y = 18.0\n\
             shape.button_padding_x = 19.0\n\
             shape.button_padding_y = 20.0\n\
             shape.gap = 21.0\n\
             shape.item_gap = 22.0\n\
             shape.control_gap = 23.0\n\
             shape.option_gap = 24.0\n\
             shape.margin_x = 25.0\n\
             shape.margin_y = 26.0\n\
             shape.margin_top = 27.0\n\
             shape.height = 28.0\n\
             shape.min_width = 29.0\n\
             shape.min_height = 30.0\n\
             shape.row_height = 31.0\n\
             shape.icon_width = 32.0\n\
             shape.key_width = 33.0\n\
             shape.width_share = 0.6\n\
             caret.color = \"#f0f1f2\"\n\
             caret.width = 8.0\n\
             caret.height = 9.0\n\
             separator.color = \"#0a0b0c\"\n\
             separator.height = 10.0\n\
             separator.margin_x = 11.0\n\
             separator.margin_y = 12.0\n",
        );
        let style = resolve(&theme, "sidebar");
        assert_eq!(style.bg, rgba_of("#101112"));
        assert_eq!(style.fg, rgba_of("#202122"));
        assert_eq!(style.muted_fg, rgba_of("#303132"));
        assert_eq!(style.accent, rgba_of("#404142"));
        assert_eq!(style.rejected, rgba_of("#505152"));
        assert_eq!(style.hidden_fg, rgba_of("#606162"));
        assert_eq!(style.hover_bg, rgba_of("#707172"));
        assert_eq!(style.active_bg, rgba_of("#808182"));
        assert_eq!(style.marked_bg, rgba_of("#909192"));
        assert!((style.opacity - 0.5).abs() < 0.001);
        assert_eq!(style.icon.get("dir"), Some(&rgba_of("#a0a1a2")));
        assert_eq!(style.font.family.as_deref(), Some("monospace"));
        assert_eq!(style.font.size, 15.0);
        assert_eq!(style.font.weight, Some(500.0));
        assert_eq!(style.heading.size, 10.0);
        assert_eq!(style.heading.color, rgba_of("#b0b1b2"));
        assert_eq!(style.heading.margin_top, px(2.0));
        assert_eq!(style.heading.padding_top, px(3.0));
        assert_eq!(style.heading.border_color, rgba_of("#c0c1c2"));
        assert_eq!(style.heading.border_width, px(4.0));
        assert_eq!(style.border.color, rgba_of("#d0d1d2"));
        assert_eq!(style.border.width, px(5.0));
        assert_eq!(style.border.focus_color, rgba_of("#e0e1e2"));
        assert_eq!(style.border.focus_width, px(6.0));
        assert_eq!(style.radius, px(7.0));
        assert_eq!(style.shape.padding_x, px(11.0));
        assert_eq!(style.shape.padding_y, px(12.0));
        assert_eq!(style.shape.item_padding_x, px(13.0));
        assert_eq!(style.shape.item_padding_y, px(14.0));
        assert_eq!(style.shape.control_padding_x, px(15.0));
        assert_eq!(style.shape.control_padding_y, px(16.0));
        assert_eq!(style.shape.option_padding_x, px(17.0));
        assert_eq!(style.shape.option_padding_y, px(18.0));
        assert_eq!(style.shape.button_padding_x, px(19.0));
        assert_eq!(style.shape.button_padding_y, px(20.0));
        assert_eq!(style.shape.gap, px(21.0));
        assert_eq!(style.shape.item_gap, px(22.0));
        assert_eq!(style.shape.control_gap, px(23.0));
        assert_eq!(style.shape.option_gap, px(24.0));
        assert_eq!(style.shape.margin_x, px(25.0));
        assert_eq!(style.shape.margin_y, px(26.0));
        assert_eq!(style.shape.margin_top, px(27.0));
        assert_eq!(style.shape.height, px(28.0));
        assert_eq!(style.shape.min_width, px(29.0));
        assert_eq!(style.shape.min_height, px(30.0));
        assert_eq!(style.shape.row_height, px(31.0));
        assert_eq!(style.shape.icon_width, px(32.0));
        assert_eq!(style.shape.key_width, px(33.0));
        assert!((style.shape.width_share - 0.6).abs() < 0.001);
        assert_eq!(style.caret.color, rgba_of("#f0f1f2"));
        assert_eq!(style.caret.width, px(8.0));
        assert_eq!(style.caret.height, px(9.0));
        assert_eq!(style.separator.color, rgba_of("#0a0b0c"));
        assert_eq!(style.separator.height, px(10.0));
        assert_eq!(style.separator.margin_x, px(11.0));
        assert_eq!(style.separator.margin_y, px(12.0));
    }

    #[test]
    fn an_old_theme_without_surface_keys_keeps_the_default_look() {
        let old = Theme::from_text(Path::new("/tmp/theme-old.toml"), defaults::THEME_TEXT)
            .expect("the old theme text parses");
        assert!(old.surface.is_empty(), "the old text sets no surface key");
        let shipped = shipped();
        for &name in KNOWN_SURFACES {
            assert_eq!(
                resolve(&old, name),
                resolve(&shipped, name),
                "{name} keeps its built-in style"
            );
        }
    }

    #[test]
    fn a_global_token_change_reaches_the_builtin_fallback() {
        let mut theme = shipped();
        theme
            .palette
            .insert("bg".to_string(), "#202122".to_string());
        theme
            .palette
            .insert("accent".to_string(), "#abcdef".to_string());
        let window = resolve(&theme, "window");
        assert_eq!(window.bg, rgba_of("#202122"));
        let pane = resolve(&theme, "pane");
        assert_eq!(pane.accent, rgba_of("#abcdef"));
        assert_eq!(pane.marked_bg, token(&theme, "row", "marked_bg"));
    }

    #[test]
    fn font_family_and_weight_stay_none_until_a_surface_sets_them() {
        for &name in KNOWN_SURFACES {
            let style = resolve(&shipped(), name);
            assert_eq!(style.font.family, None, "{name}");
            assert_eq!(style.font.weight, None, "{name}");
        }
        let theme = inline("[surface.palette]\nfont.family = \"Iosevka\"\nfont.weight = 600.0\n");
        let palette = resolve(&theme, "palette");
        assert_eq!(palette.font.family.as_deref(), Some("Iosevka"));
        assert_eq!(palette.font.weight, Some(600.0));
        assert_eq!(resolve(&theme, "pane").font.family, None);
        assert_eq!(resolve(&theme, "pane").font.weight, None);
    }

    #[test]
    fn radius_builtins_use_a_token_only_where_the_view_reads_it() {
        let theme = inline("[radius]\npanel = 3.0\ncontrol = 7.0\nrow = 5.0\n");
        assert_eq!(resolve(&theme, "window").radius, px(0.0));
        assert_eq!(resolve(&theme, "tabbar").radius, px(0.0));
        assert_eq!(resolve(&theme, "status").radius, px(0.0));
        assert_eq!(resolve(&theme, "pane_empty").radius, px(0.0));
        assert_eq!(resolve(&theme, "prompt").radius, px(0.0));
        assert_eq!(resolve(&theme, "input_field").radius, px(0.0));
        assert_eq!(resolve(&theme, "search_field").radius, px(0.0));
        assert_eq!(resolve(&theme, "picker_window").radius, px(0.0));
        assert_eq!(resolve(&theme, "drag").radius, px(0.0));

        assert_eq!(resolve(&theme, "sidebar").radius, px(5.0));
        assert_eq!(resolve(&theme, "pane").radius, px(5.0));
        assert_eq!(resolve(&theme, "picker_places").radius, px(5.0));
        assert_eq!(resolve(&theme, "picker_entries").radius, px(5.0));

        assert_eq!(resolve(&theme, "palette").radius, px(3.0));
        assert_eq!(resolve(&theme, "hint").radius, px(3.0));
        assert_eq!(resolve(&theme, "notices").radius, px(3.0));
        assert_eq!(resolve(&theme, "tasks").radius, px(3.0));
        assert_eq!(resolve(&theme, "menu").radius, px(3.0));
        assert_eq!(resolve(&theme, "search_modal").radius, px(3.0));

        assert_eq!(resolve(&theme, "picker_path").radius, px(7.0));
        assert_eq!(resolve(&theme, "picker_filter").radius, px(7.0));
        assert_eq!(resolve(&theme, "picker_choices").radius, px(7.0));
        assert_eq!(resolve(&theme, "picker_save").radius, px(7.0));
        assert_eq!(resolve(&theme, "picker_new_folder").radius, px(7.0));
        assert_eq!(resolve(&theme, "picker_dialog").radius, px(7.0));
        assert_eq!(resolve(&theme, "picker_messages").radius, px(7.0));

        let override_theme = inline(
            "[radius]\npanel = 3.0\ncontrol = 7.0\nrow = 5.0\n\
             \n[surface.tabbar]\nradius = 9.0\n\
             \n[surface.palette]\nradius = 11.0\n",
        );
        assert_eq!(resolve(&override_theme, "tabbar").radius, px(9.0));
        assert_eq!(resolve(&override_theme, "palette").radius, px(11.0));
        assert_eq!(resolve(&override_theme, "sidebar").radius, px(5.0));
    }

    #[test]
    fn the_global_shadow_reaches_only_floating_surfaces() {
        let theme = inline(
            "[shadow]\ncolor = \"#11223380\"\noffset_x = 2.0\noffset_y = 4.0\nblur = 8.0\nspread = 1.0\n",
        );
        let floating = [
            "notices",
            "hint",
            "palette",
            "favorite_files",
            "tasks",
            "history",
            "properties",
            "checksum",
            "menu",
            "input",
            "search_bar",
            "search_modal",
        ];
        for &name in KNOWN_SURFACES {
            let shadow = resolve(&theme, name).shadow;
            if floating.contains(&name) {
                assert_eq!(shadow.boxes.len(), 1, "{name} draws the global shadow");
                let value = &shadow.boxes[0];
                assert_eq!(value.color, colour::hex("#11223380").into());
                assert_eq!(value.blur_radius, px(8.0));
                assert_eq!(value.spread_radius, px(1.0));
            } else {
                assert!(shadow.boxes.is_empty(), "{name} draws no global shadow");
            }
        }
    }

    #[test]
    fn a_surface_shadow_field_merges_over_the_global_shadow() {
        let theme = inline(
            "[shadow]\ncolor = \"#00000000\"\noffset_x = 2.0\noffset_y = 4.0\nblur = 8.0\nspread = 1.0\n\
             \n[surface.window]\nshadow.color = \"#11223380\"\n",
        );
        let window = resolve(&theme, "window");
        assert_eq!(window.shadow.boxes.len(), 1);
        let value = &window.shadow.boxes[0];
        assert_eq!(value.color, colour::hex("#11223380").into());
        assert_eq!(value.offset, crate::gpui_prelude::point(px(2.0), px(4.0)));
        assert_eq!(value.blur_radius, px(8.0));
        assert_eq!(value.spread_radius, px(1.0));
        assert!(
            resolve(&theme, "pane").shadow.boxes.is_empty(),
            "another surface keeps its empty shadow"
        );

        let merged = inline(
            "[shadow]\ncolor = \"#11223380\"\noffset_x = 2.0\noffset_y = 4.0\nblur = 8.0\nspread = 1.0\n\
             \n[surface.window]\nshadow.offset_x = 6.0\nshadow.blur = 10.0\n",
        );
        let window = resolve(&merged, "window");
        assert_eq!(window.shadow.boxes.len(), 1);
        assert_eq!(
            window.shadow.boxes[0].offset,
            crate::gpui_prelude::point(px(6.0), px(4.0))
        );
        assert_eq!(window.shadow.boxes[0].blur_radius, px(10.0));

        let cleared = inline(
            "[shadow]\ncolor = \"#11223380\"\noffset_x = 2.0\noffset_y = 4.0\nblur = 8.0\nspread = 1.0\n\
             \n[surface.palette]\nshadow.color = \"#00000000\"\n",
        );
        assert!(
            resolve(&cleared, "palette").shadow.boxes.is_empty(),
            "a clear colour removes the floating shadow"
        );

        let zero = inline(
            "[surface.window]\nshadow.color = \"#11223380\"\nshadow.offset_x = 0.0\n\
             shadow.offset_y = 0.0\nshadow.blur = 0.0\nshadow.spread = 0.0\n",
        );
        assert!(
            resolve(&zero, "window").shadow.boxes.is_empty(),
            "zero geometry draws no shadow"
        );

        let fully_merged = inline(
            "[shadow]\ncolor = \"#11223380\"\noffset_x = 2.0\noffset_y = 4.0\nblur = 8.0\nspread = 1.0\n\
             \n[surface.status]\nshadow.color = \"#445566cc\"\nshadow.offset_x = 6.0\n\
             shadow.offset_y = 7.0\nshadow.blur = 10.0\nshadow.spread = 2.0\n",
        );
        let status = resolve(&fully_merged, "status");
        assert_eq!(status.shadow.boxes.len(), 1);
        let value = &status.shadow.boxes[0];
        assert_eq!(value.offset, crate::gpui_prelude::point(px(6.0), px(7.0)));
        assert_eq!(value.color, colour::hex("#445566cc").into());
        assert_eq!(value.blur_radius, px(10.0));
        assert_eq!(value.spread_radius, px(2.0));
    }

    #[test]
    fn every_surface_text_colour_holds_the_default_contrast_gate() {
        let theme = shipped();
        for &name in KNOWN_SURFACES {
            let style = resolve(&theme, name);
            for (field, colour) in [
                ("fg", style.fg),
                ("muted_fg", style.muted_fg),
                ("heading.color", style.heading.color),
            ] {
                let ratio = colour::contrast(colour, style.bg);
                assert!(
                    ratio >= 4.5,
                    "{name}.{field} on bg reads {ratio}, under 4.5"
                );
            }
        }
    }

    #[test]
    fn sidebar_icons_share_one_overridable_colour() {
        let theme = shipped();
        let sidebar = resolve(&theme, "sidebar");
        assert_eq!(sidebar.icon.get("sidebar"), Some(&sidebar.muted_fg));
        assert_eq!(
            sidebar.icon.get("sidebar"),
            Some(&token(&theme, "row", "meta"))
        );
        assert_ne!(sidebar.icon.get("sidebar"), sidebar.icon.get("dir"));

        let muted = inline(&format!(
            "{}\n[surface.sidebar]\nmuted_fg = \"#303132\"\n",
            defaults::THEME_TEXT
        ));
        let mut sidebar = resolve(&muted, "sidebar");
        assert_eq!(sidebar.icon.get("sidebar"), Some(&rgba_of("#303132")));

        let overridden = inline(&format!(
            "{}\n[surface.sidebar]\nmuted_fg = \"#303132\"\nicon.sidebar = \"#010203\"\n",
            defaults::THEME_TEXT
        ));
        sidebar = resolve(&overridden, "sidebar");
        assert_eq!(sidebar.icon.get("sidebar"), Some(&rgba_of("#010203")));
    }

    #[test]
    fn a_non_sidebar_icon_size_follows_the_body_font_size() {
        let theme = shipped();
        let window = resolve(&theme, "window");
        assert_eq!(window.shape.icon_size, window.font.size);
        let pane = resolve(&theme, "pane");
        assert_eq!(pane.shape.icon_size, pane.font.size);

        let overridden = inline(&format!(
            "{}\n[surface.palette]\nfont.size = 14.0\n",
            defaults::THEME_TEXT
        ));
        let palette = resolve(&overridden, "palette");
        assert_eq!(palette.shape.icon_size, 14.0);
    }

    #[test]
    fn an_icon_class_override_keeps_the_icon_group_fallback() {
        let theme = inline(
            "[palette]\naccent = \"#d7a86e\"\nmuted = \"#9aa0a6\"\n\
             \n[icon]\ndir = \"palette.accent\"\nfile = \"palette.muted\"\n\
             \n[surface.palette]\nicon.dir = \"#010203\"\n",
        );
        let style = resolve(&theme, "palette");
        assert_eq!(style.icon.get("dir"), Some(&rgba_of("#010203")));
        assert_eq!(
            style.icon.get("file"),
            Some(&token(&theme, "icon", "file")),
            "a missing class uses the icon group value"
        );
        assert_eq!(
            resolve(&theme, "pane").icon.get("dir"),
            Some(&token(&theme, "icon", "dir")),
            "the override stays in its surface"
        );
        let shipped = shipped();
        let overridden = inline(&format!(
            "{}\n[surface.palette]\nicon.dir = \"#010203\"\n",
            bower_config::defaults::THEME_TEXT
        ));
        let palette = resolve(&overridden, "palette");
        for class in shipped.icon.keys() {
            let expected = if class == "dir" {
                rgba_of("#010203")
            } else {
                token(&shipped, "icon", class)
            };
            assert_eq!(
                palette.icon.get(class),
                Some(&expected),
                "{class} keeps the icon group fallback"
            );
        }
    }
}
