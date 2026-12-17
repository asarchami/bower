//! The schema of `theme.toml` (design section 3.8).

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use toml_edit::{ImDocument, TableLike};

use crate::defaults;
use crate::error::ConfigError;

/// `theme.toml`: one token map for each view group (design section 3.8).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Theme {
    /// The named colors of the theme.
    pub palette: BTreeMap<String, String>,
    /// The live keys are `sidebar_bg`, `pane_bg`, `status_bg`, and `border`.
    /// The old key `preview_bg` loads and does nothing (D-131).
    pub region: BTreeMap<String, String>,
    /// The row colors by row name.
    pub row: BTreeMap<String, String>,
    /// The icon colors by icon class.
    pub icon: BTreeMap<String, String>,
    /// The text style.
    pub text: ThemeText,
    /// The border widths.
    pub border: BorderTokens,
    /// The corner radii.
    pub radius: RadiusTokens,
    /// The panel shadow.
    pub shadow: ShadowTokens,
    /// The per-surface overrides by surface name.
    pub surface: BTreeMap<String, SurfaceStyle>,
}

/// The surface names accepted under `[surface]` (D-251, D-253).
pub const KNOWN_SURFACES: &[&str] = &[
    "window",
    "sidebar",
    "pane",
    "pane_empty",
    "pane_header",
    "prompt",
    "tabbar",
    "status",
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
    "input_field",
    "search_bar",
    "search_field",
    "search_modal",
    "drag",
    "picker_window",
    "picker_path",
    "picker_places",
    "picker_entries",
    "picker_filter",
    "picker_choices",
    "picker_save",
    "picker_new_folder",
    "picker_dialog",
    "picker_messages",
];

/// The style overrides of one named surface.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SurfaceStyle {
    /// The background colour.
    pub bg: Option<String>,
    /// The foreground colour.
    pub fg: Option<String>,
    /// The muted foreground colour.
    pub muted_fg: Option<String>,
    /// The accent colour.
    pub accent: Option<String>,
    /// The rejected colour.
    pub rejected: Option<String>,
    /// The hidden foreground colour.
    pub hidden_fg: Option<String>,
    /// The hover background colour.
    pub hover_bg: Option<String>,
    /// The active background colour.
    pub active_bg: Option<String>,
    /// The marked background colour.
    pub marked_bg: Option<String>,
    /// The opacity between 0 and 1.
    pub opacity: Option<f32>,
    /// The icon colours by icon class.
    pub icon: BTreeMap<String, String>,
    /// The body font.
    pub font: SurfaceFont,
    /// The heading style.
    pub heading: SurfaceHeading,
    /// The border style.
    pub border: SurfaceBorder,
    /// The corner radius.
    pub radius: Option<f32>,
    /// The shape and spacing values.
    pub shape: SurfaceShape,
    /// The caret style.
    pub caret: SurfaceCaret,
    /// The separator style.
    pub separator: SurfaceSeparator,
    /// The shadow style.
    pub shadow: SurfaceShadow,
}

/// The body font overrides of one surface.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SurfaceFont {
    /// The font family name.
    pub family: Option<String>,
    /// The font size.
    pub size: Option<f32>,
    /// The font weight.
    pub weight: Option<f32>,
}

/// The heading overrides of one surface.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SurfaceHeading {
    /// The heading font size.
    pub size: Option<f32>,
    /// The heading colour.
    pub color: Option<String>,
    /// The top margin.
    pub margin_top: Option<f32>,
    /// The top padding.
    pub padding_top: Option<f32>,
    /// The heading border colour.
    pub border_color: Option<String>,
    /// The heading border width.
    pub border_width: Option<f32>,
}

/// The border overrides of one surface.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SurfaceBorder {
    /// The border colour.
    pub color: Option<String>,
    /// The border width.
    pub width: Option<f32>,
    /// The focus and active marker colour.
    pub focus_color: Option<String>,
    /// The focus and active marker width.
    pub focus_width: Option<f32>,
}

/// The shape and spacing overrides of one surface.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SurfaceShape {
    /// The horizontal container padding.
    pub padding_x: Option<f32>,
    /// The vertical container padding.
    pub padding_y: Option<f32>,
    /// The horizontal row padding.
    pub item_padding_x: Option<f32>,
    /// The vertical row padding.
    pub item_padding_y: Option<f32>,
    /// The horizontal control padding.
    pub control_padding_x: Option<f32>,
    /// The vertical control padding.
    pub control_padding_y: Option<f32>,
    /// The horizontal option padding.
    pub option_padding_x: Option<f32>,
    /// The vertical option padding.
    pub option_padding_y: Option<f32>,
    /// The horizontal button padding.
    pub button_padding_x: Option<f32>,
    /// The vertical button padding.
    pub button_padding_y: Option<f32>,
    /// The gap between containers.
    pub gap: Option<f32>,
    /// The gap between rows.
    pub item_gap: Option<f32>,
    /// The gap between controls.
    pub control_gap: Option<f32>,
    /// The gap between options.
    pub option_gap: Option<f32>,
    /// The horizontal margin.
    pub margin_x: Option<f32>,
    /// The vertical margin.
    pub margin_y: Option<f32>,
    /// The top margin.
    pub margin_top: Option<f32>,
    /// The container height.
    pub height: Option<f32>,
    /// The minimum width.
    pub min_width: Option<f32>,
    /// The minimum height.
    pub min_height: Option<f32>,
    /// The row height.
    pub row_height: Option<f32>,
    /// The icon width.
    pub icon_width: Option<f32>,
    /// The key width.
    pub key_width: Option<f32>,
    /// The width share between 0 and 1.
    pub width_share: Option<f32>,
}

/// The caret overrides of one surface.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SurfaceCaret {
    /// The caret colour.
    pub color: Option<String>,
    /// The caret width.
    pub width: Option<f32>,
    /// The caret height.
    pub height: Option<f32>,
}

/// The separator overrides of one surface.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SurfaceSeparator {
    /// The separator colour.
    pub color: Option<String>,
    /// The separator height.
    pub height: Option<f32>,
    /// The horizontal separator margin.
    pub margin_x: Option<f32>,
    /// The vertical separator margin.
    pub margin_y: Option<f32>,
}

/// The shadow overrides of one surface.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SurfaceShadow {
    /// The shadow colour.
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

/// The border widths of the theme.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BorderTokens {
    /// The normal outline width.
    pub width: f32,
    /// The active row marker width.
    pub focus_width: f32,
}

impl Default for BorderTokens {
    fn default() -> Self {
        Self {
            width: 1.0,
            focus_width: 2.0,
        }
    }
}

/// The corner radii of the theme.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RadiusTokens {
    /// The radius of a floating panel.
    pub panel: f32,
    /// The radius of a control.
    pub control: f32,
    /// The radius of a row.
    pub row: f32,
}

impl Default for RadiusTokens {
    fn default() -> Self {
        Self {
            panel: 0.0,
            control: 0.0,
            row: 0.0,
        }
    }
}

/// The shadow of a floating panel.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ShadowTokens {
    /// The shadow colour, as a hex colour or a palette reference.
    pub color: String,
    /// The horizontal offset.
    pub offset_x: f32,
    /// The vertical offset.
    pub offset_y: f32,
    /// The blur radius.
    pub blur: f32,
    /// The spread radius.
    pub spread: f32,
}

impl Default for ShadowTokens {
    fn default() -> Self {
        Self {
            color: "#00000000".to_string(),
            offset_x: 0.0,
            offset_y: 0.0,
            blur: 0.0,
            spread: 0.0,
        }
    }
}

/// The text font of the theme.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ThemeText {
    /// The font family name.
    pub family: String,
    /// The font size.
    pub size: f32,
}

impl Default for ThemeText {
    fn default() -> Self {
        Self {
            family: "monospace".to_string(),
            size: 13.0,
        }
    }
}

impl Theme {
    /// Read the theme file. A missing file gives the built-in default.
    pub fn from_path(path: &Path) -> Result<Self, ConfigError> {
        let text = crate::read_or_default(path, defaults::THEME_TEXT)?;
        Self::from_text(path, &text)
    }

    /// Read one theme text and reject an invalid color or reference.
    pub fn from_text(path: &Path, text: &str) -> Result<Self, ConfigError> {
        let doc = ImDocument::parse(text).ok();
        let value: Self = match toml::from_str(text) {
            Ok(value) => value,
            Err(error) => return Err(theme_serde_error(path, text, &error, doc.as_ref())),
        };
        value.validate_with(path, text, doc.as_ref())?;
        Ok(value)
    }

    /// Reject a bad colour, a bad number, and a dangling palette reference.
    pub fn validate(&self, path: &Path, text: &str) -> Result<(), ConfigError> {
        let doc = ImDocument::parse(text).ok();
        self.validate_with(path, text, doc.as_ref())
    }

    fn validate_with(
        &self,
        path: &Path,
        text: &str,
        doc: Option<&ImDocument<&str>>,
    ) -> Result<(), ConfigError> {
        self.validate_palette(path, text)?;
        self.validate_groups(path, text)?;
        self.validate_text(path, text)?;
        self.validate_border(path, text)?;
        self.validate_radius(path, text)?;
        self.validate_shadow(path, text)?;
        self.validate_surfaces(path, text, doc)
    }

    fn validate_palette(&self, path: &Path, text: &str) -> Result<(), ConfigError> {
        for (name, value) in &self.palette {
            if !is_hex(value) {
                return Err(key_error(
                    path,
                    text,
                    "palette",
                    name,
                    format!("palette.{name} is not a hex colour: {value}"),
                ));
            }
        }
        Ok(())
    }

    fn validate_groups(&self, path: &Path, text: &str) -> Result<(), ConfigError> {
        for group in ["region", "row", "icon"] {
            let Some(values) = self.group(group) else {
                continue;
            };
            for (name, value) in values {
                if self.resolve(value).is_none() {
                    return Err(key_error(
                        path,
                        text,
                        group,
                        name,
                        format!("{group}.{name} points at a missing token: {value}"),
                    ));
                }
            }
        }
        Ok(())
    }

    fn validate_text(&self, path: &Path, text: &str) -> Result<(), ConfigError> {
        let size = self.text.size;
        require_finite(path, text, "text", "size", size)?;
        if size <= 0.0 {
            return Err(key_error(
                path,
                text,
                "text",
                "size",
                "text.size must be larger than 0".to_string(),
            ));
        }
        Ok(())
    }

    fn validate_border(&self, path: &Path, text: &str) -> Result<(), ConfigError> {
        require_non_negative(path, text, "border", "width", self.border.width)?;
        require_non_negative(path, text, "border", "focus_width", self.border.focus_width)
    }

    fn validate_radius(&self, path: &Path, text: &str) -> Result<(), ConfigError> {
        for (key, value) in [
            ("panel", self.radius.panel),
            ("control", self.radius.control),
            ("row", self.radius.row),
        ] {
            require_non_negative(path, text, "radius", key, value)?;
        }
        Ok(())
    }

    fn validate_shadow(&self, path: &Path, text: &str) -> Result<(), ConfigError> {
        for (key, value) in [
            ("offset_x", self.shadow.offset_x),
            ("offset_y", self.shadow.offset_y),
            ("spread", self.shadow.spread),
        ] {
            require_finite(path, text, "shadow", key, value)?;
        }
        require_non_negative(path, text, "shadow", "blur", self.shadow.blur)?;
        if self.resolve(&self.shadow.color).is_none() {
            return Err(key_error(
                path,
                text,
                "shadow",
                "color",
                format!(
                    "shadow.color is not a hex colour or palette reference: {}",
                    self.shadow.color
                ),
            ));
        }
        Ok(())
    }

    fn validate_surfaces(
        &self,
        path: &Path,
        text: &str,
        doc: Option<&ImDocument<&str>>,
    ) -> Result<(), ConfigError> {
        for (name, style) in &self.surface {
            if !KNOWN_SURFACES.contains(&name.as_str()) {
                return Err(surface_error(
                    path,
                    text,
                    doc,
                    name,
                    &[],
                    "is an unknown surface".to_string(),
                ));
            }
            self.validate_surface(path, text, doc, name, style)?;
        }
        Ok(())
    }

    fn validate_surface(
        &self,
        path: &Path,
        text: &str,
        doc: Option<&ImDocument<&str>>,
        surface: &str,
        style: &SurfaceStyle,
    ) -> Result<(), ConfigError> {
        validate_surface_colour(self, path, text, doc, surface, &["bg"], style.bg.as_deref())?;
        validate_surface_colour(self, path, text, doc, surface, &["fg"], style.fg.as_deref())?;
        validate_surface_colour(
            self,
            path,
            text,
            doc,
            surface,
            &["muted_fg"],
            style.muted_fg.as_deref(),
        )?;
        validate_surface_colour(
            self,
            path,
            text,
            doc,
            surface,
            &["accent"],
            style.accent.as_deref(),
        )?;
        validate_surface_colour(
            self,
            path,
            text,
            doc,
            surface,
            &["rejected"],
            style.rejected.as_deref(),
        )?;
        validate_surface_colour(
            self,
            path,
            text,
            doc,
            surface,
            &["hidden_fg"],
            style.hidden_fg.as_deref(),
        )?;
        validate_surface_colour(
            self,
            path,
            text,
            doc,
            surface,
            &["hover_bg"],
            style.hover_bg.as_deref(),
        )?;
        validate_surface_colour(
            self,
            path,
            text,
            doc,
            surface,
            &["active_bg"],
            style.active_bg.as_deref(),
        )?;
        validate_surface_colour(
            self,
            path,
            text,
            doc,
            surface,
            &["marked_bg"],
            style.marked_bg.as_deref(),
        )?;
        for (class, value) in &style.icon {
            validate_surface_colour(
                self,
                path,
                text,
                doc,
                surface,
                &["icon", class],
                Some(value),
            )?;
        }
        if let Some(family) = &style.font.family {
            if family.trim().is_empty() {
                return Err(surface_error(
                    path,
                    text,
                    doc,
                    surface,
                    &["font", "family"],
                    "must not be empty".to_string(),
                ));
            }
        }
        validate_surface_positive(path, text, doc, surface, &["font", "size"], style.font.size)?;
        validate_surface_positive(
            path,
            text,
            doc,
            surface,
            &["font", "weight"],
            style.font.weight,
        )?;
        validate_surface_positive(
            path,
            text,
            doc,
            surface,
            &["heading", "size"],
            style.heading.size,
        )?;
        validate_surface_colour(
            self,
            path,
            text,
            doc,
            surface,
            &["heading", "color"],
            style.heading.color.as_deref(),
        )?;
        validate_surface_non_negative(
            path,
            text,
            doc,
            surface,
            &["heading", "margin_top"],
            style.heading.margin_top,
        )?;
        validate_surface_non_negative(
            path,
            text,
            doc,
            surface,
            &["heading", "padding_top"],
            style.heading.padding_top,
        )?;
        validate_surface_colour(
            self,
            path,
            text,
            doc,
            surface,
            &["heading", "border_color"],
            style.heading.border_color.as_deref(),
        )?;
        validate_surface_non_negative(
            path,
            text,
            doc,
            surface,
            &["heading", "border_width"],
            style.heading.border_width,
        )?;
        validate_surface_colour(
            self,
            path,
            text,
            doc,
            surface,
            &["border", "color"],
            style.border.color.as_deref(),
        )?;
        validate_surface_non_negative(
            path,
            text,
            doc,
            surface,
            &["border", "width"],
            style.border.width,
        )?;
        validate_surface_colour(
            self,
            path,
            text,
            doc,
            surface,
            &["border", "focus_color"],
            style.border.focus_color.as_deref(),
        )?;
        validate_surface_non_negative(
            path,
            text,
            doc,
            surface,
            &["border", "focus_width"],
            style.border.focus_width,
        )?;
        validate_surface_non_negative(path, text, doc, surface, &["radius"], style.radius)?;
        validate_surface_unit(path, text, doc, surface, &["opacity"], style.opacity)?;
        let shape = &style.shape;
        for (key, value) in [
            ("padding_x", shape.padding_x),
            ("padding_y", shape.padding_y),
            ("item_padding_x", shape.item_padding_x),
            ("item_padding_y", shape.item_padding_y),
            ("control_padding_x", shape.control_padding_x),
            ("control_padding_y", shape.control_padding_y),
            ("option_padding_x", shape.option_padding_x),
            ("option_padding_y", shape.option_padding_y),
            ("button_padding_x", shape.button_padding_x),
            ("button_padding_y", shape.button_padding_y),
            ("gap", shape.gap),
            ("item_gap", shape.item_gap),
            ("control_gap", shape.control_gap),
            ("option_gap", shape.option_gap),
            ("margin_x", shape.margin_x),
            ("margin_y", shape.margin_y),
            ("margin_top", shape.margin_top),
            ("height", shape.height),
            ("min_width", shape.min_width),
            ("min_height", shape.min_height),
            ("row_height", shape.row_height),
            ("icon_width", shape.icon_width),
            ("key_width", shape.key_width),
        ] {
            validate_surface_non_negative(path, text, doc, surface, &["shape", key], value)?;
        }
        validate_surface_unit(
            path,
            text,
            doc,
            surface,
            &["shape", "width_share"],
            shape.width_share,
        )?;
        validate_surface_colour(
            self,
            path,
            text,
            doc,
            surface,
            &["caret", "color"],
            style.caret.color.as_deref(),
        )?;
        validate_surface_non_negative(
            path,
            text,
            doc,
            surface,
            &["caret", "width"],
            style.caret.width,
        )?;
        validate_surface_non_negative(
            path,
            text,
            doc,
            surface,
            &["caret", "height"],
            style.caret.height,
        )?;
        validate_surface_colour(
            self,
            path,
            text,
            doc,
            surface,
            &["separator", "color"],
            style.separator.color.as_deref(),
        )?;
        validate_surface_non_negative(
            path,
            text,
            doc,
            surface,
            &["separator", "height"],
            style.separator.height,
        )?;
        validate_surface_non_negative(
            path,
            text,
            doc,
            surface,
            &["separator", "margin_x"],
            style.separator.margin_x,
        )?;
        validate_surface_non_negative(
            path,
            text,
            doc,
            surface,
            &["separator", "margin_y"],
            style.separator.margin_y,
        )?;
        validate_surface_colour(
            self,
            path,
            text,
            doc,
            surface,
            &["shadow", "color"],
            style.shadow.color.as_deref(),
        )?;
        validate_surface_finite(
            path,
            text,
            doc,
            surface,
            &["shadow", "offset_x"],
            style.shadow.offset_x,
        )?;
        validate_surface_finite(
            path,
            text,
            doc,
            surface,
            &["shadow", "offset_y"],
            style.shadow.offset_y,
        )?;
        validate_surface_non_negative(
            path,
            text,
            doc,
            surface,
            &["shadow", "blur"],
            style.shadow.blur,
        )?;
        validate_surface_finite(
            path,
            text,
            doc,
            surface,
            &["shadow", "spread"],
            style.shadow.spread,
        )
    }

    fn group(&self, name: &str) -> Option<&BTreeMap<String, String>> {
        match name {
            "region" => Some(&self.region),
            "row" => Some(&self.row),
            "icon" => Some(&self.icon),
            _ => None,
        }
    }

    /// Resolve a token value to a hex colour.
    pub fn resolve<'a>(&'a self, value: &'a str) -> Option<&'a str> {
        if is_hex(value) {
            return Some(value);
        }
        let name = value.strip_prefix("palette.")?;
        self.palette.get(name).map(String::as_str)
    }

    /// Resolve a token by its group and name, for example `row`, `cursor_bg`.
    pub fn color(&self, group: &str, name: &str) -> Option<&str> {
        self.resolve(self.group(group)?.get(name)?)
    }
}

/// True for `#rgb`, `#rrggbb`, or `#rrggbbaa`.
fn is_hex(value: &str) -> bool {
    let Some(digits) = value.strip_prefix('#') else {
        return false;
    };
    matches!(digits.len(), 3 | 6 | 8) && digits.chars().all(|c| c.is_ascii_hexdigit())
}

/// Build an error for one key and point it at the key line when found.
fn key_error(path: &Path, text: &str, section: &str, key: &str, message: String) -> ConfigError {
    ConfigError::new(path.to_path_buf(), line_of_key(text, section, key), message)
}

/// Reject a number that is `nan` or `inf`.
fn require_finite(
    path: &Path,
    text: &str,
    section: &str,
    key: &str,
    value: f32,
) -> Result<(), ConfigError> {
    if value.is_finite() {
        return Ok(());
    }
    Err(key_error(
        path,
        text,
        section,
        key,
        format!("{section}.{key} must be a finite number: {value}"),
    ))
}

/// Reject a number that is negative.
fn require_non_negative(
    path: &Path,
    text: &str,
    section: &str,
    key: &str,
    value: f32,
) -> Result<(), ConfigError> {
    require_finite(path, text, section, key, value)?;
    if value < 0.0 {
        return Err(key_error(
            path,
            text,
            section,
            key,
            format!("{section}.{key} must be zero or larger: {value}"),
        ));
    }
    Ok(())
}

/// The one-based line of `key` in `section` (D-248, N-50).
///
/// The scan runs once over the text. A table header sets the current section,
/// and a key line starts with the key name followed by `=`.
fn line_of_key(text: &str, section: &str, key: &str) -> Option<usize> {
    let mut current = "";
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if let Some(header) = trimmed.strip_prefix('[') {
            current = header
                .split_once(']')
                .map_or(header, |(name, _)| name)
                .trim();
            continue;
        }
        if current == section && starts_key(trimmed, key) {
            return Some(index + 1);
        }
        if current.is_empty() && starts_root_section_key(trimmed, section, key) {
            return Some(index + 1);
        }
    }
    None
}

/// True when the line starts with `key` and then `=`.
fn starts_key(line: &str, key: &str) -> bool {
    line.strip_prefix(key)
        .map(|rest| rest.trim_start().starts_with('='))
        .unwrap_or(false)
}

/// True for a root dotted key or an inline table that holds `section.key`.
fn starts_root_section_key(line: &str, section: &str, key: &str) -> bool {
    let Some(rest) = line.strip_prefix(section) else {
        return false;
    };
    if let Some(rest) = rest.strip_prefix('.') {
        return starts_key(rest.trim_start(), key);
    }
    let Some(value) = rest.trim_start().strip_prefix('=') else {
        return false;
    };
    let Some(body) = value.trim_start().strip_prefix('{') else {
        return false;
    };
    body.split(',').any(|field| starts_key(field.trim(), key))
}

/// Build a surface error with its full key path and nested line.
fn surface_error(
    path: &Path,
    text: &str,
    doc: Option<&ImDocument<&str>>,
    surface: &str,
    key: &[&str],
    detail: String,
) -> ConfigError {
    let mut name = format!("surface.{surface}");
    for part in key {
        name.push('.');
        name.push_str(part);
    }
    let mut segments = Vec::with_capacity(key.len() + 2);
    segments.push("surface");
    segments.push(surface);
    segments.extend_from_slice(key);
    let line = doc.and_then(|doc| line_of_path(doc, text, &segments));
    ConfigError::new(path.to_path_buf(), line, format!("{name} {detail}"))
}

/// Validate a surface colour or icon value through `Theme::resolve`.
fn validate_surface_colour(
    theme: &Theme,
    path: &Path,
    text: &str,
    doc: Option<&ImDocument<&str>>,
    surface: &str,
    key: &[&str],
    value: Option<&str>,
) -> Result<(), ConfigError> {
    let Some(value) = value else {
        return Ok(());
    };
    if theme.resolve(value).is_none() {
        return Err(surface_error(
            path,
            text,
            doc,
            surface,
            key,
            format!("is not a hex colour or palette reference: {value}"),
        ));
    }
    Ok(())
}

/// Reject a surface number that is not finite.
fn surface_number_finite(
    path: &Path,
    text: &str,
    doc: Option<&ImDocument<&str>>,
    surface: &str,
    key: &[&str],
    value: f32,
) -> Result<(), ConfigError> {
    if value.is_finite() {
        return Ok(());
    }
    Err(surface_error(
        path,
        text,
        doc,
        surface,
        key,
        format!("must be a finite number: {value}"),
    ))
}

/// Reject a surface number that is finite and positive.
fn validate_surface_positive(
    path: &Path,
    text: &str,
    doc: Option<&ImDocument<&str>>,
    surface: &str,
    key: &[&str],
    value: Option<f32>,
) -> Result<(), ConfigError> {
    let Some(value) = value else {
        return Ok(());
    };
    surface_number_finite(path, text, doc, surface, key, value)?;
    if value > 0.0 {
        return Ok(());
    }
    Err(surface_error(
        path,
        text,
        doc,
        surface,
        key,
        format!("must be larger than 0: {value}"),
    ))
}

/// Reject a surface number that is finite and zero or positive.
fn validate_surface_non_negative(
    path: &Path,
    text: &str,
    doc: Option<&ImDocument<&str>>,
    surface: &str,
    key: &[&str],
    value: Option<f32>,
) -> Result<(), ConfigError> {
    let Some(value) = value else {
        return Ok(());
    };
    surface_number_finite(path, text, doc, surface, key, value)?;
    if value >= 0.0 {
        return Ok(());
    }
    Err(surface_error(
        path,
        text,
        doc,
        surface,
        key,
        format!("must be zero or larger: {value}"),
    ))
}

/// Reject a surface number that is finite and between 0 and 1.
fn validate_surface_unit(
    path: &Path,
    text: &str,
    doc: Option<&ImDocument<&str>>,
    surface: &str,
    key: &[&str],
    value: Option<f32>,
) -> Result<(), ConfigError> {
    let Some(value) = value else {
        return Ok(());
    };
    surface_number_finite(path, text, doc, surface, key, value)?;
    if (0.0..=1.0).contains(&value) {
        return Ok(());
    }
    Err(surface_error(
        path,
        text,
        doc,
        surface,
        key,
        format!("must be between 0 and 1: {value}"),
    ))
}

/// Reject a surface number that is not finite.
fn validate_surface_finite(
    path: &Path,
    text: &str,
    doc: Option<&ImDocument<&str>>,
    surface: &str,
    key: &[&str],
    value: Option<f32>,
) -> Result<(), ConfigError> {
    let Some(value) = value else {
        return Ok(());
    };
    surface_number_finite(path, text, doc, surface, key, value)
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

/// Wrap a serde error that sits under `surface` with its TOML path.
fn theme_serde_error(
    path: &Path,
    text: &str,
    error: &toml::de::Error,
    doc: Option<&ImDocument<&str>>,
) -> ConfigError {
    if let (Some(doc), Some(span)) = (doc, error.span()) {
        if let Some(segments) = path_at_offset(doc, span.start) {
            if segments.first().map(String::as_str) == Some("surface") {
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
        }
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
        if let Some(child) = item.as_table_like() {
            if let Some(deeper) = find_path_at_offset(child, offset, prefix) {
                if best
                    .as_ref()
                    .map_or(true, |current| deeper.len() >= current.len())
                {
                    best = Some(deeper);
                }
            }
        }
        prefix.pop();
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_theme_resolves_every_token() {
        let path = Path::new("/tmp/theme.toml");
        let theme = Theme::from_text(path, defaults::THEME_TEXT).unwrap();
        assert_eq!(theme.color("row", "cursor_bg"), Some("#382f24"));
        assert_eq!(theme.color("icon", "broken"), Some("#e06c75"));
        assert_eq!(theme.color("region", "status_bg"), Some("#0f1115"));
        // The preview looks like the sidebar, and the left border marks it
        // (R-1).
        assert_eq!(
            theme.color("region", "preview_bg"),
            theme.color("region", "sidebar_bg")
        );
    }

    #[test]
    fn an_old_theme_file_with_the_preview_key_loads() {
        let text = "[palette]\nbg = \"#14161a\"\nsidebar = \"#0f1115\"\n\n[region]\nsidebar_bg = \"palette.sidebar\"\npane_bg = \"palette.bg\"\npreview_bg = \"palette.sidebar\"\nborder = \"palette.sidebar\"\n";
        let theme = Theme::from_text(Path::new("/tmp/theme.toml"), text).unwrap();
        assert_eq!(theme.color("region", "preview_bg"), Some("#0f1115"));
        assert_eq!(theme.color("region", "status_bg"), None);
    }

    #[test]
    fn a_dangling_reference_fails() {
        let text = "[palette]\nbg = \"#000000\"\n\n[row]\nname = \"palette.missing\"\n";
        let error = Theme::from_text(Path::new("/tmp/theme.toml"), text).unwrap_err();
        assert!(
            error.message.contains("palette.missing"),
            "{}",
            error.message
        );
    }

    #[test]
    fn a_bad_colour_fails() {
        let text = "[palette]\nbg = \"black\"\n";
        assert!(Theme::from_text(Path::new("/tmp/theme.toml"), text).is_err());
        assert!(is_hex("#abc") && is_hex("#aabbcc"));
        assert!(!is_hex("#abcd"));
    }

    #[test]
    fn an_old_theme_text_keeps_the_new_defaults() {
        let text = "[palette]\nbg = \"#14161a\"\n\n[region]\nsidebar_bg = \"palette.bg\"\npreview_bg = \"palette.bg\"\n";
        let theme = Theme::from_text(Path::new("/tmp/theme.toml"), text).unwrap();
        assert_eq!(
            theme.border,
            BorderTokens {
                width: 1.0,
                focus_width: 2.0,
            }
        );
        assert_eq!(
            theme.radius,
            RadiusTokens {
                panel: 0.0,
                control: 0.0,
                row: 0.0,
            }
        );
        assert_eq!(
            theme.shadow,
            ShadowTokens {
                color: "#00000000".to_string(),
                offset_x: 0.0,
                offset_y: 0.0,
                blur: 0.0,
                spread: 0.0,
            }
        );
    }

    #[test]
    fn the_new_sections_parse_their_values() {
        let text = "[palette]\nbg = \"#14161a\"\ntransparent = \"#00000000\"\n\n[border]\nwidth = 0.0\nfocus_width = 3.0\n\n[radius]\npanel = 8.0\ncontrol = 4.0\nrow = 2.0\n\n[shadow]\ncolor = \"palette.transparent\"\noffset_x = 1.0\noffset_y = -2.0\nblur = 6.0\nspread = 1.0\n";
        let theme = Theme::from_text(Path::new("/tmp/theme.toml"), text).unwrap();
        assert_eq!(theme.border.width, 0.0);
        assert_eq!(theme.border.focus_width, 3.0);
        assert_eq!(theme.radius.panel, 8.0);
        assert_eq!(theme.radius.control, 4.0);
        assert_eq!(theme.radius.row, 2.0);
        assert_eq!(theme.shadow.color, "palette.transparent");
        assert_eq!(theme.shadow.offset_x, 1.0);
        assert_eq!(theme.shadow.offset_y, -2.0);
        assert_eq!(theme.shadow.blur, 6.0);
        assert_eq!(theme.shadow.spread, 1.0);
    }

    #[test]
    fn alpha_hex_colours_are_valid() {
        assert!(is_hex("#aabbccdd"));
        assert!(is_hex("#00000000"));
        assert!(!is_hex("#abcd"));
        let text = "[palette]\nbg = \"#14161aff\"\nclear = \"#00000000\"\n\n[shadow]\ncolor = \"#00000080\"\n";
        let theme = Theme::from_text(Path::new("/tmp/theme.toml"), text).unwrap();
        assert_eq!(
            theme.palette.get("clear").map(String::as_str),
            Some("#00000000")
        );
        assert_eq!(theme.shadow.color, "#00000080");
        assert_eq!(theme.resolve(&theme.shadow.color), Some("#00000080"));
    }

    #[test]
    fn a_bad_alpha_colour_reports_its_line() {
        let text = "[palette]\nbg = \"#14161aff\"\nbad = \"#abcd\"\n";
        let error = Theme::from_text(Path::new("/tmp/theme.toml"), text).unwrap_err();
        assert_eq!(error.line, Some(3));
        assert!(error.message.contains("palette.bad"), "{}", error.message);
        assert!(error.message.contains("#abcd"), "{}", error.message);
    }

    #[test]
    fn a_negative_size_reports_its_line() {
        let cases = [
            ("[text]\nsize = -1.0\n", 2, "text.size"),
            ("[border]\nwidth = -1.0\n", 2, "border.width"),
            ("[border]\nfocus_width = -1.0\n", 2, "border.focus_width"),
            ("[radius]\npanel = -1.0\n", 2, "radius.panel"),
            ("[radius]\ncontrol = -1.0\n", 2, "radius.control"),
            ("[radius]\nrow = -1.0\n", 2, "radius.row"),
            ("[shadow]\nblur = -1.0\n", 2, "shadow.blur"),
        ];
        for (text, line, key) in cases {
            let error = Theme::from_text(Path::new("/tmp/theme.toml"), text).unwrap_err();
            assert_eq!(error.line, Some(line), "{key}: {}", error.message);
            assert!(error.message.contains(key), "{key}: {}", error.message);
        }
    }

    #[test]
    fn a_non_finite_number_reports_its_line() {
        let cases = [
            ("[text]\nsize = nan\n", 2, "text.size"),
            ("[text]\nsize = inf\n", 2, "text.size"),
            ("[border]\nwidth = nan\n", 2, "border.width"),
            ("[border]\nfocus_width = inf\n", 2, "border.focus_width"),
            ("[radius]\npanel = nan\n", 2, "radius.panel"),
            ("[radius]\ncontrol = inf\n", 2, "radius.control"),
            ("[radius]\nrow = nan\n", 2, "radius.row"),
            ("[shadow]\noffset_x = inf\n", 2, "shadow.offset_x"),
            ("[shadow]\noffset_y = nan\n", 2, "shadow.offset_y"),
            ("[shadow]\nblur = inf\n", 2, "shadow.blur"),
            ("[shadow]\nspread = nan\n", 2, "shadow.spread"),
        ];
        for (text, line, key) in cases {
            let error = Theme::from_text(Path::new("/tmp/theme.toml"), text).unwrap_err();
            assert_eq!(error.line, Some(line), "{key}: {}", error.message);
            assert!(error.message.contains(key), "{key}: {}", error.message);
        }
    }

    #[test]
    fn a_shadow_palette_reference_resolves() {
        let text = "[palette]\nclear = \"#00000000\"\n\n[shadow]\ncolor = \"palette.clear\"\n";
        let theme = Theme::from_text(Path::new("/tmp/theme.toml"), text).unwrap();
        assert_eq!(theme.shadow.color, "palette.clear");
        assert_eq!(theme.resolve(&theme.shadow.color), Some("#00000000"));
    }

    #[test]
    fn a_dangling_shadow_reference_reports_its_line() {
        let text = "[palette]\nbg = \"#000000\"\n\n[shadow]\ncolor = \"palette.missing\"\n";
        let error = Theme::from_text(Path::new("/tmp/theme.toml"), text).unwrap_err();
        assert_eq!(error.line, Some(5));
        assert!(error.message.contains("shadow.color"), "{}", error.message);
        assert!(
            error.message.contains("palette.missing"),
            "{}",
            error.message
        );
    }

    #[test]
    fn every_semantic_error_reports_its_line() {
        let cases = [
            ("[palette]\nbg = \"black\"\n", 2, "palette.bg"),
            ("[row]\nname = \"palette.missing\"\n", 2, "row.name"),
            ("[text]\nsize = 0.0\n", 2, "text.size"),
            ("[border]\nwidth = -1.0\n", 2, "border.width"),
            ("[radius]\npanel = -1.0\n", 2, "radius.panel"),
            ("[shadow]\ncolor = \"black\"\n", 2, "shadow.color"),
            ("[shadow]\nblur = -1.0\n", 2, "shadow.blur"),
        ];
        for (text, line, key) in cases {
            let error = Theme::from_text(Path::new("/tmp/theme.toml"), text).unwrap_err();
            assert_eq!(error.line, Some(line), "{key}: {}", error.message);
            assert!(error.message.contains(key), "{key}: {}", error.message);
        }
    }

    #[test]
    fn a_line_lookup_follows_the_section() {
        let text = "[palette]\ncolor = \"#000000\"\n\n[border]\nwidth = 1.0\n\n[shadow]\ncolor = \"black\"\n";
        let error = Theme::from_text(Path::new("/tmp/theme.toml"), text).unwrap_err();
        assert_eq!(error.line, Some(8));
        assert!(error.message.contains("shadow.color"), "{}", error.message);
    }

    #[test]
    fn a_palette_with_five_thousand_entries_loads() {
        let mut text = String::from("[palette]\n");
        for index in 0..5_000 {
            text.push_str(&format!("c{index} = \"#{index:06x}\"\n"));
        }
        let theme = Theme::from_text(Path::new("/tmp/theme.toml"), &text).unwrap();
        assert_eq!(theme.palette.len(), 5_000);
        assert_eq!(
            theme.palette.get("c4999").map(String::as_str),
            Some("#001387")
        );
    }

    #[test]
    fn the_known_surface_names_match_the_design() {
        assert_eq!(KNOWN_SURFACES.len(), 33);
        let expected = [
            "window",
            "sidebar",
            "pane",
            "pane_empty",
            "pane_header",
            "prompt",
            "tabbar",
            "status",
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
            "input_field",
            "search_bar",
            "search_field",
            "search_modal",
            "drag",
            "picker_window",
            "picker_path",
            "picker_places",
            "picker_entries",
            "picker_filter",
            "picker_choices",
            "picker_save",
            "picker_new_folder",
            "picker_dialog",
            "picker_messages",
        ];
        assert_eq!(KNOWN_SURFACES, &expected[..]);
        for &name in KNOWN_SURFACES {
            let text = format!("[surface.{name}]\nbg = \"#010203\"\n");
            let theme = Theme::from_text(Path::new("/tmp/theme.toml"), &text).unwrap();
            assert_eq!(
                theme
                    .surface
                    .get(name)
                    .and_then(|style| style.bg.as_deref()),
                Some("#010203"),
                "{name}"
            );
        }
    }

    #[test]
    fn a_full_surface_table_parses_every_field_group() {
        let text = r##"[palette]
bg = "#101010"
fg = "#e0e0e0"
muted = "#808080"
accent = "#00aaff"
rejected = "#ff0000"
hidden = "#707070"
hover = "#202020"
active = "#303030"
marked = "#404040"

[surface.palette]
bg = "palette.bg"
fg = "palette.fg"
muted_fg = "palette.muted"
accent = "#00aaff"
rejected = "palette.rejected"
hidden_fg = "palette.hidden"
hover_bg = "palette.hover"
active_bg = "palette.active"
marked_bg = "palette.marked"
opacity = 0.5
icon.dir = "palette.accent"
icon.file = "#ffffff"
font.family = "Inter"
font.size = 14.0
font.weight = 500.0
heading.size = 12.0
heading.color = "palette.muted"
heading.margin_top = 4.0
heading.padding_top = 6.0
heading.border_color = "palette.muted"
heading.border_width = 1.5
border.color = "palette.muted"
border.width = 1.0
border.focus_color = "palette.accent"
border.focus_width = 2.5
radius = 3.0
shape.padding_x = 8.0
shape.padding_y = 6.0
shape.item_padding_x = 6.0
shape.item_padding_y = 2.0
shape.control_padding_x = 7.0
shape.control_padding_y = 3.0
shape.option_padding_x = 12.0
shape.option_padding_y = 2.0
shape.button_padding_x = 12.0
shape.button_padding_y = 4.0
shape.gap = 2.0
shape.item_gap = 8.0
shape.control_gap = 9.0
shape.option_gap = 1.0
shape.margin_x = 0.5
shape.margin_y = 1.5
shape.margin_top = 4.5
shape.height = 20.0
shape.min_width = 220.0
shape.min_height = 40.0
shape.row_height = 21.0
shape.icon_width = 16.0
shape.key_width = 60.0
shape.width_share = 0.55
caret.color = "palette.accent"
caret.width = 2.0
caret.height = 16.0
separator.color = "palette.muted"
separator.height = 1.0
separator.margin_x = 4.0
separator.margin_y = 2.0
shadow.color = "#00000080"
shadow.offset_x = -1.0
shadow.offset_y = 2.0
shadow.blur = 6.0
shadow.spread = -0.5
"##;
        let theme = Theme::from_text(Path::new("/tmp/theme.toml"), text).unwrap();
        let style = theme.surface.get("palette").unwrap();
        assert_eq!(style.bg.as_deref(), Some("palette.bg"));
        assert_eq!(style.fg.as_deref(), Some("palette.fg"));
        assert_eq!(style.muted_fg.as_deref(), Some("palette.muted"));
        assert_eq!(style.accent.as_deref(), Some("#00aaff"));
        assert_eq!(style.rejected.as_deref(), Some("palette.rejected"));
        assert_eq!(style.hidden_fg.as_deref(), Some("palette.hidden"));
        assert_eq!(style.hover_bg.as_deref(), Some("palette.hover"));
        assert_eq!(style.active_bg.as_deref(), Some("palette.active"));
        assert_eq!(style.marked_bg.as_deref(), Some("palette.marked"));
        assert_eq!(style.opacity, Some(0.5));
        assert_eq!(
            style.icon.get("dir").map(String::as_str),
            Some("palette.accent")
        );
        assert_eq!(style.icon.get("file").map(String::as_str), Some("#ffffff"));
        assert_eq!(
            style.font,
            SurfaceFont {
                family: Some("Inter".to_string()),
                size: Some(14.0),
                weight: Some(500.0),
            }
        );
        assert_eq!(
            style.heading,
            SurfaceHeading {
                size: Some(12.0),
                color: Some("palette.muted".to_string()),
                margin_top: Some(4.0),
                padding_top: Some(6.0),
                border_color: Some("palette.muted".to_string()),
                border_width: Some(1.5),
            }
        );
        assert_eq!(
            style.border,
            SurfaceBorder {
                color: Some("palette.muted".to_string()),
                width: Some(1.0),
                focus_color: Some("palette.accent".to_string()),
                focus_width: Some(2.5),
            }
        );
        assert_eq!(style.radius, Some(3.0));
        assert_eq!(
            style.shape,
            SurfaceShape {
                padding_x: Some(8.0),
                padding_y: Some(6.0),
                item_padding_x: Some(6.0),
                item_padding_y: Some(2.0),
                control_padding_x: Some(7.0),
                control_padding_y: Some(3.0),
                option_padding_x: Some(12.0),
                option_padding_y: Some(2.0),
                button_padding_x: Some(12.0),
                button_padding_y: Some(4.0),
                gap: Some(2.0),
                item_gap: Some(8.0),
                control_gap: Some(9.0),
                option_gap: Some(1.0),
                margin_x: Some(0.5),
                margin_y: Some(1.5),
                margin_top: Some(4.5),
                height: Some(20.0),
                min_width: Some(220.0),
                min_height: Some(40.0),
                row_height: Some(21.0),
                icon_width: Some(16.0),
                key_width: Some(60.0),
                width_share: Some(0.55),
            }
        );
        assert_eq!(
            style.caret,
            SurfaceCaret {
                color: Some("palette.accent".to_string()),
                width: Some(2.0),
                height: Some(16.0),
            }
        );
        assert_eq!(
            style.separator,
            SurfaceSeparator {
                color: Some("palette.muted".to_string()),
                height: Some(1.0),
                margin_x: Some(4.0),
                margin_y: Some(2.0),
            }
        );
        assert_eq!(
            style.shadow,
            SurfaceShadow {
                color: Some("#00000080".to_string()),
                offset_x: Some(-1.0),
                offset_y: Some(2.0),
                blur: Some(6.0),
                spread: Some(-0.5),
            }
        );
    }

    #[test]
    fn surface_values_parse_from_nested_headers_dotted_keys_and_inline_tables() {
        let nested = "[surface.palette]\nbg = \"#111111\"\n\n[surface.palette.font]\nsize = 12.0\n\n[surface.palette.shape]\nrow_height = 21.0\n";
        let theme = Theme::from_text(Path::new("/tmp/theme.toml"), nested).unwrap();
        let style = theme.surface.get("palette").unwrap();
        assert_eq!(style.bg.as_deref(), Some("#111111"));
        assert_eq!(style.font.size, Some(12.0));
        assert_eq!(style.shape.row_height, Some(21.0));

        let dotted = "surface.palette.font.size = 13.0\nsurface.palette.heading.size = 11.0\n";
        let theme = Theme::from_text(Path::new("/tmp/theme.toml"), dotted).unwrap();
        let style = theme.surface.get("palette").unwrap();
        assert_eq!(style.font.size, Some(13.0));
        assert_eq!(style.heading.size, Some(11.0));

        let inline = "[surface]\npalette = { bg = \"#222222\", font = { family = \"Mono\", size = 14.0 }, heading = { size = 10.0 } }\n";
        let theme = Theme::from_text(Path::new("/tmp/theme.toml"), inline).unwrap();
        let style = theme.surface.get("palette").unwrap();
        assert_eq!(style.bg.as_deref(), Some("#222222"));
        assert_eq!(style.font.family.as_deref(), Some("Mono"));
        assert_eq!(style.font.size, Some(14.0));
        assert_eq!(style.heading.size, Some(10.0));
    }

    #[test]
    fn a_theme_without_surface_tables_keeps_the_surface_map_empty() {
        let text = "[palette]\nbg = \"#14161a\"\n\n[region]\nsidebar_bg = \"palette.bg\"\n";
        let theme = Theme::from_text(Path::new("/tmp/theme.toml"), text).unwrap();
        assert!(theme.surface.is_empty());
        assert_eq!(theme.text, ThemeText::default());
    }

    #[test]
    fn empty_surface_tables_are_valid() {
        let path = Path::new("/tmp/theme.toml");
        let theme = Theme::from_text(path, "[surface]\n").unwrap();
        assert!(theme.surface.is_empty());

        let text = "[surface]\n\n[surface.palette]\nfont = {}\nheading = {}\nborder = {}\nshape = {}\ncaret = {}\nseparator = {}\nshadow = {}\n";
        let theme = Theme::from_text(path, text).unwrap();
        assert_eq!(theme.surface.get("palette"), Some(&SurfaceStyle::default()));
    }

    #[test]
    fn an_unknown_surface_names_the_file_line_and_surface() {
        let path = Path::new("/tmp/theme.toml");
        let cases = [
            ("[surface.typo]\nbg = \"#ffffff\"\n", 1),
            ("[surface.typo.font]\nsize = 12.0\n", 1),
            ("[surface]\ntypo = { bg = \"#ffffff\" }\n", 2),
            ("[surface]\ntypo.bg = \"#ffffff\"\n", 2),
            ("surface.typo.bg = \"#ffffff\"\n", 1),
            ("surface = { typo = { bg = \"#ffffff\" } }\n", 1),
        ];
        for (text, line) in cases {
            let error = Theme::from_text(path, text).unwrap_err();
            assert_eq!(error.path, path);
            assert_eq!(error.file_name(), "theme.toml");
            assert_eq!(error.line, Some(line), "{text}: {}", error.message);
            assert!(
                error.message.contains("surface.typo"),
                "{text}: {}",
                error.message
            );
            assert!(
                error.message.contains("unknown surface"),
                "{text}: {}",
                error.message
            );
        }
    }

    #[test]
    fn an_unknown_surface_key_reports_the_surface_path_and_line() {
        let path = Path::new("/tmp/theme.toml");
        let cases = [
            (
                "[surface.palette]\nbogus = 1.0\n",
                2,
                "surface.palette.bogus",
            ),
            (
                "[surface.palette.font]\nbogus = 1.0\n",
                2,
                "surface.palette.font.bogus",
            ),
            (
                "[surface.palette]\nfont.bogus = 1.0\n",
                2,
                "surface.palette.font.bogus",
            ),
            (
                "surface.palette.font.bogus = 1.0\n",
                1,
                "surface.palette.font.bogus",
            ),
            (
                "[surface]\npalette = { font = { bogus = 1.0 } }\n",
                2,
                "surface.palette.font.bogus",
            ),
            (
                "[surface]\npalette = { font.bogus = 1.0 }\n",
                2,
                "surface.palette.font.bogus",
            ),
        ];
        for (text, line, key) in cases {
            let error = Theme::from_text(path, text).unwrap_err();
            assert_eq!(error.path, path);
            assert_eq!(error.line, Some(line), "{key}: {text}: {}", error.message);
            assert!(
                error.message.contains(key),
                "{key}: {text}: {}",
                error.message
            );
            assert!(
                error.message.contains("unknown field"),
                "{key}: {text}: {}",
                error.message
            );
        }
    }

    #[test]
    fn a_bad_surface_value_type_wraps_the_surface_path() {
        let path = Path::new("/tmp/theme.toml");
        let cases = [
            ("[surface.palette]\nfont = 1.0\n", 2, "surface.palette.font"),
            ("[surface.palette]\nbg = 5\n", 2, "surface.palette.bg"),
            (
                "[surface]\npalette = { font = { size = \"big\" } }\n",
                2,
                "surface.palette.font.size",
            ),
        ];
        for (text, line, key) in cases {
            let error = Theme::from_text(path, text).unwrap_err();
            assert_eq!(error.path, path);
            assert_eq!(error.line, Some(line), "{key}: {text}: {}", error.message);
            assert!(
                error.message.contains(key),
                "{key}: {text}: {}",
                error.message
            );
        }
    }

    #[test]
    fn nested_surface_errors_report_the_line_for_every_toml_form() {
        let path = Path::new("/tmp/theme.toml");
        let cases = [
            ("[surface.palette]\nfont.size = -1.0\n", 2),
            ("[surface.palette.font]\nsize = -1.0\n", 2),
            ("[surface]\npalette.font.size = -1.0\n", 2),
            ("surface.palette.font.size = -1.0\n", 1),
            ("[surface]\npalette = { font = { size = -1.0 } }\n", 2),
            ("[surface]\npalette = { font.size = -1.0 }\n", 2),
            ("surface = { palette = { font = { size = -1.0 } } }\n", 1),
        ];
        for (text, line) in cases {
            let error = Theme::from_text(path, text).unwrap_err();
            assert_eq!(error.path, path);
            assert_eq!(error.line, Some(line), "{text}: {}", error.message);
            assert!(
                error.message.contains("surface.palette.font.size"),
                "{text}: {}",
                error.message
            );
        }
    }

    #[test]
    fn a_bad_surface_colour_reports_the_surface_key_and_line() {
        let keys = [
            "bg",
            "fg",
            "muted_fg",
            "accent",
            "rejected",
            "hidden_fg",
            "hover_bg",
            "active_bg",
            "marked_bg",
            "heading.color",
            "heading.border_color",
            "border.color",
            "border.focus_color",
            "icon.dir",
            "caret.color",
            "separator.color",
            "shadow.color",
        ];
        let path = Path::new("/tmp/theme.toml");
        for key in keys {
            for bad in ["black", "#abcd"] {
                let text = format!("[surface.palette]\n{key} = \"{bad}\"\n");
                let error = Theme::from_text(path, &text).unwrap_err();
                let expected = format!("surface.palette.{key}");
                assert_eq!(error.path, path);
                assert_eq!(error.line, Some(2), "{key}: {}", error.message);
                assert!(
                    error.message.contains(&expected),
                    "{expected}: {}",
                    error.message
                );
                assert!(error.message.contains(bad), "{bad}: {}", error.message);
            }
        }
        let text = "[surface.palette]\naccent = \"palette.missing\"\n";
        let error = Theme::from_text(path, text).unwrap_err();
        assert_eq!(error.line, Some(2));
        assert!(
            error.message.contains("surface.palette.accent"),
            "{}",
            error.message
        );
        assert!(
            error.message.contains("palette.missing"),
            "{}",
            error.message
        );
    }

    #[test]
    fn surface_sizes_and_weights_must_be_positive() {
        let path = Path::new("/tmp/theme.toml");
        for key in ["font.size", "font.weight", "heading.size"] {
            for bad in ["0.0", "-1.0", "nan", "inf"] {
                let text = format!("[surface.palette]\n{key} = {bad}\n");
                let error = Theme::from_text(path, &text).unwrap_err();
                let expected = format!("surface.palette.{key}");
                assert_eq!(error.line, Some(2), "{key}: {}", error.message);
                assert!(
                    error.message.contains(&expected),
                    "{expected}: {}",
                    error.message
                );
            }
        }
    }

    #[test]
    fn surface_unit_ranges_must_stay_between_zero_and_one() {
        let path = Path::new("/tmp/theme.toml");
        for key in ["opacity", "shape.width_share"] {
            for bad in ["-0.1", "1.1", "nan", "inf"] {
                let text = format!("[surface.palette]\n{key} = {bad}\n");
                let error = Theme::from_text(path, &text).unwrap_err();
                let expected = format!("surface.palette.{key}");
                assert_eq!(error.line, Some(2), "{key}: {}", error.message);
                assert!(
                    error.message.contains(&expected),
                    "{expected}: {}",
                    error.message
                );
            }
        }
    }

    #[test]
    fn surface_sizes_and_spacing_must_be_non_negative() {
        let keys = [
            "heading.margin_top",
            "heading.padding_top",
            "heading.border_width",
            "border.width",
            "border.focus_width",
            "radius",
            "shape.padding_x",
            "shape.padding_y",
            "shape.item_padding_x",
            "shape.item_padding_y",
            "shape.control_padding_x",
            "shape.control_padding_y",
            "shape.option_padding_x",
            "shape.option_padding_y",
            "shape.button_padding_x",
            "shape.button_padding_y",
            "shape.gap",
            "shape.item_gap",
            "shape.control_gap",
            "shape.option_gap",
            "shape.margin_x",
            "shape.margin_y",
            "shape.margin_top",
            "shape.height",
            "shape.min_width",
            "shape.min_height",
            "shape.row_height",
            "shape.icon_width",
            "shape.key_width",
            "caret.width",
            "caret.height",
            "separator.height",
            "separator.margin_x",
            "separator.margin_y",
            "shadow.blur",
        ];
        let path = Path::new("/tmp/theme.toml");
        for key in keys {
            for bad in ["-1.0", "nan"] {
                let text = format!("[surface.palette]\n{key} = {bad}\n");
                let error = Theme::from_text(path, &text).unwrap_err();
                let expected = format!("surface.palette.{key}");
                assert_eq!(error.line, Some(2), "{key}: {}", error.message);
                assert!(
                    error.message.contains(&expected),
                    "{expected}: {}",
                    error.message
                );
            }
        }
    }

    #[test]
    fn surface_shadow_offsets_and_spread_must_be_finite() {
        let path = Path::new("/tmp/theme.toml");
        for key in ["shadow.offset_x", "shadow.offset_y", "shadow.spread"] {
            for bad in ["nan", "inf"] {
                let text = format!("[surface.palette]\n{key} = {bad}\n");
                let error = Theme::from_text(path, &text).unwrap_err();
                let expected = format!("surface.palette.{key}");
                assert_eq!(error.line, Some(2), "{key}: {}", error.message);
                assert!(
                    error.message.contains(&expected),
                    "{expected}: {}",
                    error.message
                );
            }
        }
    }

    #[test]
    fn an_empty_surface_font_family_fails() {
        let path = Path::new("/tmp/theme.toml");
        for family in ["", "   "] {
            let text = format!("[surface.palette]\nfont.family = \"{family}\"\n");
            let error = Theme::from_text(path, &text).unwrap_err();
            assert_eq!(error.line, Some(2));
            assert!(
                error.message.contains("surface.palette.font.family"),
                "{}",
                error.message
            );
        }
    }

    #[test]
    fn surface_edge_values_are_valid() {
        let path = Path::new("/tmp/theme.toml");
        let text = "[surface.palette]\nopacity = 0.0\nshape.width_share = 1.0\nfont.size = 1.0\nfont.weight = 1.0\nheading.size = 1.0\nshadow.offset_x = -1.0\nshadow.offset_y = -2.0\nshadow.spread = -0.5\n";
        let theme = Theme::from_text(path, text).unwrap();
        let style = theme.surface.get("palette").unwrap();
        assert_eq!(style.opacity, Some(0.0));
        assert_eq!(style.shape.width_share, Some(1.0));
        assert_eq!(style.font.size, Some(1.0));
        assert_eq!(style.font.weight, Some(1.0));
        assert_eq!(style.heading.size, Some(1.0));

        let text = "[surface.palette]\nopacity = 1.0\nshape.width_share = 0.0\n";
        Theme::from_text(path, text).unwrap();
    }
}
