//! The gpui-kit views. Every gpui name comes from `gpui_prelude` (design
//! section 2).

pub mod accessibility;
pub mod colour;
pub mod dispatch;
pub mod drag_ui;
pub mod dropzone;
pub mod favorite_files;
pub mod gpui_prelude;
pub mod hints;
pub mod icons;
pub mod input;
pub mod keymap_editor;
pub mod layout_metrics;
pub mod menu;
pub mod native_drag;
pub mod notification;
pub mod palette;
pub mod pane;
pub mod picker;
pub mod properties;
pub mod rename;
pub mod root;
pub mod search;
pub mod shell;
pub mod sidebar;
pub mod status;
pub mod surface;
pub mod tabbar;
pub mod tasks;
pub mod undo;

pub use root::ExternalEvent;

pub use layout_metrics::{LayoutMetrics, LayoutRole, RoleMetrics};
pub use surface::{
    ResolvedBorder, ResolvedCaret, ResolvedFont, ResolvedHeading, ResolvedIcons, ResolvedSection,
    ResolvedSeparator, ResolvedShadow, ResolvedShape, ResolvedSurface, SectionId, resolve_section,
};
