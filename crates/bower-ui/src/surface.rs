//! The built-in styles, the section resolver, and the temporary flat-surface
//! bridge (design D-1, D-2, D-10).

use std::collections::BTreeMap;
use std::ops::Deref;

use bower_config::Theme;
use bower_config::theme::{SectionStyle, ShadowOverrides};

use crate::colour;
use crate::gpui_prelude::{BoxShadow, Pixels, Rgba, px};
use crate::layout_metrics::{LayoutMetrics, LayoutRole, RoleMetrics};

/// One drawable or parent section of the hierarchical theme (D-1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SectionId {
    /// The window frame.
    Window,
    /// The sidebar column and the parent of `SidebarHeading`.
    Sidebar,
    /// The sidebar section headings.
    SidebarHeading,
    /// The main column and the parent of the main child sections.
    Main,
    /// The tab bar.
    MainTabbar,
    /// The pane breadcrumb header.
    MainHeader,
    /// The pane row list and empty body.
    MainPane,
    /// The status row and prompt row.
    MainStatus,
    /// The overlay group and the parent of the overlay child sections.
    Overlay,
    /// The context menu and popovers.
    OverlayMenu,
    /// The input row, input fields, and search bar.
    OverlayInput,
    /// The floating panels.
    OverlayPanel,
    /// The floating tooltips and drag ghost.
    OverlayTooltip,
    /// The notification and picker message columns.
    OverlayNotice,
    /// The picker-only filter, choices, save, and dialog bars.
    Picker,
}

impl SectionId {
    /// The 13 drawable sections (D-8).
    pub const DRAWABLE: [SectionId; 13] = [
        SectionId::Window,
        SectionId::Sidebar,
        SectionId::SidebarHeading,
        SectionId::MainTabbar,
        SectionId::MainHeader,
        SectionId::MainPane,
        SectionId::MainStatus,
        SectionId::OverlayMenu,
        SectionId::OverlayInput,
        SectionId::OverlayPanel,
        SectionId::OverlayTooltip,
        SectionId::OverlayNotice,
        SectionId::Picker,
    ];

    /// The parent-only sections that have no direct draw site.
    pub const PARENT_ONLY: [SectionId; 2] = [SectionId::Main, SectionId::Overlay];

    /// Every section, drawable sections first.
    pub fn all() -> impl Iterator<Item = SectionId> {
        Self::DRAWABLE.into_iter().chain(Self::PARENT_ONLY)
    }
}

/// The resolved typed icon colours of one section (R-5).
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedIcons {
    /// The directory icon colour.
    pub dir: Rgba,
    /// The file icon colour.
    pub file: Rgba,
    /// The symbolic link icon colour.
    pub symlink: Rgba,
    /// The broken link icon colour.
    pub broken: Rgba,
    /// The sidebar icon colour.
    pub sidebar: Rgba,
}

impl ResolvedIcons {
    /// The colour of one icon class.
    ///
    /// Kinds other than `dir`, `file`, `symlink`, and `broken` use the `file`
    /// colour (R-5).
    pub fn colour_for(&self, class: &str) -> Rgba {
        match class {
            "dir" => self.dir,
            "symlink" => self.symlink,
            "broken" => self.broken,
            "sidebar" => self.sidebar,
            _ => self.file,
        }
    }
}

/// The resolved style of one theme section (design `Data and interfaces`).
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedSection {
    /// The background colour.
    pub bg: Rgba,
    /// The foreground colour.
    pub fg: Rgba,
    /// The muted foreground colour.
    pub muted: Rgba,
    /// The hidden-file foreground colour.
    pub hidden: Rgba,
    /// The accent colour.
    pub accent: Rgba,
    /// The danger colour.
    pub danger: Rgba,
    /// The built-in clear colour.
    pub clear: Rgba,
    /// The hover background colour.
    pub hover_bg: Rgba,
    /// The active background colour.
    pub active_bg: Rgba,
    /// The marked background colour.
    pub marked_bg: Rgba,
    /// The section opacity.
    pub opacity: f32,
    /// The corner radius.
    pub radius: Pixels,
    /// The body font.
    pub font: ResolvedFont,
    /// The small caption and badge font size.
    pub small_size: f32,
    /// The section heading font size.
    pub heading_size: f32,
    /// The icon glyph size.
    pub icon_size: f32,
    /// The typed icon colours.
    pub icons: ResolvedIcons,
    /// The border style.
    pub border: ResolvedBorder,
    /// The caret style.
    pub caret: ResolvedCaret,
    /// The separator style.
    pub separator: ResolvedSeparator,
    /// The panel shadow.
    pub shadow: ResolvedShadow,
}

/// The resolved body font of one section.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedFont {
    /// The font family name.
    pub family: Option<String>,
    /// The font size.
    pub size: f32,
    /// The font weight.
    pub weight: Option<f32>,
}

/// The resolved heading style of one flat surface (bridge only).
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

/// The resolved border style of one section.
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

/// The resolved caret style of one section.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedCaret {
    /// The caret colour.
    pub color: Rgba,
    /// The caret width.
    pub width: Pixels,
    /// The caret height.
    pub height: Pixels,
}

/// The resolved separator style of one section.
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

/// The resolved shadow of one section.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedShadow {
    /// The box shadows to draw, empty when no shadow draws.
    pub boxes: Vec<BoxShadow>,
}

/// The concrete section values before the final typed struct is built.
struct StyleValues {
    bg: Rgba,
    fg: Rgba,
    muted: Rgba,
    hidden: Rgba,
    accent: Rgba,
    danger: Rgba,
    hover_bg: Rgba,
    active_bg: Rgba,
    marked_bg: Rgba,
    border_color: Rgba,
    border_width: f32,
    focus_color: Rgba,
    focus_width: f32,
    radius: f32,
    opacity: f32,
    font_family: String,
    font_size: f32,
    font_weight: f32,
    icon_size: f32,
    small_size: f32,
    heading_size: f32,
    shadow: ShadowValues,
}

/// The concrete shadow values before box shadows are built.
#[derive(Clone, Debug)]
struct ShadowValues {
    color: String,
    offset_x: f32,
    offset_y: f32,
    blur: f32,
    spread: f32,
}

impl ShadowValues {
    fn from_overrides(value: Option<&ShadowOverrides>) -> Self {
        let mut shadow = Self {
            color: "#00000000".to_string(),
            offset_x: 0.0,
            offset_y: 0.0,
            blur: 0.0,
            spread: 0.0,
        };
        if let Some(value) = value {
            shadow.apply(value);
        }
        shadow
    }

    fn apply(&mut self, value: &ShadowOverrides) {
        if let Some(color) = &value.color {
            self.color = color.clone();
        }
        if let Some(offset_x) = value.offset_x {
            self.offset_x = offset_x;
        }
        if let Some(offset_y) = value.offset_y {
            self.offset_y = offset_y;
        }
        if let Some(blur) = value.blur {
            self.blur = blur;
        }
        if let Some(spread) = value.spread {
            self.spread = spread;
        }
    }
}

/// Replace one colour field when the style sets it.
fn set_colour(theme: &Theme, field: &mut Rgba, value: Option<&str>) {
    if let Some(value) = value {
        *field = colour::resolve(theme, value, *field);
    }
}

/// Replace one scalar field when the style sets it.
fn set_value<T>(field: &mut T, value: Option<T>) {
    if let Some(value) = value {
        *field = value;
    }
}

impl StyleValues {
    /// Build the preset base values before a preset section style applies.
    fn from_preset(theme: &Theme, preset: &Theme) -> Self {
        let palette = |name: &str| {
            theme
                .resolve_colour(&format!("palette.{name}"))
                .map(|value| colour::hex(&value))
                .unwrap_or(colour::CLEAR)
        };
        let muted = palette("muted");
        Self {
            bg: palette("bg"),
            fg: palette("fg"),
            muted,
            hidden: muted,
            accent: palette("accent"),
            danger: palette("danger"),
            hover_bg: palette("hover"),
            active_bg: palette("active"),
            marked_bg: palette("marked"),
            border_color: palette("border"),
            border_width: preset.metrics.border_width.unwrap_or(1.0),
            focus_color: palette("accent"),
            focus_width: preset.metrics.focus_width.unwrap_or(2.0),
            radius: 0.0,
            opacity: 1.0,
            font_family: preset
                .typography
                .family
                .clone()
                .unwrap_or_else(|| "monospace".to_string()),
            font_size: preset.typography.size.unwrap_or(13.0),
            font_weight: 400.0,
            icon_size: preset.icons.size.unwrap_or(13.0),
            small_size: preset.typography.small_size.unwrap_or(11.0),
            heading_size: preset.typography.heading_size.unwrap_or(11.0),
            shadow: ShadowValues::from_overrides(preset.metrics.shadow.as_ref()),
        }
    }

    /// Apply one section style over the current values.
    fn apply_section(&mut self, theme: &Theme, style: &SectionStyle) {
        set_colour(theme, &mut self.bg, style.bg.as_deref());
        set_colour(theme, &mut self.fg, style.fg.as_deref());
        set_colour(theme, &mut self.muted, style.muted.as_deref());
        set_colour(theme, &mut self.hidden, style.hidden.as_deref());
        set_colour(theme, &mut self.accent, style.accent.as_deref());
        set_colour(theme, &mut self.danger, style.danger.as_deref());
        set_colour(theme, &mut self.hover_bg, style.hover_bg.as_deref());
        set_colour(theme, &mut self.active_bg, style.active_bg.as_deref());
        set_colour(theme, &mut self.marked_bg, style.marked_bg.as_deref());
        set_colour(theme, &mut self.border_color, style.border_color.as_deref());
        set_colour(theme, &mut self.focus_color, style.focus_color.as_deref());
        set_value(&mut self.border_width, style.border_width);
        set_value(&mut self.focus_width, style.focus_width);
        set_value(&mut self.radius, style.radius);
        set_value(&mut self.opacity, style.opacity);
        set_value(&mut self.font_family, style.font_family.clone());
        set_value(&mut self.font_size, style.font_size);
        set_value(&mut self.font_weight, style.font_weight);
        set_value(&mut self.icon_size, style.icon_size);
        if let Some(value) = &style.shadow {
            self.shadow.apply(value);
        }
    }
    /// Apply the user base tokens over the preset section defaults.
    fn apply_base_tokens(&mut self, theme: &Theme, section: SectionId) {
        if let Some(value) = &theme.typography.family {
            self.font_family = value.clone();
        }
        if let Some(value) = theme.typography.size {
            self.font_size = value;
        }
        if let Some(value) = theme.typography.small_size {
            self.small_size = value;
        }
        if let Some(value) = theme.typography.heading_size {
            self.heading_size = value;
        }
        if let Some(value) = theme.metrics.border_width {
            self.border_width = value;
        }
        if let Some(value) = theme.metrics.focus_width {
            self.focus_width = value;
        }
        if let Some(value) = radius_metric(theme, section) {
            self.radius = value;
        }
        if let Some(value) = &theme.metrics.shadow {
            self.shadow.apply(value);
        }
        if let Some(value) = theme.icons.size {
            self.icon_size = value;
        }
    }
}

/// The `[metrics]` radius token that one section inherits.
fn radius_metric(theme: &Theme, section: SectionId) -> Option<f32> {
    match section {
        SectionId::Window
        | SectionId::MainTabbar
        | SectionId::MainHeader
        | SectionId::MainStatus => None,
        SectionId::Sidebar | SectionId::SidebarHeading | SectionId::Main | SectionId::MainPane => {
            theme.metrics.radius_row
        }
        SectionId::Overlay
        | SectionId::OverlayMenu
        | SectionId::OverlayInput
        | SectionId::OverlayPanel
        | SectionId::OverlayTooltip
        | SectionId::OverlayNotice => theme.metrics.radius_panel,
        SectionId::Picker => theme.metrics.radius_control,
    }
}

/// The per-section override arrays in `SectionId` order.
fn preset_sections(preset: &Theme) -> [&SectionStyle; 15] {
    [
        &preset.window,
        &preset.sidebar.base,
        &preset.sidebar.heading,
        &preset.main.base,
        &preset.main.tabbar,
        &preset.main.header,
        &preset.main.pane,
        &preset.main.status,
        &preset.overlay.base,
        &preset.overlay.menu,
        &preset.overlay.input,
        &preset.overlay.panel,
        &preset.overlay.tooltip,
        &preset.overlay.notice,
        &preset.picker,
    ]
}

/// The user override arrays in `SectionId` order.
fn user_section_arrays(theme: &Theme) -> [&SectionStyle; 15] {
    [
        &theme.window,
        &theme.sidebar.base,
        &theme.sidebar.heading,
        &theme.main.base,
        &theme.main.tabbar,
        &theme.main.header,
        &theme.main.pane,
        &theme.main.status,
        &theme.overlay.base,
        &theme.overlay.menu,
        &theme.overlay.input,
        &theme.overlay.panel,
        &theme.overlay.tooltip,
        &theme.overlay.notice,
        &theme.picker,
    ]
}

/// The inheritance chain of each section by `SectionId` index.
const USER_CHAINS: [&[usize]; 15] = [
    &[0],
    &[1],
    &[1, 2],
    &[3],
    &[3, 4],
    &[3, 5],
    &[3, 6],
    &[3, 7],
    &[8],
    &[8, 9],
    &[8, 10],
    &[8, 11],
    &[8, 12],
    &[8, 13],
    &[8, 10, 14],
];

/// The preset section style of one section.
fn preset_section(preset: &Theme, section: SectionId) -> &SectionStyle {
    preset_sections(preset)[section as usize]
}

/// The user section styles that apply to one section, parent first.
fn user_sections(theme: &Theme, section: SectionId) -> Vec<&SectionStyle> {
    let styles = user_section_arrays(theme);
    USER_CHAINS[section as usize]
        .iter()
        .map(|index| styles[*index])
        .collect()
}

/// Resolve the typed icon colours from the base `[icons]` tokens.
fn resolve_icons(theme: &Theme, preset: &Theme) -> ResolvedIcons {
    let icon = |own: Option<&str>, default: Option<&str>| {
        let value = own.or(default).unwrap_or("palette.fg");
        theme
            .resolve_colour(value)
            .map(|colour| colour::hex(&colour))
            .unwrap_or(colour::CLEAR)
    };
    ResolvedIcons {
        dir: icon(theme.icons.dir.as_deref(), preset.icons.dir.as_deref()),
        file: icon(theme.icons.file.as_deref(), preset.icons.file.as_deref()),
        symlink: icon(
            theme.icons.symlink.as_deref(),
            preset.icons.symlink.as_deref(),
        ),
        broken: icon(
            theme.icons.broken.as_deref(),
            preset.icons.broken.as_deref(),
        ),
        sidebar: icon(
            theme.icons.sidebar.as_deref(),
            preset.icons.sidebar.as_deref(),
        ),
    }
}

/// Resolve one section style from the theme and the active preset (R-1, R-2,
/// D-1, D-6).
///
/// The resolver applies the preset section defaults, then the user base
/// tokens, then the user parent section, then the user child section.
pub fn resolve_section(theme: &Theme, section: SectionId) -> ResolvedSection {
    let preset = Theme::preset(theme.mode);
    let mut values = StyleValues::from_preset(theme, &preset);
    values.apply_section(theme, preset_section(&preset, section));
    values.apply_base_tokens(theme, section);
    for style in user_sections(theme, section) {
        values.apply_section(theme, style);
    }
    build_section(theme, &preset, values)
}

/// Build the resolved font from concrete values.
fn build_font(values: &StyleValues) -> ResolvedFont {
    ResolvedFont {
        family: Some(values.font_family.clone()),
        size: values.font_size,
        weight: Some(values.font_weight),
    }
}

/// Build the resolved border from concrete values.
fn build_border(values: &StyleValues) -> ResolvedBorder {
    ResolvedBorder {
        color: values.border_color,
        width: px(values.border_width),
        focus_color: values.focus_color,
        focus_width: px(values.focus_width),
    }
}

/// Build the resolved caret from concrete values.
fn build_caret(values: &StyleValues, metrics: &LayoutMetrics) -> ResolvedCaret {
    ResolvedCaret {
        color: values.accent,
        width: metrics.caret_width,
        height: metrics.caret_height,
    }
}

/// Build the resolved separator from concrete values.
fn build_separator(values: &StyleValues, metrics: &LayoutMetrics) -> ResolvedSeparator {
    ResolvedSeparator {
        color: values.border_color,
        height: metrics.separator_height,
        margin_x: metrics.separator_margin_x,
        margin_y: metrics.separator_margin_y,
    }
}

/// Build the typed section from concrete values.
fn build_section(theme: &Theme, preset: &Theme, values: StyleValues) -> ResolvedSection {
    let metrics = LayoutMetrics::for_text_size(values.font_size);
    let icons = resolve_icons(theme, preset);
    let shadow = ResolvedShadow {
        boxes: colour::shadow_boxes(
            theme,
            &values.shadow.color,
            (values.shadow.offset_x, values.shadow.offset_y),
            (values.shadow.blur, values.shadow.spread),
        ),
    };
    ResolvedSection {
        bg: values.bg,
        fg: values.fg,
        muted: values.muted,
        hidden: values.hidden,
        accent: values.accent,
        danger: values.danger,
        clear: colour::CLEAR,
        hover_bg: values.hover_bg,
        active_bg: values.active_bg,
        marked_bg: values.marked_bg,
        opacity: values.opacity,
        radius: px(values.radius),
        font: build_font(&values),
        small_size: values.small_size,
        heading_size: values.heading_size,
        icon_size: values.icon_size,
        icons,
        border: build_border(&values),
        caret: build_caret(&values, &metrics),
        separator: build_separator(&values, &metrics),
        shadow,
    }
}

// ---------------------------------------------------------------------------
// Temporary flat-surface bridge (W3 to W5). W6 removes this block.
// ---------------------------------------------------------------------------

/// The concrete style of one named surface (old flat schema).
#[allow(deprecated)]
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

/// The resolved shape and spacing of one flat surface (bridge only).
#[allow(deprecated)]
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedShape {
    /// The layout metrics of the surface role.
    pub metrics: RoleMetrics,
    /// The icon glyph size.
    pub icon_size: f32,
}

impl Deref for ResolvedShape {
    type Target = RoleMetrics;

    fn deref(&self) -> &RoleMetrics {
        &self.metrics
    }
}

/// Map one old flat surface name to its section and layout role.
const BRIDGE_TARGETS: [(&str, SectionId, LayoutRole); 33] = [
    ("window", SectionId::Window, LayoutRole::Window),
    ("sidebar", SectionId::Sidebar, LayoutRole::Sidebar),
    ("pane", SectionId::MainPane, LayoutRole::Pane),
    ("pane_empty", SectionId::MainPane, LayoutRole::PaneEmpty),
    ("pane_header", SectionId::MainHeader, LayoutRole::PaneHeader),
    ("prompt", SectionId::MainStatus, LayoutRole::Prompt),
    ("tabbar", SectionId::MainTabbar, LayoutRole::Tabbar),
    ("status", SectionId::MainStatus, LayoutRole::Status),
    ("notices", SectionId::OverlayNotice, LayoutRole::Notices),
    ("hint", SectionId::OverlayPanel, LayoutRole::Hint),
    ("palette", SectionId::OverlayPanel, LayoutRole::Palette),
    (
        "favorite_files",
        SectionId::OverlayPanel,
        LayoutRole::FavoriteFiles,
    ),
    ("tasks", SectionId::OverlayPanel, LayoutRole::Tasks),
    ("history", SectionId::OverlayPanel, LayoutRole::History),
    (
        "properties",
        SectionId::OverlayPanel,
        LayoutRole::Properties,
    ),
    ("checksum", SectionId::OverlayPanel, LayoutRole::Checksum),
    ("menu", SectionId::OverlayMenu, LayoutRole::Menu),
    ("input", SectionId::OverlayInput, LayoutRole::Input),
    (
        "input_field",
        SectionId::OverlayInput,
        LayoutRole::InputField,
    ),
    (
        "search_field",
        SectionId::OverlayInput,
        LayoutRole::InputField,
    ),
    ("search_bar", SectionId::OverlayInput, LayoutRole::SearchBar),
    (
        "search_modal",
        SectionId::OverlayPanel,
        LayoutRole::SearchModal,
    ),
    ("drag", SectionId::MainPane, LayoutRole::Drag),
    ("picker_window", SectionId::Window, LayoutRole::PickerWindow),
    ("picker_path", SectionId::MainHeader, LayoutRole::PickerPath),
    (
        "picker_places",
        SectionId::Sidebar,
        LayoutRole::PickerPlaces,
    ),
    (
        "picker_entries",
        SectionId::MainPane,
        LayoutRole::PickerEntries,
    ),
    ("picker_filter", SectionId::Picker, LayoutRole::PickerFilter),
    (
        "picker_choices",
        SectionId::Picker,
        LayoutRole::PickerChoices,
    ),
    ("picker_save", SectionId::Picker, LayoutRole::PickerSave),
    (
        "picker_new_folder",
        SectionId::Picker,
        LayoutRole::PickerNewFolder,
    ),
    ("picker_dialog", SectionId::Picker, LayoutRole::PickerDialog),
    (
        "picker_messages",
        SectionId::OverlayNotice,
        LayoutRole::PickerMessages,
    ),
];

fn bridge_target(name: &str) -> (SectionId, LayoutRole) {
    BRIDGE_TARGETS
        .iter()
        .find(|(key, _, _)| *key == name)
        .map(|(_, section, role)| (*section, *role))
        .unwrap_or((SectionId::MainPane, LayoutRole::Panel))
}

/// The old floating surfaces that draw the global shadow.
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

/// True when a user section layer in the inheritance chain sets a shadow.
fn user_shadow_set(theme: &Theme, section: SectionId) -> bool {
    user_sections(theme, section)
        .iter()
        .any(|style| style.shadow.is_some())
}

/// Build the legacy icon map from the typed section icons.
fn bridge_icons(section: &ResolvedSection) -> BTreeMap<String, Rgba> {
    [
        ("dir", section.icons.dir),
        ("file", section.icons.file),
        ("symlink", section.icons.symlink),
        ("broken", section.icons.broken),
        ("sidebar", section.icons.sidebar),
    ]
    .into_iter()
    .map(|(class, colour)| (class.to_string(), colour))
    .collect()
}

/// Build the legacy heading style for one old surface name.
fn bridge_heading(
    theme: &Theme,
    name: &str,
    section: &ResolvedSection,
    metrics: &LayoutMetrics,
) -> ResolvedHeading {
    let sidebar_heading = matches!(name, "sidebar" | "picker_places");
    let heading = if sidebar_heading {
        resolve_section(theme, SectionId::SidebarHeading)
    } else {
        section.clone()
    };
    ResolvedHeading {
        size: heading.heading_size,
        color: if sidebar_heading {
            heading.fg
        } else {
            section.muted
        },
        margin_top: metrics.heading_margin_top,
        padding_top: metrics.heading_padding_top,
        border_color: heading.border.color,
        border_width: heading.border.width,
    }
}

/// Resolve one old flat surface name from the hierarchical resolver (bridge).
#[allow(deprecated)]
pub fn resolve(theme: &Theme, name: &str) -> ResolvedSurface {
    let (section_id, role_id) = bridge_target(name);
    let section = resolve_section(theme, section_id);
    let metrics = LayoutMetrics::for_text_size(section.font.size);
    let role = metrics.role(role_id);
    let heading = bridge_heading(theme, name, &section, &metrics);
    let shadow = if draws_shadow(name) || user_shadow_set(theme, section_id) {
        section.shadow.clone()
    } else {
        ResolvedShadow { boxes: Vec::new() }
    };
    let fg = if name == "prompt" {
        section.accent
    } else {
        section.fg
    };
    ResolvedSurface {
        bg: section.bg,
        fg,
        muted_fg: section.muted,
        accent: section.accent,
        rejected: section.danger,
        hidden_fg: section.hidden,
        hover_bg: section.hover_bg,
        active_bg: section.active_bg,
        marked_bg: section.marked_bg,
        opacity: section.opacity,
        icon: bridge_icons(&section),
        font: section.font,
        heading,
        border: section.border,
        radius: section.radius,
        shape: ResolvedShape {
            metrics: role,
            icon_size: section.icon_size,
        },
        caret: section.caret,
        separator: section.separator,
        shadow,
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use bower_config::ThemeMode;

    use super::*;

    fn theme(text: &str) -> Theme {
        Theme::from_text(Path::new("/tmp/theme-surface.toml"), text)
            .expect("the inline theme parses")
    }

    fn mode_hex(mode: ThemeMode, dark: &str, light: &str) -> Rgba {
        colour::hex(if mode == ThemeMode::Dark { dark } else { light })
    }

    #[test]
    fn every_section_resolves_a_complete_style() {
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            let theme = Theme::default().with_mode(mode);
            for section in SectionId::all() {
                let style = resolve_section(&theme, section);
                assert!(style.opacity > 0.0, "{section:?}");
                assert!(style.font.size > 0.0, "{section:?}");
                assert!(style.small_size > 0.0, "{section:?}");
                assert!(style.heading_size > 0.0, "{section:?}");
                assert!(style.icon_size > 0.0, "{section:?}");
                assert_eq!(style.clear, colour::CLEAR, "{section:?}");
            }
        }
    }

    #[test]
    fn the_presets_match_the_design_look() {
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            let theme = Theme::default().with_mode(mode);
            let window = resolve_section(&theme, SectionId::Window);
            assert_eq!(window.bg, mode_hex(mode, "#14161a", "#f6f7f9"));
            let sidebar = resolve_section(&theme, SectionId::Sidebar);
            assert_eq!(sidebar.bg, mode_hex(mode, "#0f1115", "#eceef2"));
            assert_eq!(sidebar.icon_size, 15.0);
            assert_eq!(sidebar.font.family.as_deref(), Some("monospace"));
            assert_eq!(sidebar.font.size, 13.0);
            assert_eq!(sidebar.small_size, 11.0);
            assert_eq!(sidebar.heading_size, 11.0);
            assert_eq!(sidebar.border.width, px(1.0));
            assert_eq!(sidebar.border.focus_width, px(2.0));
            for section in [
                SectionId::SidebarHeading,
                SectionId::MainHeader,
                SectionId::MainStatus,
            ] {
                let style = resolve_section(&theme, section);
                assert_eq!(style.fg, style.muted, "{section:?}");
            }
            assert_eq!(
                resolve_section(&theme, SectionId::MainTabbar).fg,
                mode_hex(mode, "#e8e6e3", "#1b1f24")
            );
            assert_eq!(window.icons.dir, window.accent);
            assert_eq!(window.icons.broken, window.danger);
        }
    }

    #[test]
    fn overlay_parent_values_reach_the_tooltip_child() {
        let theme = theme(
            "[overlay]\n\
             bg = \"#101112\"\n\
             radius = 6.0\n\
             opacity = 0.9\n\
             accent = \"#aabbcc\"\n\
             \n[overlay.tooltip]\n\
             opacity = 0.8\n",
        );
        let overlay = resolve_section(&theme, SectionId::Overlay);
        assert_eq!(overlay.bg, colour::hex("#101112"));
        assert_eq!(overlay.radius, px(6.0));
        assert!((overlay.opacity - 0.9).abs() < 0.001);
        let tooltip = resolve_section(&theme, SectionId::OverlayTooltip);
        assert_eq!(tooltip.bg, colour::hex("#101112"));
        assert_eq!(tooltip.radius, px(6.0));
        assert_eq!(tooltip.accent, colour::hex("#aabbcc"));
        assert!((tooltip.opacity - 0.8).abs() < 0.001);
        let menu = resolve_section(&theme, SectionId::OverlayMenu);
        assert_eq!(menu.bg, colour::hex("#101112"));
        assert_eq!(menu.radius, px(6.0));
        assert!((menu.opacity - 0.9).abs() < 0.001);
    }

    #[test]
    fn main_parent_values_reach_the_pane_child() {
        let theme = theme(
            "[main]\n\
             bg = \"#202122\"\n\
             radius = 4.0\n\
             font_family = \"Iosevka\"\n\
             font_size = 15.0\n\
             \n[main.pane]\n\
             fg = \"#303132\"\n",
        );
        let pane = resolve_section(&theme, SectionId::MainPane);
        assert_eq!(pane.bg, colour::hex("#202122"));
        assert_eq!(pane.fg, colour::hex("#303132"));
        assert_eq!(pane.radius, px(4.0));
        assert_eq!(pane.font.family.as_deref(), Some("Iosevka"));
        assert_eq!(pane.font.size, 15.0);
        let header = resolve_section(&theme, SectionId::MainHeader);
        assert_eq!(header.bg, colour::hex("#202122"));
        assert_eq!(header.radius, px(4.0));
        assert_eq!(header.font.family.as_deref(), Some("Iosevka"));
        assert_eq!(header.font.size, 15.0);
        assert_ne!(header.fg, pane.fg);
    }

    #[test]
    fn sidebar_parent_values_reach_the_heading_child() {
        let theme = theme(
            "[sidebar]\n\
             bg = \"#111213\"\n\
             radius = 3.0\n\
             font_family = \"Fira Code\"\n\
             font_size = 14.0\n\
             icon_size = 16.0\n\
             \n[sidebar.heading]\n\
             fg = \"#404142\"\n\
             font_size = 10.0\n",
        );
        let sidebar = resolve_section(&theme, SectionId::Sidebar);
        assert_eq!(sidebar.bg, colour::hex("#111213"));
        assert_eq!(sidebar.icon_size, 16.0);
        let heading = resolve_section(&theme, SectionId::SidebarHeading);
        assert_eq!(heading.bg, colour::hex("#111213"));
        assert_eq!(heading.fg, colour::hex("#404142"));
        assert_eq!(heading.radius, px(3.0));
        assert_eq!(heading.font.family.as_deref(), Some("Fira Code"));
        assert_eq!(heading.font.size, 10.0);
        assert_eq!(heading.icon_size, 16.0);
    }

    #[test]
    fn parent_only_sections_flow_through_their_children() {
        let theme = theme(
            "[sidebar]\nbg = \"#111111\"\n\
             \n[main]\nbg = \"#222222\"\n\
             \n[overlay]\nopacity = 0.5\n",
        );
        let sidebar = resolve_section(&theme, SectionId::Sidebar);
        assert_eq!(sidebar.bg, colour::hex("#111111"));
        assert_eq!(
            resolve_section(&theme, SectionId::SidebarHeading).bg,
            sidebar.bg
        );
        let main = resolve_section(&theme, SectionId::Main);
        assert_eq!(main.bg, colour::hex("#222222"));
        for child in [
            SectionId::MainTabbar,
            SectionId::MainHeader,
            SectionId::MainPane,
            SectionId::MainStatus,
        ] {
            assert_eq!(
                resolve_section(&theme, child).bg,
                main.bg,
                "{child:?} inherits Main"
            );
        }
        let overlay = resolve_section(&theme, SectionId::Overlay);
        assert!((overlay.opacity - 0.5).abs() < 0.001);
        for child in [
            SectionId::OverlayMenu,
            SectionId::OverlayInput,
            SectionId::OverlayPanel,
            SectionId::OverlayTooltip,
            SectionId::OverlayNotice,
        ] {
            assert!(
                (resolve_section(&theme, child).opacity - overlay.opacity).abs() < 0.001,
                "{child:?} inherits Overlay"
            );
        }
        assert!(!SectionId::DRAWABLE.contains(&SectionId::Main));
        assert!(!SectionId::DRAWABLE.contains(&SectionId::Overlay));
        assert_eq!(SectionId::DRAWABLE.len(), 13);
    }

    #[test]
    fn picker_inherits_overlay_input_parent() {
        let theme = theme(
            "[overlay]\nradius = 5.0\nopacity = 0.8\n\
             \n[overlay.input]\nborder_color = \"#102030\"\n\
             \n[picker]\nbg = \"#405060\"\n",
        );
        let picker = resolve_section(&theme, SectionId::Picker);
        assert_eq!(picker.bg, colour::hex("#405060"));
        assert_eq!(picker.radius, px(5.0));
        assert!((picker.opacity - 0.8).abs() < 0.001);
        assert_eq!(picker.border.color, colour::hex("#102030"));
    }

    #[test]
    fn typography_base_tokens_flow_to_every_section() {
        let theme = theme(
            "[typography]\n\
             family = \"JetBrains Mono\"\n\
             size = 14.0\n\
             small_size = 10.0\n\
             heading_size = 12.0\n\
             \n[main.pane]\n\
             font_size = 15.0\n",
        );
        for section in SectionId::all() {
            let style = resolve_section(&theme, section);
            assert_eq!(
                style.font.family.as_deref(),
                Some("JetBrains Mono"),
                "{section:?}"
            );
            assert_eq!(style.small_size, 10.0, "{section:?}");
            assert_eq!(style.heading_size, 12.0, "{section:?}");
            let expected_size = if section == SectionId::MainPane {
                15.0
            } else {
                14.0
            };
            assert_eq!(style.font.size, expected_size, "{section:?}");
        }
    }

    #[test]
    fn icons_base_tokens_and_section_size_override_apply() {
        let theme = theme(
            "[icons]\n\
             size = 14.0\n\
             dir = \"#010203\"\n\
             sidebar = \"#abcdef\"\n\
             \n[sidebar]\n\
             icon_size = 16.0\n",
        );
        let window = resolve_section(&theme, SectionId::Window);
        assert_eq!(window.icon_size, 14.0);
        assert_eq!(window.icons.dir, colour::hex("#010203"));
        assert_eq!(window.icons.sidebar, colour::hex("#abcdef"));
        assert_eq!(
            window.icons.colour_for("socket"),
            window.icons.file,
            "unknown kinds use the file colour"
        );
        let sidebar = resolve_section(&theme, SectionId::Sidebar);
        assert_eq!(sidebar.icon_size, 16.0);
        let heading = resolve_section(&theme, SectionId::SidebarHeading);
        assert_eq!(heading.icon_size, 16.0);
    }

    #[test]
    fn palette_references_resolve_consistently_everywhere() {
        let theme = theme(
            "[palette]\naccent = \"#123456\"\n\
             \n[sidebar.heading]\nfg = \"palette.accent\"\n\
             \n[overlay.menu]\nborder_color = \"palette.accent\"\n",
        );
        let accent = colour::hex("#123456");
        assert_eq!(resolve_section(&theme, SectionId::Window).accent, accent);
        assert_eq!(resolve_section(&theme, SectionId::Sidebar).accent, accent);
        assert_eq!(
            resolve_section(&theme, SectionId::SidebarHeading).fg,
            accent
        );
        assert_eq!(
            resolve_section(&theme, SectionId::OverlayMenu).border.color,
            accent
        );
        assert_eq!(resolve_section(&theme, SectionId::Picker).accent, accent);
    }

    #[test]
    fn shadows_merge_metrics_parent_and_child() {
        let theme = theme(
            "[metrics.shadow]\n\
             color = \"#11223380\"\n\
             offset_x = 2.0\n\
             offset_y = 4.0\n\
             blur = 8.0\n\
             spread = 1.0\n\
             \n[overlay]\nshadow = { blur = 10.0 }\n\
             \n[overlay.tooltip]\nshadow = { color = \"#44556680\" }\n",
        );
        let window = resolve_section(&theme, SectionId::Window);
        assert_eq!(window.shadow.boxes.len(), 1);
        let menu = resolve_section(&theme, SectionId::OverlayMenu);
        assert_eq!(menu.shadow.boxes.len(), 1);
        assert_eq!(menu.shadow.boxes[0].color, colour::hex("#11223380").into());
        assert_eq!(menu.shadow.boxes[0].blur_radius, px(10.0));
        let tooltip = resolve_section(&theme, SectionId::OverlayTooltip);
        assert_eq!(tooltip.shadow.boxes.len(), 1);
        assert_eq!(
            tooltip.shadow.boxes[0].color,
            colour::hex("#44556680").into()
        );
        assert_eq!(tooltip.shadow.boxes[0].blur_radius, px(10.0));
        assert_eq!(
            tooltip.shadow.boxes[0].offset,
            crate::gpui_prelude::point(px(2.0), px(4.0))
        );
    }

    #[test]
    fn a_clear_section_shadow_draws_no_box() {
        let theme = theme(
            "[metrics.shadow]\ncolor = \"#11223380\"\noffset_y = 2.0\n\
             \n[window]\nshadow = { color = \"#00000000\" }\n",
        );
        assert!(
            resolve_section(&theme, SectionId::Window)
                .shadow
                .boxes
                .is_empty()
        );
        assert_eq!(resolve_section(&theme, SectionId::Window).opacity, 1.0);
    }

    #[test]
    fn section_colours_accept_hex_and_palette_references() {
        let theme = theme(
            "[palette]\naccent = \"#abcdef\"\n\
             \n[sidebar]\n\
             bg = \"#010203\"\n\
             fg = \"palette.fg\"\n\
             muted = \"palette.muted\"\n\
             hidden = \"palette.muted\"\n\
             accent = \"palette.accent\"\n\
             danger = \"palette.danger\"\n",
        );
        let sidebar = resolve_section(&theme, SectionId::Sidebar);
        assert_eq!(sidebar.bg, colour::hex("#010203"));
        assert_eq!(sidebar.fg, colour::hex("#e8e6e3"));
        assert_eq!(sidebar.muted, colour::hex("#9aa0a6"));
        assert_eq!(sidebar.hidden, colour::hex("#9aa0a6"));
        assert_eq!(sidebar.accent, colour::hex("#abcdef"));
        assert_eq!(sidebar.danger, colour::hex("#f07178"));
    }

    #[test]
    fn the_bridge_maps_old_surface_names_to_sections_and_layout() {
        let theme = Theme::default();
        let sidebar = resolve(&theme, "sidebar");
        let section = resolve_section(&theme, SectionId::Sidebar);
        assert_eq!(sidebar.bg, section.bg);
        assert_eq!(sidebar.fg, section.fg);
        assert_eq!(sidebar.muted_fg, section.muted);
        assert_eq!(sidebar.shape.icon_size, section.icon_size);
        assert_eq!(sidebar.shape.padding_x, px(8.0));
        assert_eq!(sidebar.shape.padding_y, px(6.0));
        assert_eq!(sidebar.shape.width_share, 0.0);

        let drag = resolve(&theme, "drag");
        let pane = resolve_section(&theme, SectionId::MainPane);
        assert_eq!(drag.rejected, pane.danger);
        assert_eq!(drag.marked_bg, pane.marked_bg);
        assert_eq!(drag.accent, pane.accent);

        let palette = resolve(&theme, "palette");
        assert_eq!(palette.shape.padding_x, px(8.0));
        assert!((palette.shape.width_share - 0.55).abs() < 0.001);
        assert_eq!(
            palette.separator.height,
            LayoutMetrics::for_text_size(palette.font.size).separator_height
        );

        let menu = resolve(&theme, "menu");
        assert_eq!(menu.shape.min_width, px(220.0));
        assert_eq!(menu.separator.margin_x, px(4.0));
        assert_eq!(menu.separator.margin_y, px(2.0));

        let tasks = resolve(&theme, "tasks");
        assert_eq!(tasks.shape.padding_x, px(16.0));
        assert!((tasks.shape.width_share - 0.30).abs() < 0.001);

        let picker_places = resolve(&theme, "picker_places");
        assert_eq!(picker_places.shape.icon_width, px(18.0));
        assert!((picker_places.shape.width_share - 0.18).abs() < 0.001);
    }

    #[test]
    fn the_bridge_keeps_global_shadow_on_floating_surfaces_only() {
        let global = theme(
            "[metrics.shadow]\ncolor = \"#11223380\"\noffset_x = 2.0\noffset_y = 4.0\nblur = 8.0\nspread = 1.0\n",
        );
        let palette = resolve(&global, "palette");
        assert_eq!(palette.shadow.boxes.len(), 1);
        assert_eq!(
            palette.shadow.boxes[0].color,
            colour::hex("#11223380").into()
        );
        assert_eq!(palette.shadow.boxes[0].blur_radius, px(8.0));
        assert_eq!(palette.shadow.boxes[0].spread_radius, px(1.0));
        assert!(resolve(&global, "window").shadow.boxes.is_empty());
        assert!(resolve(&global, "pane").shadow.boxes.is_empty());
        assert!(resolve(&global, "status").shadow.boxes.is_empty());

        let explicit = theme(
            "[metrics.shadow]\ncolor = \"#11223380\"\noffset_y = 2.0\n\
             \n[window]\nshadow = { color = \"#44556680\" }\n",
        );
        let window = resolve(&explicit, "window");
        assert_eq!(window.shadow.boxes.len(), 1);
        assert_eq!(
            window.shadow.boxes[0].color,
            colour::hex("#44556680").into()
        );
    }

    #[test]
    fn the_bridge_preserves_prompt_accent_and_sidebar_heading_look() {
        let theme = Theme::default();
        let prompt = resolve(&theme, "prompt");
        let status = resolve_section(&theme, SectionId::MainStatus);
        assert_eq!(prompt.fg, status.accent);
        assert_eq!(prompt.shape.height, px(20.0));
        assert_eq!(prompt.shape.padding_x, px(8.0));

        let sidebar = resolve(&theme, "sidebar");
        let heading = resolve_section(&theme, SectionId::SidebarHeading);
        assert_eq!(sidebar.heading.size, heading.heading_size);
        assert_eq!(sidebar.heading.color, heading.fg);
        assert_eq!(sidebar.heading.margin_top, px(4.0));
        assert_eq!(sidebar.heading.padding_top, px(6.0));
        assert_eq!(sidebar.heading.border_width, px(1.0));
    }
}
