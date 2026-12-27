//! The hierarchical schema of `theme.toml` (R-1, R-2, R-3).
//!
//! `theme.toml` is a pure override layer over one built-in Dark or Light
//! preset (D-4). Every field is optional. The preset fills every value that
//! the file leaves out.

use std::path::Path;

use serde::Deserialize;
use toml_edit::{ImDocument, TableLike};

use crate::config::ThemeMode;
use crate::defaults;
use crate::error::ConfigError;

/// The optional overrides of `theme.toml` over the active preset.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Theme {
    /// The active preset mode. It comes from `general.theme` in `config.toml`.
    #[serde(skip)]
    pub mode: ThemeMode,
    /// The palette colour overrides.
    pub palette: PaletteOverrides,
    /// The app-wide typography overrides.
    pub typography: TypographyOverrides,
    /// The shared metrics overrides.
    pub metrics: MetricsOverrides,
    /// The icon overrides.
    pub icons: IconOverrides,
    /// The `[window]` section overrides.
    pub window: SectionStyle,
    /// The `[sidebar]` section and `[sidebar.heading]` overrides.
    pub sidebar: SidebarTheme,
    /// The `[main]` section and its child section overrides.
    pub main: MainTheme,
    /// The `[overlay]` section and its child section overrides.
    pub overlay: OverlayTheme,
    /// The `[picker]` section overrides.
    pub picker: SectionStyle,
}

/// The ten palette colour overrides.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PaletteOverrides {
    /// The window background colour.
    pub bg: Option<String>,
    /// The surface background colour.
    pub surface: Option<String>,
    /// The foreground colour.
    pub fg: Option<String>,
    /// The muted foreground colour.
    pub muted: Option<String>,
    /// The accent colour.
    pub accent: Option<String>,
    /// The danger colour.
    pub danger: Option<String>,
    /// The hover background colour.
    pub hover: Option<String>,
    /// The active background colour.
    pub active: Option<String>,
    /// The marked background colour.
    pub marked: Option<String>,
    /// The border colour.
    pub border: Option<String>,
}

/// The app-wide typography overrides.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TypographyOverrides {
    /// The font family name.
    pub family: Option<String>,
    /// The body font size.
    pub size: Option<f32>,
    /// The small caption and badge font size.
    pub small_size: Option<f32>,
    /// The section heading font size.
    pub heading_size: Option<f32>,
}

/// The shared metric overrides.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MetricsOverrides {
    /// The normal border width.
    pub border_width: Option<f32>,
    /// The focus and active marker width.
    pub focus_width: Option<f32>,
    /// The radius of a floating panel.
    pub radius_panel: Option<f32>,
    /// The radius of a control.
    pub radius_control: Option<f32>,
    /// The radius of a row.
    pub radius_row: Option<f32>,
    /// The shadow of a floating panel.
    pub shadow: Option<ShadowOverrides>,
}

/// The icon overrides.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct IconOverrides {
    /// The default icon size.
    pub size: Option<f32>,
    /// The directory icon colour.
    pub dir: Option<String>,
    /// The file icon colour.
    pub file: Option<String>,
    /// The symbolic link icon colour.
    pub symlink: Option<String>,
    /// The broken link icon colour.
    pub broken: Option<String>,
    /// The sidebar icon colour.
    pub sidebar: Option<String>,
}

/// The style overrides of one section.
///
/// This is a leaf struct. It uses serde's `deny_unknown_fields` when it is a
/// direct field and the `toml_edit` allowlist when it is flattened (N-3).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SectionStyle {
    /// The background colour.
    pub bg: Option<String>,
    /// The foreground colour.
    pub fg: Option<String>,
    /// The muted foreground colour.
    pub muted: Option<String>,
    /// The hidden-file foreground colour.
    pub hidden: Option<String>,
    /// The accent colour.
    pub accent: Option<String>,
    /// The danger colour.
    pub danger: Option<String>,
    /// The hover background colour.
    pub hover_bg: Option<String>,
    /// The active background colour.
    pub active_bg: Option<String>,
    /// The marked background colour.
    pub marked_bg: Option<String>,
    /// The border colour.
    pub border_color: Option<String>,
    /// The border width.
    pub border_width: Option<f32>,
    /// The focus and active marker colour.
    pub focus_color: Option<String>,
    /// The focus and active marker width.
    pub focus_width: Option<f32>,
    /// The corner radius.
    pub radius: Option<f32>,
    /// The opacity between 0 and 1.
    pub opacity: Option<f32>,
    /// The font family name.
    pub font_family: Option<String>,
    /// The font size.
    pub font_size: Option<f32>,
    /// The font weight.
    pub font_weight: Option<f32>,
    /// The icon size.
    pub icon_size: Option<f32>,
    /// The shadow overrides.
    pub shadow: Option<ShadowOverrides>,
}

/// The shadow overrides of one section or of `[metrics.shadow]`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ShadowOverrides {
    /// The shadow colour, as a hex colour or a palette reference.
    pub color: Option<String>,
    /// The horizontal offset.
    pub offset_x: Option<f32>,
    /// The vertical offset.
    pub offset_y: Option<f32>,
    /// The blur radius.
    pub blur: Option<f32>,
    /// The spread radius.
    pub spread: Option<f32>,
}

/// The `[sidebar]` section and its `[sidebar.heading]` child.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct SidebarTheme {
    /// The shared sidebar section values. The flattened keys use the allowlist.
    #[serde(flatten)]
    pub base: SectionStyle,
    /// The `[sidebar.heading]` overrides.
    pub heading: SectionStyle,
}

/// The `[main]` section and its child sections.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct MainTheme {
    /// The shared main section values. The flattened keys use the allowlist.
    #[serde(flatten)]
    pub base: SectionStyle,
    /// The `[main.tabbar]` overrides.
    pub tabbar: SectionStyle,
    /// The `[main.header]` overrides.
    pub header: SectionStyle,
    /// The `[main.pane]` overrides.
    pub pane: SectionStyle,
    /// The `[main.status]` overrides.
    pub status: SectionStyle,
}

/// The `[overlay]` section and its child sections.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct OverlayTheme {
    /// The shared overlay section values. The flattened keys use the allowlist.
    #[serde(flatten)]
    pub base: SectionStyle,
    /// The `[overlay.menu]` overrides.
    pub menu: SectionStyle,
    /// The `[overlay.input]` overrides.
    pub input: SectionStyle,
    /// The `[overlay.panel]` overrides.
    pub panel: SectionStyle,
    /// The `[overlay.tooltip]` overrides.
    pub tooltip: SectionStyle,
    /// The `[overlay.notice]` overrides.
    pub notice: SectionStyle,
}

/// The section keys that the flattened group tables accept (N-3).
const SECTION_STYLE_KEYS: [&str; 20] = [
    "bg",
    "fg",
    "muted",
    "hidden",
    "accent",
    "danger",
    "hover_bg",
    "active_bg",
    "marked_bg",
    "border_color",
    "border_width",
    "focus_color",
    "focus_width",
    "radius",
    "opacity",
    "font_family",
    "font_size",
    "font_weight",
    "icon_size",
    "shadow",
];

/// The ten palette colour names (A-3).
const PALETTE_NAMES: [&str; 10] = [
    "bg", "surface", "fg", "muted", "accent", "danger", "hover", "active", "marked", "border",
];

/// The removed top-level tables and their replacements (A-5).
const LEGACY_TABLES: [(&str, &str); 8] = [
    (
        "region",
        "the [region] table was removed. Use the named sections [window], [sidebar], [main.*], [overlay.*], and [picker], and palette.border for the border colour",
    ),
    (
        "row",
        "the [row] table was removed. Use palette tokens and section fields: row.name -> fg, row.meta -> muted, row.hidden -> hidden, row.hover_bg -> hover_bg, row.cursor_bg -> active_bg, and row.marked_bg -> marked_bg",
    ),
    ("icon", "the [icon] table was renamed to [icons]"),
    ("text", "the [text] table was renamed to [typography]"),
    (
        "border",
        "the [border] table moved to [metrics]: border.width -> metrics.border_width and border.focus_width -> metrics.focus_width",
    ),
    (
        "radius",
        "the [radius] table moved to [metrics]: radius.panel -> metrics.radius_panel, radius.control -> metrics.radius_control, and radius.row -> metrics.radius_row",
    ),
    ("shadow", "the [shadow] table moved to [metrics.shadow]"),
    (
        "surface",
        "the [surface.*] tables were removed. Use the named sections [window], [sidebar], [sidebar.heading], [main.*], [overlay.*], and [picker]",
    ),
];

/// The removed palette keys and their replacements (A-5).
const LEGACY_PALETTE_KEYS: [(&str, &str); 4] = [
    ("sidebar", "renamed to palette.surface"),
    ("cursor", "renamed to palette.active"),
    ("rejected", "renamed to palette.danger"),
    (
        "transparent",
        "was removed. Use the built-in clear colour and delete this key",
    ),
];

/// The flattened group tables and their child section keys (N-3).
const GROUP_CHILDREN: [(&str, &[&str]); 3] = [
    ("sidebar", &["heading"]),
    ("main", &["tabbar", "header", "pane", "status"]),
    ("overlay", &["menu", "input", "panel", "tooltip", "notice"]),
];

impl PaletteOverrides {
    /// One palette colour override by its token name.
    fn get(&self, name: &str) -> Option<&str> {
        let entries = [
            ("bg", self.bg.as_deref()),
            ("surface", self.surface.as_deref()),
            ("fg", self.fg.as_deref()),
            ("muted", self.muted.as_deref()),
            ("accent", self.accent.as_deref()),
            ("danger", self.danger.as_deref()),
            ("hover", self.hover.as_deref()),
            ("active", self.active.as_deref()),
            ("marked", self.marked.as_deref()),
            ("border", self.border.as_deref()),
        ];
        entries
            .into_iter()
            .find(|(key, _)| *key == name)
            .and_then(|(_, value)| value)
    }
}

/// The built-in palette of one mode (D-5).
fn preset_palette(mode: ThemeMode) -> PaletteOverrides {
    let values = match mode {
        ThemeMode::Dark => [
            "#14161a", "#0f1115", "#e8e6e3", "#9aa0a6", "#d7a86e", "#f07178", "#1b1e24", "#382f24",
            "#2a2f37", "#343a42",
        ],
        ThemeMode::Light => [
            "#f6f7f9", "#eceef2", "#1b1f24", "#57606a", "#7a5200", "#a40e26", "#e6e9ef", "#d8dee6",
            "#f0e2bf", "#c4c9d1",
        ],
    };
    let colour = |index: usize| Some(values[index].to_string());
    PaletteOverrides {
        bg: colour(0),
        surface: colour(1),
        fg: colour(2),
        muted: colour(3),
        accent: colour(4),
        danger: colour(5),
        hover: colour(6),
        active: colour(7),
        marked: colour(8),
        border: colour(9),
    }
}

/// The section paths and styles of one theme, in hierarchy order.
fn theme_sections(theme: &Theme) -> [(&'static [&'static str], &SectionStyle); 15] {
    [
        (&["window"], &theme.window),
        (&["sidebar"], &theme.sidebar.base),
        (&["sidebar", "heading"], &theme.sidebar.heading),
        (&["main"], &theme.main.base),
        (&["main", "tabbar"], &theme.main.tabbar),
        (&["main", "header"], &theme.main.header),
        (&["main", "pane"], &theme.main.pane),
        (&["main", "status"], &theme.main.status),
        (&["overlay"], &theme.overlay.base),
        (&["overlay", "menu"], &theme.overlay.menu),
        (&["overlay", "input"], &theme.overlay.input),
        (&["overlay", "panel"], &theme.overlay.panel),
        (&["overlay", "tooltip"], &theme.overlay.tooltip),
        (&["overlay", "notice"], &theme.overlay.notice),
        (&["picker"], &theme.picker),
    ]
}

/// The colour fields of one section.
fn section_colours(style: &SectionStyle) -> [(&'static str, Option<&str>); 11] {
    [
        ("bg", style.bg.as_deref()),
        ("fg", style.fg.as_deref()),
        ("muted", style.muted.as_deref()),
        ("hidden", style.hidden.as_deref()),
        ("accent", style.accent.as_deref()),
        ("danger", style.danger.as_deref()),
        ("hover_bg", style.hover_bg.as_deref()),
        ("active_bg", style.active_bg.as_deref()),
        ("marked_bg", style.marked_bg.as_deref()),
        ("border_color", style.border_color.as_deref()),
        ("focus_color", style.focus_color.as_deref()),
    ]
}

/// The non-negative number fields of one section.
fn section_non_negative(style: &SectionStyle) -> [(&'static str, Option<f32>); 3] {
    [
        ("border_width", style.border_width),
        ("focus_width", style.focus_width),
        ("radius", style.radius),
    ]
}

/// The positive number fields of one section.
fn section_positive(style: &SectionStyle) -> [(&'static str, Option<f32>); 3] {
    [
        ("font_size", style.font_size),
        ("font_weight", style.font_weight),
        ("icon_size", style.icon_size),
    ]
}

/// The default shadow: no visible shadow.
fn default_shadow() -> ShadowOverrides {
    ShadowOverrides {
        color: Some("#00000000".to_string()),
        offset_x: Some(0.0),
        offset_y: Some(0.0),
        blur: Some(0.0),
        spread: Some(0.0),
    }
}

/// The base section style of a preset.
fn preset_base_section() -> SectionStyle {
    SectionStyle {
        bg: Some("palette.bg".to_string()),
        fg: Some("palette.fg".to_string()),
        muted: Some("palette.muted".to_string()),
        hidden: Some("palette.muted".to_string()),
        accent: Some("palette.accent".to_string()),
        danger: Some("palette.danger".to_string()),
        hover_bg: Some("palette.hover".to_string()),
        active_bg: Some("palette.active".to_string()),
        marked_bg: Some("palette.marked".to_string()),
        border_color: Some("palette.border".to_string()),
        border_width: Some(1.0),
        focus_color: Some("palette.accent".to_string()),
        focus_width: Some(2.0),
        radius: Some(0.0),
        opacity: Some(1.0),
        font_family: Some("monospace".to_string()),
        font_size: Some(13.0),
        font_weight: Some(400.0),
        icon_size: Some(13.0),
        shadow: Some(default_shadow()),
    }
}

/// Build the `[sidebar]` section and its heading child of a preset.
fn preset_sidebar() -> SidebarTheme {
    let mut base = preset_base_section();
    base.bg = Some("palette.surface".to_string());
    base.icon_size = Some(15.0);
    let mut heading = base.clone();
    heading.fg = Some("palette.muted".to_string());
    SidebarTheme { base, heading }
}

/// Build the `[main]` section family of a preset.
fn preset_main() -> MainTheme {
    let base = preset_base_section();
    let mut header = base.clone();
    header.fg = Some("palette.muted".to_string());
    let mut status = base.clone();
    status.fg = Some("palette.muted".to_string());
    MainTheme {
        base: base.clone(),
        tabbar: base.clone(),
        header,
        pane: base,
        status,
    }
}

/// Build the `[overlay]` section family of a preset.
fn preset_overlay() -> OverlayTheme {
    let base = preset_base_section();
    OverlayTheme {
        base: base.clone(),
        menu: base.clone(),
        input: base.clone(),
        panel: base.clone(),
        tooltip: base.clone(),
        notice: base,
    }
}

/// The default typography of a preset (A-9).
fn preset_typography() -> TypographyOverrides {
    TypographyOverrides {
        family: Some("monospace".to_string()),
        size: Some(13.0),
        small_size: Some(11.0),
        heading_size: Some(11.0),
    }
}

/// The default metrics of a preset.
fn preset_metrics() -> MetricsOverrides {
    MetricsOverrides {
        border_width: Some(1.0),
        focus_width: Some(2.0),
        radius_panel: Some(0.0),
        radius_control: Some(0.0),
        radius_row: Some(0.0),
        shadow: Some(default_shadow()),
    }
}

/// The default icons of a preset.
fn preset_icons() -> IconOverrides {
    IconOverrides {
        size: Some(13.0),
        dir: Some("palette.accent".to_string()),
        file: Some("palette.fg".to_string()),
        symlink: Some("palette.muted".to_string()),
        broken: Some("palette.danger".to_string()),
        sidebar: Some("palette.muted".to_string()),
    }
}

impl Theme {
    /// Read the theme file. A missing file gives the default overrides.
    pub fn from_path(path: &Path) -> Result<Self, ConfigError> {
        let text = crate::read_or_default(path, defaults::THEME_TEXT)?;
        Self::from_text(path, &text)
    }

    /// Read one theme text and reject legacy keys, unknown keys, and bad
    /// values.
    pub fn from_text(path: &Path, text: &str) -> Result<Self, ConfigError> {
        let doc = ImDocument::parse(text).ok();
        let source = Source::new(path, text, doc.as_ref());
        source.precheck()?;
        let value: Self = match toml::from_str(text) {
            Ok(value) => value,
            Err(error) => return Err(theme_serde_error(path, text, &error, doc.as_ref())),
        };
        value.validate_with(&source)?;
        Ok(value)
    }

    /// Reject a bad colour, a bad number, and a dangling palette reference.
    pub fn validate(&self, path: &Path, text: &str) -> Result<(), ConfigError> {
        let doc = ImDocument::parse(text).ok();
        let source = Source::new(path, text, doc.as_ref());
        source.precheck()?;
        self.validate_with(&source)
    }

    /// Return this theme with the given active preset mode.
    pub fn with_mode(mut self, mode: ThemeMode) -> Self {
        self.mode = mode;
        self
    }

    /// Build a complete built-in preset for one mode.
    pub fn preset(mode: ThemeMode) -> Self {
        Self {
            mode,
            palette: preset_palette(mode),
            typography: preset_typography(),
            metrics: preset_metrics(),
            icons: preset_icons(),
            window: preset_base_section(),
            sidebar: preset_sidebar(),
            main: preset_main(),
            overlay: preset_overlay(),
            picker: preset_base_section(),
        }
    }

    /// Resolve a hex colour or a `"palette.<name>"` reference.
    ///
    /// A user palette override wins over the active preset palette.
    pub fn resolve_colour(&self, value: &str) -> Option<String> {
        if is_hex(value) {
            return Some(value.to_string());
        }
        let name = value.strip_prefix("palette.")?;
        if let Some(colour) = self.palette.get(name) {
            return Some(colour.to_string());
        }
        preset_palette(self.mode).get(name).map(str::to_string)
    }

    fn validate_with(&self, source: &Source<'_>) -> Result<(), ConfigError> {
        self.validate_palette(source)?;
        self.validate_typography(source)?;
        self.validate_metrics(source)?;
        self.validate_icons(source)?;
        self.validate_sections(source)
    }

    fn validate_palette(&self, source: &Source<'_>) -> Result<(), ConfigError> {
        for name in PALETTE_NAMES {
            let Some(value) = self.palette.get(name) else {
                continue;
            };
            let segments = ["palette", name];
            if is_hex(value) {
                continue;
            }
            let detail = if value.starts_with("palette.") {
                format!(
                    "must be a hex colour; palette entries cannot reference another palette entry: {value}"
                )
            } else {
                format!("is not a hex colour: {value}")
            };
            return Err(source.field_error(&segments, detail));
        }
        Ok(())
    }

    fn validate_typography(&self, source: &Source<'_>) -> Result<(), ConfigError> {
        if let Some(family) = &self.typography.family
            && family.trim().is_empty()
        {
            return Err(
                source.field_error(&["typography", "family"], "must not be empty".to_string())
            );
        }
        for (field, value) in [
            ("size", self.typography.size),
            ("small_size", self.typography.small_size),
            ("heading_size", self.typography.heading_size),
        ] {
            source.require_positive(&["typography", field], value)?;
        }
        Ok(())
    }

    fn validate_metrics(&self, source: &Source<'_>) -> Result<(), ConfigError> {
        for (field, value) in [
            ("border_width", self.metrics.border_width),
            ("focus_width", self.metrics.focus_width),
            ("radius_panel", self.metrics.radius_panel),
            ("radius_control", self.metrics.radius_control),
            ("radius_row", self.metrics.radius_row),
        ] {
            source.require_non_negative(&["metrics", field], value)?;
        }
        if let Some(shadow) = &self.metrics.shadow {
            self.validate_shadow(source, &["metrics", "shadow"], shadow)?;
        }
        Ok(())
    }

    fn validate_icons(&self, source: &Source<'_>) -> Result<(), ConfigError> {
        source.require_positive(&["icons", "size"], self.icons.size)?;
        for (field, value) in [
            ("dir", self.icons.dir.as_deref()),
            ("file", self.icons.file.as_deref()),
            ("symlink", self.icons.symlink.as_deref()),
            ("broken", self.icons.broken.as_deref()),
            ("sidebar", self.icons.sidebar.as_deref()),
        ] {
            self.validate_colour(source, &["icons", field], value)?;
        }
        Ok(())
    }

    fn validate_sections(&self, source: &Source<'_>) -> Result<(), ConfigError> {
        for (prefix, style) in theme_sections(self) {
            self.validate_section(source, prefix, style)?;
        }
        Ok(())
    }

    fn validate_section(
        &self,
        source: &Source<'_>,
        prefix: &[&str],
        style: &SectionStyle,
    ) -> Result<(), ConfigError> {
        self.validate_section_colours(source, prefix, style)?;
        source.require_unit(&with_segment(prefix, "opacity"), style.opacity)?;
        for (field, value) in section_non_negative(style) {
            source.require_non_negative(&with_segment(prefix, field), value)?;
        }
        for (field, value) in section_positive(style) {
            source.require_positive(&with_segment(prefix, field), value)?;
        }
        self.validate_section_family(source, prefix, style)?;
        if let Some(shadow) = &style.shadow {
            self.validate_shadow(source, &with_segment(prefix, "shadow"), shadow)?;
        }
        Ok(())
    }

    fn validate_section_colours(
        &self,
        source: &Source<'_>,
        prefix: &[&str],
        style: &SectionStyle,
    ) -> Result<(), ConfigError> {
        for (field, value) in section_colours(style) {
            self.validate_colour(source, &with_segment(prefix, field), value)?;
        }
        Ok(())
    }

    fn validate_section_family(
        &self,
        source: &Source<'_>,
        prefix: &[&str],
        style: &SectionStyle,
    ) -> Result<(), ConfigError> {
        if let Some(family) = &style.font_family
            && family.trim().is_empty()
        {
            return Err(source.field_error(
                &with_segment(prefix, "font_family"),
                "must not be empty".to_string(),
            ));
        }
        Ok(())
    }

    fn validate_colour(
        &self,
        source: &Source<'_>,
        segments: &[&str],
        value: Option<&str>,
    ) -> Result<(), ConfigError> {
        let Some(value) = value else {
            return Ok(());
        };
        if self.resolve_colour(value).is_some() {
            return Ok(());
        }
        Err(source.field_error(
            segments,
            format!("is not a hex colour or palette reference: {value}"),
        ))
    }

    fn validate_shadow(
        &self,
        source: &Source<'_>,
        prefix: &[&str],
        shadow: &ShadowOverrides,
    ) -> Result<(), ConfigError> {
        self.validate_colour(
            source,
            &with_segment(prefix, "color"),
            shadow.color.as_deref(),
        )?;
        for (field, value) in [
            ("offset_x", shadow.offset_x),
            ("offset_y", shadow.offset_y),
            ("spread", shadow.spread),
        ] {
            source.require_finite(&with_segment(prefix, field), value)?;
        }
        source.require_non_negative(&with_segment(prefix, "blur"), shadow.blur)
    }
}

/// True for `#rgb`, `#rrggbb`, or `#rrggbbaa`.
fn is_hex(value: &str) -> bool {
    let Some(digits) = value.strip_prefix('#') else {
        return false;
    };
    matches!(digits.len(), 3 | 6 | 8) && digits.chars().all(|c| c.is_ascii_hexdigit())
}

/// Append one key segment to a section path.
fn with_segment<'a>(prefix: &[&'a str], segment: &'a str) -> Vec<&'a str> {
    let mut segments = prefix.to_vec();
    segments.push(segment);
    segments
}

/// One theme text with its file path and optional parsed TOML document.
struct Source<'a> {
    path: &'a Path,
    text: &'a str,
    doc: Option<&'a ImDocument<&'a str>>,
}

/// The range check of one numeric field.
enum NumberRule {
    Finite,
    Positive,
    NonNegative,
    Unit,
}

impl<'a> Source<'a> {
    fn new(path: &'a Path, text: &'a str, doc: Option<&'a ImDocument<&'a str>>) -> Self {
        Self { path, text, doc }
    }

    fn precheck(&self) -> Result<(), ConfigError> {
        if self.doc.is_some() {
            self.check_legacy_keys()?;
            self.check_group_keys()?;
        }
        Ok(())
    }

    fn line_of(&self, segments: &[&str]) -> Option<usize> {
        self.doc
            .and_then(|doc| line_of_path(doc, self.text, segments))
    }

    /// Build an error for one dotted key path and point it at the key line.
    fn field_error(&self, segments: &[&str], detail: String) -> ConfigError {
        let name = segments.join(".");
        ConfigError::new(
            self.path.to_path_buf(),
            self.line_of(segments),
            format!("{name} {detail}"),
        )
    }

    fn require_number(
        &self,
        segments: &[&str],
        value: Option<f32>,
        rule: NumberRule,
    ) -> Result<(), ConfigError> {
        let Some(value) = value else {
            return Ok(());
        };
        if !value.is_finite() {
            return Err(self.field_error(segments, format!("must be a finite number: {value}")));
        }
        let (accepted, detail) = match rule {
            NumberRule::Finite => (true, format!("must be a finite number: {value}")),
            NumberRule::Positive => (value > 0.0, format!("must be larger than 0: {value}")),
            NumberRule::NonNegative => (value >= 0.0, format!("must be zero or larger: {value}")),
            NumberRule::Unit => (
                (0.0..=1.0).contains(&value),
                format!("must be between 0 and 1: {value}"),
            ),
        };
        if accepted {
            Ok(())
        } else {
            Err(self.field_error(segments, detail))
        }
    }

    fn require_finite(&self, segments: &[&str], value: Option<f32>) -> Result<(), ConfigError> {
        self.require_number(segments, value, NumberRule::Finite)
    }

    fn require_positive(&self, segments: &[&str], value: Option<f32>) -> Result<(), ConfigError> {
        self.require_number(segments, value, NumberRule::Positive)
    }

    fn require_non_negative(
        &self,
        segments: &[&str],
        value: Option<f32>,
    ) -> Result<(), ConfigError> {
        self.require_number(segments, value, NumberRule::NonNegative)
    }

    fn require_unit(&self, segments: &[&str], value: Option<f32>) -> Result<(), ConfigError> {
        self.require_number(segments, value, NumberRule::Unit)
    }
}

impl Source<'_> {
    /// Reject old top-level tables and old palette keys with their replacements
    /// (R-3, A-5).
    fn check_legacy_keys(&self) -> Result<(), ConfigError> {
        let Some(doc) = self.doc else {
            return Ok(());
        };
        let root = doc.as_table();
        for (key, replacement) in LEGACY_TABLES {
            if root.contains_key(key) {
                let line = self.line_of(&[key]);
                return Err(ConfigError::new(
                    self.path.to_path_buf(),
                    line,
                    format!("{key}: {replacement}"),
                ));
            }
        }
        let Some(palette) = root.get("palette").and_then(toml_edit::Item::as_table_like) else {
            return Ok(());
        };
        for (key, replacement) in LEGACY_PALETTE_KEYS {
            if palette.contains_key(key) {
                let line = self.line_of(&["palette", key]);
                return Err(ConfigError::new(
                    self.path.to_path_buf(),
                    line,
                    format!("palette.{key}: {replacement}"),
                ));
            }
        }
        Ok(())
    }

    /// Reject unknown keys in the three flattened group tables with exact line
    /// errors (N-3).
    fn check_group_keys(&self) -> Result<(), ConfigError> {
        let Some(doc) = self.doc else {
            return Ok(());
        };
        for (group, children) in GROUP_CHILDREN {
            let Some(table) = doc
                .as_table()
                .get(group)
                .and_then(toml_edit::Item::as_table_like)
            else {
                continue;
            };
            for (key, item) in table.iter() {
                self.check_group_key(group, children, key, item)?;
            }
        }
        Ok(())
    }

    fn check_group_key(
        &self,
        group: &str,
        children: &[&str],
        key: &str,
        item: &toml_edit::Item,
    ) -> Result<(), ConfigError> {
        if children.contains(&key) {
            return Ok(());
        }
        if !SECTION_STYLE_KEYS.contains(&key) {
            return Err(self.unknown_group_key_error(group, key));
        }
        self.check_group_value(group, key, item)
    }

    fn unknown_group_key_error(&self, group: &str, key: &str) -> ConfigError {
        ConfigError::new(
            self.path.to_path_buf(),
            self.line_of(&[group, key]),
            format!("{group}.{key} is an unknown key under [{group}]"),
        )
    }

    fn check_group_value(
        &self,
        group: &str,
        key: &str,
        item: &toml_edit::Item,
    ) -> Result<(), ConfigError> {
        let segments = [group, key];
        if key == "shadow" {
            if item.as_table_like().is_some() {
                return Ok(());
            }
            return Err(self.field_error(&segments, "must be a table".to_string()));
        }
        let (expects_number, expected) = expected_group_type(key);
        let accepted = group_value_accepted(item, expects_number);
        if accepted {
            Ok(())
        } else {
            Err(self.field_error(&segments, format!("must be {expected}")))
        }
    }
}

/// The expected scalar kind of one flattened section key.
fn expected_group_type(key: &str) -> (bool, &'static str) {
    let number = matches!(
        key,
        "border_width"
            | "focus_width"
            | "radius"
            | "opacity"
            | "font_size"
            | "font_weight"
            | "icon_size"
    );
    if number {
        (true, "a number")
    } else {
        (false, "a string")
    }
}

/// True when a flattened group value matches its scalar kind.
fn group_value_accepted(item: &toml_edit::Item, expects_number: bool) -> bool {
    match item.as_value() {
        Some(value) if expects_number => value.is_float() || value.is_integer(),
        Some(value) => value.is_str(),
        None => false,
    }
}

/// The one-based line of a key path in an `ImDocument` (D-266).
fn line_of_path(doc: &ImDocument<&str>, text: &str, segments: &[&str]) -> Option<usize> {
    let mut table: &dyn TableLike = doc.as_table();
    let mut line = None;
    for segment in segments {
        let Some((key, item)) = table.get_key_value(segment) else {
            break;
        };
        if let Some(span) = key.span().or_else(|| item.span()) {
            line = Some(crate::error::line_at(text, span.start));
        }
        match item.as_table_like() {
            Some(child) => table = child,
            None => break,
        }
    }
    line
}

/// Wrap a serde error with its dotted TOML path and exact line.
fn theme_serde_error(
    path: &Path,
    text: &str,
    error: &toml::de::Error,
    doc: Option<&ImDocument<&str>>,
) -> ConfigError {
    if let (Some(doc), Some(span)) = (doc, error.span()) {
        if let Some(segments) = path_at_offset(doc, span.start) {
            let refs: Vec<&str> = segments.iter().map(String::as_str).collect();
            let name = segments.join(".");
            let line = line_of_path(doc, text, &refs)
                .or_else(|| Some(crate::error::line_at(text, span.start)));
            return ConfigError::new(
                path.to_path_buf(),
                line,
                format!("{name}: {}", error.message()),
            );
        }
        return ConfigError::new(
            path.to_path_buf(),
            Some(crate::error::line_at(text, span.start)),
            error.message().to_string(),
        );
    }
    ConfigError::from_toml(path, text, error)
}

/// Find the deepest key path whose span holds one byte offset.
fn path_at_offset(doc: &ImDocument<&str>, offset: usize) -> Option<Vec<String>> {
    let mut prefix = Vec::new();
    find_path_at_offset(doc.as_table(), offset, &mut prefix)
}

fn find_path_at_offset(
    table: &dyn TableLike,
    offset: usize,
    prefix: &mut Vec<String>,
) -> Option<Vec<String>> {
    let mut best = None;
    for (name, item) in table.iter() {
        let key_span = table.get_key_value(name).and_then(|(key, _)| key.span());
        let matches = key_span.as_ref().is_some_and(|span| span.contains(&offset))
            || item
                .span()
                .as_ref()
                .is_some_and(|span| span.contains(&offset));
        prefix.push(name.to_string());
        if matches {
            best = Some(prefix.clone());
        }
        if let Some(child) = item.as_table_like()
            && let Some(deeper) = find_path_at_offset(child, offset, prefix)
            && best
                .as_ref()
                .is_none_or(|current| deeper.len() >= current.len())
        {
            best = Some(deeper);
        }
        prefix.pop();
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path() -> &'static Path {
        Path::new("/tmp/theme.toml")
    }

    fn parse(text: &str) -> Theme {
        Theme::from_text(path(), text).unwrap_or_else(|error| panic!("theme parse failed: {error}"))
    }

    fn error_of(text: &str) -> ConfigError {
        Theme::from_text(path(), text).expect_err("the theme text must fail")
    }

    fn assert_hex_colour(value: Option<&str>, key: &str) {
        let value = value.unwrap_or_else(|| panic!("{key} is missing"));
        assert!(is_hex(value), "{key} is not hex: {value}");
    }

    fn assert_section_complete(style: &SectionStyle, name: &str) {
        for (field, value) in section_colours(style) {
            assert!(value.is_some(), "{name}.{field} is missing");
        }
        for (field, value) in section_non_negative(style) {
            assert!(value.is_some(), "{name}.{field} is missing");
        }
        for (field, value) in section_positive(style) {
            assert!(value.is_some(), "{name}.{field} is missing");
        }
        assert!(style.opacity.is_some(), "{name}.opacity is missing");
        assert!(style.font_family.is_some(), "{name}.font_family is missing");
        let shadow = style
            .shadow
            .as_ref()
            .unwrap_or_else(|| panic!("{name}.shadow is missing"));
        for (field, value) in [
            ("color", shadow.color.is_some()),
            ("offset_x", shadow.offset_x.is_some()),
            ("offset_y", shadow.offset_y.is_some()),
            ("blur", shadow.blur.is_some()),
            ("spread", shadow.spread.is_some()),
        ] {
            assert!(value, "{name}.shadow.{field} is missing");
        }
    }

    #[test]
    fn empty_text_loads_clean_override_defaults() {
        assert_eq!(parse(""), Theme::default());
        assert_eq!(parse("# a comment only\n"), Theme::default());
        assert_eq!(parse(defaults::THEME_TEXT), Theme::default());
    }

    const HIERARCHY_TEXT: &str = r##"
[palette]
bg = "#101112"
surface = "#202122"
fg = "#303132"
muted = "#404142"
accent = "#505152"
danger = "#606162"
hover = "#707172"
active = "#808182"
marked = "#909192"
border = "#a0a1a2"

[typography]
family = "JetBrains Mono"
size = 14.0
small_size = 10.0
heading_size = 12.0

[metrics]
border_width = 2.0
focus_width = 3.0
radius_panel = 6.0
radius_control = 4.0
radius_row = 2.0

[metrics.shadow]
color = "#00000080"
offset_x = -1.0
offset_y = 2.0
blur = 5.0
spread = 0.5

[icons]
size = 14.0
dir = "palette.accent"
file = "palette.fg"
symlink = "palette.muted"
broken = "palette.danger"
sidebar = "palette.muted"

[window]
bg = "palette.bg"

[sidebar]
bg = "palette.surface"
icon_size = 16.0

[sidebar.heading]
fg = "palette.muted"
font_size = 12.0

[main]
bg = "palette.bg"
border_width = 1.0

[main.tabbar]
active_bg = "palette.active"

[main.header]
fg = "palette.muted"

[main.pane]
hover_bg = "palette.hover"

[main.status]
muted = "palette.muted"

[overlay]
radius = 6.0
opacity = 0.96

[overlay.menu]
radius = 2.0

[overlay.input]
border_color = "palette.accent"

[overlay.panel]
marked_bg = "palette.marked"

[overlay.tooltip]
opacity = 0.8

[overlay.notice]
danger = "palette.danger"

[picker]
bg = "palette.bg"
"##;

    fn hierarchy() -> Theme {
        parse(HIERARCHY_TEXT)
    }

    #[test]
    fn the_hierarchy_parses_base_tokens() {
        let theme = hierarchy();
        assert_eq!(theme.palette.bg.as_deref(), Some("#101112"));
        assert_eq!(theme.palette.surface.as_deref(), Some("#202122"));
        assert_eq!(theme.palette.border.as_deref(), Some("#a0a1a2"));
        assert_eq!(theme.typography.family.as_deref(), Some("JetBrains Mono"));
        assert_eq!(theme.typography.size, Some(14.0));
        assert_eq!(theme.typography.small_size, Some(10.0));
        assert_eq!(theme.typography.heading_size, Some(12.0));
        assert_eq!(theme.metrics.border_width, Some(2.0));
        assert_eq!(theme.metrics.focus_width, Some(3.0));
        assert_eq!(theme.metrics.radius_panel, Some(6.0));
        assert_eq!(theme.metrics.radius_control, Some(4.0));
        assert_eq!(theme.metrics.radius_row, Some(2.0));
        let shadow = theme.metrics.shadow.as_ref().unwrap();
        assert_eq!(shadow.color.as_deref(), Some("#00000080"));
        assert_eq!(shadow.offset_x, Some(-1.0));
        assert_eq!(shadow.offset_y, Some(2.0));
        assert_eq!(shadow.blur, Some(5.0));
        assert_eq!(shadow.spread, Some(0.5));
        assert_eq!(theme.icons.size, Some(14.0));
        assert_eq!(theme.icons.dir.as_deref(), Some("palette.accent"));
        assert_eq!(theme.icons.sidebar.as_deref(), Some("palette.muted"));
    }

    #[test]
    fn the_hierarchy_parses_app_sections() {
        let theme = hierarchy();
        assert_eq!(theme.window.bg.as_deref(), Some("palette.bg"));
        assert_eq!(theme.sidebar.base.bg.as_deref(), Some("palette.surface"));
        assert_eq!(theme.sidebar.base.icon_size, Some(16.0));
        assert_eq!(theme.sidebar.heading.fg.as_deref(), Some("palette.muted"));
        assert_eq!(theme.sidebar.heading.font_size, Some(12.0));
        assert_eq!(theme.main.base.bg.as_deref(), Some("palette.bg"));
        assert_eq!(theme.main.base.border_width, Some(1.0));
        assert_eq!(
            theme.main.tabbar.active_bg.as_deref(),
            Some("palette.active")
        );
        assert_eq!(theme.main.header.fg.as_deref(), Some("palette.muted"));
        assert_eq!(theme.main.pane.hover_bg.as_deref(), Some("palette.hover"));
        assert_eq!(theme.main.status.muted.as_deref(), Some("palette.muted"));
        assert_eq!(theme.picker.bg.as_deref(), Some("palette.bg"));
    }

    #[test]
    fn the_hierarchy_parses_overlay_sections() {
        let theme = hierarchy();
        assert_eq!(theme.overlay.base.radius, Some(6.0));
        assert_eq!(theme.overlay.base.opacity, Some(0.96));
        assert_eq!(theme.overlay.menu.radius, Some(2.0));
        assert_eq!(theme.overlay.menu.opacity, None);
        assert_eq!(
            theme.overlay.input.border_color.as_deref(),
            Some("palette.accent")
        );
        assert_eq!(
            theme.overlay.panel.marked_bg.as_deref(),
            Some("palette.marked")
        );
        assert_eq!(theme.overlay.tooltip.opacity, Some(0.8));
        assert_eq!(
            theme.overlay.notice.danger.as_deref(),
            Some("palette.danger")
        );
    }

    fn assert_preset_tokens_complete(preset: &Theme) {
        for name in PALETTE_NAMES {
            assert_hex_colour(preset.palette.get(name), name);
        }
        assert!(preset.typography.family.is_some());
        assert!(preset.typography.size.is_some());
        assert!(preset.typography.small_size.is_some());
        assert!(preset.typography.heading_size.is_some());
        assert!(preset.metrics.border_width.is_some());
        assert!(preset.metrics.focus_width.is_some());
        assert!(preset.metrics.radius_panel.is_some());
        assert!(preset.metrics.radius_control.is_some());
        assert!(preset.metrics.radius_row.is_some());
        assert!(preset.metrics.shadow.is_some());
        assert!(preset.icons.size.is_some());
        assert!(preset.icons.dir.is_some());
        assert!(preset.icons.file.is_some());
        assert!(preset.icons.symlink.is_some());
        assert!(preset.icons.broken.is_some());
        assert!(preset.icons.sidebar.is_some());
    }

    #[test]
    fn both_presets_are_complete() {
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            let preset = Theme::preset(mode);
            assert_eq!(preset.mode, mode);
            assert_preset_tokens_complete(&preset);
            for (prefix, style) in theme_sections(&preset) {
                assert_section_complete(style, &prefix.join("."));
            }
            for colour in [
                preset.window.bg.as_deref(),
                preset.sidebar.base.bg.as_deref(),
                preset.main.header.fg.as_deref(),
                preset.overlay.menu.bg.as_deref(),
                preset.icons.broken.as_deref(),
                preset
                    .metrics
                    .shadow
                    .as_ref()
                    .and_then(|shadow| shadow.color.as_deref()),
            ]
            .into_iter()
            .flatten()
            {
                assert!(
                    preset.resolve_colour(colour).is_some(),
                    "{colour} does not resolve"
                );
            }
        }
    }

    #[test]
    fn the_presets_match_d5_and_a9() {
        let dark = Theme::preset(ThemeMode::Dark);
        assert_eq!(dark.palette.bg.as_deref(), Some("#14161a"));
        assert_eq!(dark.palette.surface.as_deref(), Some("#0f1115"));
        assert_eq!(dark.palette.fg.as_deref(), Some("#e8e6e3"));
        assert_eq!(dark.palette.muted.as_deref(), Some("#9aa0a6"));
        assert_eq!(dark.palette.accent.as_deref(), Some("#d7a86e"));
        assert_eq!(dark.palette.danger.as_deref(), Some("#f07178"));
        assert_eq!(dark.palette.hover.as_deref(), Some("#1b1e24"));
        assert_eq!(dark.palette.active.as_deref(), Some("#382f24"));
        assert_eq!(dark.palette.marked.as_deref(), Some("#2a2f37"));
        assert_eq!(dark.palette.border.as_deref(), Some("#343a42"));

        let light = Theme::preset(ThemeMode::Light);
        assert_eq!(light.palette.bg.as_deref(), Some("#f6f7f9"));
        assert_eq!(light.palette.surface.as_deref(), Some("#eceef2"));
        assert_eq!(light.palette.fg.as_deref(), Some("#1b1f24"));
        assert_eq!(light.palette.muted.as_deref(), Some("#57606a"));
        assert_eq!(light.palette.accent.as_deref(), Some("#7a5200"));
        assert_eq!(light.palette.danger.as_deref(), Some("#a40e26"));
        assert_eq!(light.palette.hover.as_deref(), Some("#e6e9ef"));
        assert_eq!(light.palette.active.as_deref(), Some("#d8dee6"));
        assert_eq!(light.palette.marked.as_deref(), Some("#f0e2bf"));
        assert_eq!(light.palette.border.as_deref(), Some("#c4c9d1"));

        for preset in [&dark, &light] {
            assert_eq!(preset.typography.family.as_deref(), Some("monospace"));
            assert_eq!(preset.typography.size, Some(13.0));
            assert_eq!(preset.typography.small_size, Some(11.0));
            assert_eq!(preset.typography.heading_size, Some(11.0));
            assert_eq!(preset.metrics.border_width, Some(1.0));
            assert_eq!(preset.metrics.focus_width, Some(2.0));
            assert_eq!(preset.metrics.radius_panel, Some(0.0));
            assert_eq!(preset.metrics.radius_control, Some(0.0));
            assert_eq!(preset.metrics.radius_row, Some(0.0));
            assert_eq!(preset.icons.size, Some(13.0));
            assert_eq!(preset.icons.dir.as_deref(), Some("palette.accent"));
            assert_eq!(preset.icons.file.as_deref(), Some("palette.fg"));
            assert_eq!(preset.icons.symlink.as_deref(), Some("palette.muted"));
            assert_eq!(preset.icons.broken.as_deref(), Some("palette.danger"));
            assert_eq!(preset.icons.sidebar.as_deref(), Some("palette.muted"));
            assert_eq!(preset.sidebar.base.bg.as_deref(), Some("palette.surface"));
            assert_eq!(preset.sidebar.base.icon_size, Some(15.0));
            assert_eq!(preset.sidebar.heading.fg.as_deref(), Some("palette.muted"));
            assert_eq!(preset.main.header.fg.as_deref(), Some("palette.muted"));
            assert_eq!(preset.main.status.fg.as_deref(), Some("palette.muted"));
        }
    }

    #[test]
    fn resolve_colour_uses_user_palette_then_preset() {
        let dark = Theme::default();
        assert_eq!(dark.resolve_colour("#aabbcc").as_deref(), Some("#aabbcc"));
        assert_eq!(
            dark.resolve_colour("palette.accent").as_deref(),
            Some("#d7a86e")
        );
        assert_eq!(
            dark.resolve_colour("palette.danger").as_deref(),
            Some("#f07178")
        );
        assert_eq!(dark.resolve_colour("palette.missing"), None);
        assert_eq!(dark.resolve_colour("black"), None);

        let light = Theme::default().with_mode(ThemeMode::Light);
        assert_eq!(
            light.resolve_colour("palette.accent").as_deref(),
            Some("#7a5200")
        );
        assert_eq!(
            light.resolve_colour("palette.bg").as_deref(),
            Some("#f6f7f9")
        );

        let custom = parse("[palette]\naccent = \"#123456\"\n").with_mode(ThemeMode::Light);
        assert_eq!(
            custom.resolve_colour("palette.accent").as_deref(),
            Some("#123456")
        );
        assert_eq!(
            custom.resolve_colour("palette.fg").as_deref(),
            Some("#1b1f24")
        );
    }

    #[test]
    fn with_mode_sets_the_mode_and_keeps_the_overrides() {
        let theme = parse("[palette]\naccent = \"#123456\"\n");
        assert_eq!(theme.mode, ThemeMode::Dark);
        let light = theme.with_mode(ThemeMode::Light);
        assert_eq!(light.mode, ThemeMode::Light);
        assert_eq!(light.palette.accent.as_deref(), Some("#123456"));
    }

    #[test]
    fn legacy_top_level_tables_report_a_replacement_with_their_line() {
        let cases = [
            ("region", "sidebar"),
            ("row", "fg"),
            ("icon", "icons"),
            ("text", "typography"),
            ("border", "metrics"),
            ("radius", "metrics"),
            ("shadow", "metrics.shadow"),
            ("surface", "sidebar"),
        ];
        for (table, replacement) in cases {
            let text = format!("# old table\n[{table}]\n");
            let error = error_of(&text);
            assert_eq!(error.line, Some(2), "{table}: {}", error.message);
            assert!(error.message.contains(table), "{table}: {}", error.message);
            assert!(
                error.message.contains(replacement),
                "{table}: {}",
                error.message
            );
        }
        let text = "[surface.palette]\nbg = \"#010203\"\n";
        let error = error_of(text);
        assert_eq!(error.line, Some(1));
        assert!(error.message.contains("surface"), "{}", error.message);
        assert!(error.message.contains("sidebar"), "{}", error.message);
    }

    #[test]
    fn legacy_palette_keys_report_a_replacement_with_their_line() {
        let cases = [
            ("sidebar", "#111111", "palette.surface"),
            ("cursor", "#222222", "palette.active"),
            ("rejected", "#333333", "palette.danger"),
            ("transparent", "#00000000", "clear"),
        ];
        for (key, value, replacement) in cases {
            let text = format!("[palette]\nbg = \"#000000\"\n{key} = \"{value}\"\n");
            let error = error_of(&text);
            assert_eq!(error.line, Some(3), "{key}: {}", error.message);
            assert!(
                error.message.contains(&format!("palette.{key}")),
                "{key}: {}",
                error.message
            );
            assert!(
                error.message.contains(replacement),
                "{key}: {}",
                error.message
            );
        }
    }

    #[test]
    fn unknown_group_keys_report_exact_lines() {
        let cases = [
            (
                "[sidebar]\nbg = \"#000000\"\nbogus = 1.0\n",
                3,
                "sidebar.bogus",
            ),
            (
                "[overlay]\nopacity = 0.5\nbogus = 1.0\n",
                3,
                "overlay.bogus",
            ),
            ("[main]\nbg = \"#000000\"\nbogus = 1.0\n", 3, "main.bogus"),
            (
                "[overlay.menu]\nbg = \"#000000\"\nbogus = 1.0\n",
                3,
                "overlay.menu.bogus",
            ),
            (
                "[sidebar.heading]\nfg = \"#000000\"\nbogus = 1.0\n",
                3,
                "sidebar.heading.bogus",
            ),
            ("sidebar.bogus = 1.0\n", 1, "sidebar.bogus"),
        ];
        for (text, line, key) in cases {
            let error = error_of(text);
            assert_eq!(error.line, Some(line), "{key}: {}", error.message);
            assert!(error.message.contains(key), "{key}: {}", error.message);
        }
    }

    #[test]
    fn unknown_leaf_keys_report_exact_lines() {
        let cases = [
            ("bogus = 1.0\n", 1, "bogus"),
            ("[palette]\nbogus = \"#000000\"\n", 2, "palette.bogus"),
            ("[typography]\nbogus = 1.0\n", 2, "typography.bogus"),
            ("[metrics]\nbogus = 1.0\n", 2, "metrics.bogus"),
            ("[metrics.shadow]\nbogus = 1.0\n", 2, "metrics.shadow.bogus"),
            ("[icons]\nbogus = 1.0\n", 2, "icons.bogus"),
            ("[window]\nbogus = 1.0\n", 2, "window.bogus"),
            ("[picker]\nbogus = 1.0\n", 2, "picker.bogus"),
            ("[overlay.menu]\nbogus = 1.0\n", 2, "overlay.menu.bogus"),
        ];
        for (text, line, key) in cases {
            let error = error_of(text);
            assert_eq!(error.line, Some(line), "{key}: {}", error.message);
            assert!(error.message.contains(key), "{key}: {}", error.message);
        }
    }

    #[test]
    fn palette_entries_must_be_hex_and_cannot_reference_palette() {
        let error = error_of("[palette]\nbg = \"black\"\n");
        assert_eq!(error.line, Some(2));
        assert!(error.message.contains("palette.bg"), "{}", error.message);
        assert!(error.message.contains("black"), "{}", error.message);

        let error = error_of("[palette]\nbg = \"#000000\"\naccent = \"palette.bg\"\n");
        assert_eq!(error.line, Some(3));
        assert!(
            error.message.contains("palette.accent"),
            "{}",
            error.message
        );
        assert!(error.message.contains("palette.bg"), "{}", error.message);
        assert!(
            error.message.contains("cannot reference"),
            "{}",
            error.message
        );

        let error = error_of("[palette]\nbg = \"#abcd\"\n");
        assert_eq!(error.line, Some(2));
        assert!(is_hex("#abc") && is_hex("#aabbcc") && is_hex("#aabbccdd"));
        assert!(!is_hex("#abcd"));
    }

    #[test]
    fn invalid_colours_report_their_line_and_path() {
        let cases = [
            ("[window]\nbg = \"black\"\n", 2, "window.bg"),
            ("[sidebar]\nfg = \"#abcd\"\n", 2, "sidebar.fg"),
            (
                "[sidebar.heading]\nfg = \"palette.missing\"\n",
                2,
                "sidebar.heading.fg",
            ),
            (
                "[main.header]\nfg = \"palette.missing\"\n",
                2,
                "main.header.fg",
            ),
            ("[overlay.menu]\nbg = \"black\"\n", 2, "overlay.menu.bg"),
            ("[picker]\nbg = \"black\"\n", 2, "picker.bg"),
            ("[icons]\ndir = \"black\"\n", 2, "icons.dir"),
            (
                "[metrics.shadow]\ncolor = \"black\"\n",
                2,
                "metrics.shadow.color",
            ),
            (
                "[overlay.tooltip]\nshadow.color = \"palette.missing\"\n",
                2,
                "overlay.tooltip.shadow.color",
            ),
        ];
        for (text, line, key) in cases {
            let error = error_of(text);
            assert_eq!(error.line, Some(line), "{key}: {}", error.message);
            assert!(error.message.contains(key), "{key}: {}", error.message);
        }
    }

    const INVALID_NUMBER_CASES: &[(&str, usize, &str)] = &[
        ("[typography]\nfamily = \"  \"\n", 2, "typography.family"),
        ("[typography]\nsize = 0.0\n", 2, "typography.size"),
        (
            "[typography]\nsmall_size = -1.0\n",
            2,
            "typography.small_size",
        ),
        (
            "[typography]\nheading_size = nan\n",
            2,
            "typography.heading_size",
        ),
        (
            "[metrics]\nborder_width = -1.0\n",
            2,
            "metrics.border_width",
        ),
        ("[metrics]\nfocus_width = nan\n", 2, "metrics.focus_width"),
        (
            "[metrics]\nradius_panel = -1.0\n",
            2,
            "metrics.radius_panel",
        ),
        (
            "[metrics]\nradius_control = nan\n",
            2,
            "metrics.radius_control",
        ),
        ("[metrics]\nradius_row = -0.5\n", 2, "metrics.radius_row"),
        ("[metrics.shadow]\nblur = -1.0\n", 2, "metrics.shadow.blur"),
        (
            "[metrics.shadow]\noffset_x = nan\n",
            2,
            "metrics.shadow.offset_x",
        ),
        (
            "[metrics.shadow]\noffset_y = inf\n",
            2,
            "metrics.shadow.offset_y",
        ),
        (
            "[metrics.shadow]\nspread = nan\n",
            2,
            "metrics.shadow.spread",
        ),
        ("[icons]\nsize = 0.0\n", 2, "icons.size"),
        ("[overlay.menu]\nopacity = 1.1\n", 2, "overlay.menu.opacity"),
        (
            "[overlay.menu]\nopacity = -0.1\n",
            2,
            "overlay.menu.opacity",
        ),
        (
            "[overlay.menu]\nfont_size = 0.0\n",
            2,
            "overlay.menu.font_size",
        ),
        (
            "[overlay.menu]\nfont_weight = -1.0\n",
            2,
            "overlay.menu.font_weight",
        ),
        (
            "[overlay.menu]\nicon_size = nan\n",
            2,
            "overlay.menu.icon_size",
        ),
        (
            "[overlay.menu]\nborder_width = -1.0\n",
            2,
            "overlay.menu.border_width",
        ),
        (
            "[overlay.menu]\nfocus_width = -1.0\n",
            2,
            "overlay.menu.focus_width",
        ),
        ("[overlay.menu]\nradius = -1.0\n", 2, "overlay.menu.radius"),
        (
            "[overlay.menu]\nfont_family = \"\"\n",
            2,
            "overlay.menu.font_family",
        ),
        (
            "[overlay.menu]\nshadow.blur = -1.0\n",
            2,
            "overlay.menu.shadow.blur",
        ),
        (
            "[overlay.menu]\nshadow.offset_x = inf\n",
            2,
            "overlay.menu.shadow.offset_x",
        ),
        (
            "[overlay.menu]\nshadow.spread = nan\n",
            2,
            "overlay.menu.shadow.spread",
        ),
    ];

    #[test]
    fn invalid_numbers_report_their_line_and_path() {
        for &(text, line, key) in INVALID_NUMBER_CASES {
            let error = error_of(text);
            assert_eq!(error.line, Some(line), "{key}: {}", error.message);
            assert!(error.message.contains(key), "{key}: {}", error.message);
        }
    }

    #[test]
    fn valid_edge_values_load() {
        let text = r##"
[palette]
bg = "#14161aff"

[metrics]
border_width = 0.0
focus_width = 0.0
radius_panel = 0.0
radius_control = 0.0
radius_row = 0.0

[metrics.shadow]
color = "#00000080"
offset_x = -1.0
offset_y = -2.0
blur = 0.0
spread = -0.5

[typography]
size = 1.0
small_size = 1.0
heading_size = 1.0

[icons]
size = 1.0

[overlay.menu]
opacity = 0.0
font_size = 1.0
font_weight = 1.0
icon_size = 1.0
radius = 0.0
border_width = 0.0
focus_width = 0.0
"##;
        let theme = parse(text);
        assert_eq!(theme.palette.bg.as_deref(), Some("#14161aff"));
        assert_eq!(theme.overlay.menu.opacity, Some(0.0));

        let text = "[overlay.menu]\nopacity = 1.0\n";
        assert_eq!(parse(text).overlay.menu.opacity, Some(1.0));
    }

    #[test]
    fn serde_type_errors_report_exact_lines_and_paths() {
        let cases = [
            (
                "[overlay.menu]\nopacity = \"high\"\n",
                2,
                "overlay.menu.opacity",
            ),
            ("[sidebar]\nicon_size = \"big\"\n", 2, "sidebar.icon_size"),
            ("[palette]\naccent = 5\n", 2, "palette.accent"),
            ("[icons]\nsize = \"big\"\n", 2, "icons.size"),
        ];
        for (text, line, key) in cases {
            let error = error_of(text);
            assert_eq!(error.line, Some(line), "{key}: {}", error.message);
            assert!(error.message.contains(key), "{key}: {}", error.message);
        }
    }

    #[test]
    fn semantic_errors_report_exact_lines_in_dotted_and_inline_forms() {
        let cases = [
            ("[overlay.menu]\nbg = \"black\"\n", 2),
            ("overlay.menu.bg = \"black\"\n", 1),
            ("[overlay]\nmenu = { bg = \"black\" }\n", 2),
            ("[overlay]\nmenu.bg = \"black\"\n", 2),
        ];
        for (text, line) in cases {
            let error = error_of(text);
            assert_eq!(error.line, Some(line), "{text}: {}", error.message);
            assert!(
                error.message.contains("overlay.menu.bg"),
                "{text}: {}",
                error.message
            );
        }
    }
}
