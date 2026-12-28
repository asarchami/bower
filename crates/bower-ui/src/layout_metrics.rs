//! The internal layout geometry of every view and picker role (R-10, AG-1,
//! D-10).
//!
//! The user theme carries colours, type, borders, radii, and shadows.
//! Spacing, column widths, control edges, and overlay shares live here so
//! `theme.toml` stays concise (D-3). W3 defines this complete interface; W4
//! and W5 read it without adding fields.

use crate::gpui_prelude::{Pixels, px};

/// The layout role of one view surface or panel.
///
/// One section style can drive several roles with different paddings and
/// widths (D-3). For example, `palette`, `properties`, and `tasks` all use
/// `OverlayPanel`, but each role holds its own padding and width share.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutRole {
    /// The window frame.
    Window,
    /// The sidebar column.
    Sidebar,
    /// The pane row list.
    Pane,
    /// The empty pane body.
    PaneEmpty,
    /// The pane breadcrumb header.
    PaneHeader,
    /// The input prompt row.
    Prompt,
    /// The tab bar.
    Tabbar,
    /// The status row.
    Status,
    /// The notification column.
    Notices,
    /// A floating tooltip.
    Tooltip,
    /// A context menu card.
    Menu,
    /// The input row panel.
    Input,
    /// One text input field.
    InputField,
    /// The search bar.
    SearchBar,
    /// The recursive search modal.
    SearchModal,
    /// The task list column.
    Tasks,
    /// The command palette column.
    Palette,
    /// The favorite-files column.
    FavoriteFiles,
    /// The undo history column.
    History,
    /// The properties column.
    Properties,
    /// The checksum column.
    Checksum,
    /// The key-hint panel.
    Hint,
    /// The shared floating panel shape.
    Panel,
    /// The drag highlight row.
    Drag,
    /// The picker window frame.
    PickerWindow,
    /// The picker path header.
    PickerPath,
    /// The picker places column.
    PickerPlaces,
    /// The picker entry list.
    PickerEntries,
    /// The picker filter bar.
    PickerFilter,
    /// The picker choice bar.
    PickerChoices,
    /// The picker save bar.
    PickerSave,
    /// The picker new-folder bar.
    PickerNewFolder,
    /// The picker dialog.
    PickerDialog,
    /// The picker message column.
    PickerMessages,
}

/// The geometry of one layout role.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RoleMetrics {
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
    /// The icon box width.
    pub icon_width: Pixels,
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
    /// The key column width of the hint panel.
    pub key_width: Pixels,
    /// The width share between 0 and 1.
    pub width_share: f32,
}

/// The old built-in panel shape: 8 px horizontal, 6 px vertical, 2 px gap.
fn panel(_metrics: &LayoutMetrics) -> RoleMetrics {
    RoleMetrics {
        padding_x: px(8.0),
        padding_y: px(6.0),
        gap: px(2.0),
        ..RoleMetrics::default()
    }
}

fn window_role(_metrics: &LayoutMetrics) -> RoleMetrics {
    RoleMetrics {
        padding_x: px(8.0),
        padding_y: px(4.0),
        ..RoleMetrics::default()
    }
}

fn sidebar_role(_metrics: &LayoutMetrics) -> RoleMetrics {
    RoleMetrics {
        item_gap: px(6.0),
        icon_width: px(18.0),
        indicator_size: px(6.0),
        indicator_gap: px(4.0),
        tooltip_gap: px(4.0),
        ..panel(_metrics)
    }
}

fn pane_role(metrics: &LayoutMetrics) -> RoleMetrics {
    RoleMetrics {
        row_height: metrics.row_height,
        details_size_width: px(80.0),
        details_modified_width: px(140.0),
        details_permissions_width: px(100.0),
        details_owner_width: px(90.0),
        details_group_width: px(90.0),
        details_type_width: px(80.0),
        item_gap: px(6.0),
        icon_width: px(14.0),
        ..RoleMetrics::default()
    }
}

fn pane_empty_role(_metrics: &LayoutMetrics) -> RoleMetrics {
    RoleMetrics {
        padding_x: px(8.0),
        padding_y: px(4.0),
        ..RoleMetrics::default()
    }
}

fn pane_header_role(_metrics: &LayoutMetrics) -> RoleMetrics {
    RoleMetrics {
        padding_x: px(8.0),
        padding_y: px(2.0),
        item_padding_x: px(6.0),
        item_padding_y: px(2.0),
        item_gap: px(6.0),
        gap: px(2.0),
        toolbar_button_size: px(22.0),
        ..RoleMetrics::default()
    }
}

fn prompt_role(_metrics: &LayoutMetrics) -> RoleMetrics {
    RoleMetrics {
        height: px(20.0),
        padding_x: px(8.0),
        ..RoleMetrics::default()
    }
}

fn tabbar_role(_metrics: &LayoutMetrics) -> RoleMetrics {
    RoleMetrics {
        padding_x: px(8.0),
        padding_y: px(4.0),
        gap: px(4.0),
        item_padding_x: px(8.0),
        item_padding_y: px(2.0),
        add_button_size: px(22.0),
        ..RoleMetrics::default()
    }
}

fn status_role(metrics: &LayoutMetrics) -> RoleMetrics {
    RoleMetrics {
        height: metrics.status_height,
        padding_x: px(8.0),
        ..RoleMetrics::default()
    }
}

fn notices_role(_metrics: &LayoutMetrics) -> RoleMetrics {
    RoleMetrics {
        padding_x: px(16.0),
        padding_y: px(12.0),
        gap: px(4.0),
        ..panel(_metrics)
    }
}

fn tooltip_role(metrics: &LayoutMetrics) -> RoleMetrics {
    RoleMetrics {
        width_share: 0.5,
        item_gap: px(10.0),
        key_width: px(60.0),
        ..panel(metrics)
    }
}

fn palette_role(_metrics: &LayoutMetrics) -> RoleMetrics {
    RoleMetrics {
        width_share: 0.55,
        item_padding_x: px(6.0),
        item_gap: px(8.0),
        ..panel(_metrics)
    }
}

fn tasks_role(_metrics: &LayoutMetrics) -> RoleMetrics {
    RoleMetrics {
        padding_x: px(16.0),
        padding_y: px(12.0),
        gap: px(4.0),
        width_share: 0.30,
        control_gap: px(8.0),
        ..panel(_metrics)
    }
}

fn history_role(_metrics: &LayoutMetrics) -> RoleMetrics {
    RoleMetrics {
        width_share: 0.55,
        item_padding_x: px(6.0),
        ..panel(_metrics)
    }
}

fn properties_role(metrics: &LayoutMetrics) -> RoleMetrics {
    RoleMetrics {
        width_share: 0.55,
        item_padding_x: px(6.0),
        label_column_width: px(110.0),
        ..panel(metrics)
    }
}

fn menu_role(_metrics: &LayoutMetrics) -> RoleMetrics {
    RoleMetrics {
        min_width: px(220.0),
        item_padding_x: px(6.0),
        item_padding_y: px(2.0),
        item_gap: px(16.0),
        ..panel(_metrics)
    }
}

fn input_role(_metrics: &LayoutMetrics) -> RoleMetrics {
    RoleMetrics {
        width_share: 0.45,
        button_padding_x: px(12.0),
        button_padding_y: px(4.0),
        control_gap: px(12.0),
        ..panel(_metrics)
    }
}

fn input_field_role(_metrics: &LayoutMetrics) -> RoleMetrics {
    RoleMetrics {
        min_height: px(22.0),
        padding_x: px(8.0),
        padding_y: px(4.0),
        ..RoleMetrics::default()
    }
}

fn search_bar_role(_metrics: &LayoutMetrics) -> RoleMetrics {
    RoleMetrics {
        width_share: 0.55,
        button_padding_x: px(12.0),
        button_padding_y: px(4.0),
        control_gap: px(8.0),
        ..panel(_metrics)
    }
}

fn search_modal_role(_metrics: &LayoutMetrics) -> RoleMetrics {
    RoleMetrics {
        width_share: 0.72,
        item_padding_x: px(6.0),
        item_padding_y: px(2.0),
        item_gap: px(8.0),
        ..panel(_metrics)
    }
}

fn picker_window_role(_metrics: &LayoutMetrics) -> RoleMetrics {
    RoleMetrics {
        padding_x: px(8.0),
        padding_y: px(6.0),
        gap: px(4.0),
        ..RoleMetrics::default()
    }
}

fn picker_path_role(metrics: &LayoutMetrics) -> RoleMetrics {
    pane_header_role(metrics)
}

fn picker_places_role(_metrics: &LayoutMetrics) -> RoleMetrics {
    RoleMetrics {
        width_share: 0.18,
        min_width: px(120.0),
        item_gap: px(6.0),
        icon_width: px(18.0),
        tooltip_gap: px(4.0),
        ..panel(_metrics)
    }
}

fn picker_entries_role(metrics: &LayoutMetrics) -> RoleMetrics {
    RoleMetrics {
        row_height: metrics.row_height,
        item_padding_x: px(8.0),
        item_gap: px(6.0),
        padding_x: px(6.0),
        padding_y: px(4.0),
        min_height: px(40.0),
        icon_width: px(14.0),
        details_size_width: px(80.0),
        details_modified_width: px(140.0),
        ..RoleMetrics::default()
    }
}

fn picker_filter_role(_metrics: &LayoutMetrics) -> RoleMetrics {
    RoleMetrics {
        padding_x: px(6.0),
        padding_y: px(2.0),
        gap: px(8.0),
        item_gap: px(2.0),
        option_padding_x: px(12.0),
        option_padding_y: px(2.0),
        option_gap: px(1.0),
        ..RoleMetrics::default()
    }
}

fn picker_choices_role(_metrics: &LayoutMetrics) -> RoleMetrics {
    RoleMetrics {
        option_padding_x: px(14.0),
        ..picker_filter_role(_metrics)
    }
}

fn picker_save_role(_metrics: &LayoutMetrics) -> RoleMetrics {
    RoleMetrics {
        padding_x: px(6.0),
        padding_y: px(2.0),
        gap: px(8.0),
        control_padding_x: px(6.0),
        control_padding_y: px(2.0),
        ..RoleMetrics::default()
    }
}

fn picker_new_folder_role(_metrics: &LayoutMetrics) -> RoleMetrics {
    RoleMetrics {
        padding_x: px(6.0),
        padding_y: px(2.0),
        gap: px(8.0),
        control_padding_x: px(6.0),
        button_padding_x: px(8.0),
        button_padding_y: px(2.0),
        ..RoleMetrics::default()
    }
}

fn picker_dialog_role(_metrics: &LayoutMetrics) -> RoleMetrics {
    RoleMetrics {
        padding_x: px(10.0),
        padding_y: px(6.0),
        gap: px(8.0),
        button_padding_x: px(12.0),
        button_padding_y: px(4.0),
        ..RoleMetrics::default()
    }
}

fn picker_messages_role(_metrics: &LayoutMetrics) -> RoleMetrics {
    RoleMetrics {
        padding_x: px(10.0),
        padding_y: px(4.0),
        item_padding_x: px(6.0),
        item_padding_y: px(4.0),
        gap: px(8.0),
        ..RoleMetrics::default()
    }
}

/// The complete internal geometry of all roles at one text size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutMetrics {
    /// The resolved body text size.
    pub text_size: f32,
    /// The list row height for the body text.
    pub row_height: Pixels,
    /// The caret width of an input field.
    pub caret_width: Pixels,
    /// The caret height of an input field.
    pub caret_height: Pixels,
    /// The separator height of a menu.
    pub separator_height: Pixels,
    /// The horizontal separator margin of a menu.
    pub separator_margin_x: Pixels,
    /// The vertical separator margin of a menu.
    pub separator_margin_y: Pixels,
    /// The status row height.
    pub status_height: Pixels,
    /// The top margin of a section heading.
    pub heading_margin_top: Pixels,
    /// The top padding of a section heading.
    pub heading_padding_top: Pixels,
    /// The fixed top offset of the search bar layer.
    pub search_bar_top: Pixels,
    /// The width of one resize gutter.
    pub resize_gutter_width: Pixels,
    /// The picker list row height.
    pub picker_list_row_height: Pixels,
    /// The picker place row height.
    pub picker_place_row_height: Pixels,
    /// The picker list chrome height.
    pub picker_list_chrome_height: Pixels,
    /// The picker places chrome height.
    pub picker_place_chrome_height: Pixels,
}

fn drag_role(_metrics: &LayoutMetrics) -> RoleMetrics {
    RoleMetrics::default()
}

type RoleBuilder = fn(&LayoutMetrics) -> RoleMetrics;

const ROLE_BUILDERS: [RoleBuilder; 34] = [
    window_role,
    sidebar_role,
    pane_role,
    pane_empty_role,
    pane_header_role,
    prompt_role,
    tabbar_role,
    status_role,
    notices_role,
    tooltip_role,
    menu_role,
    input_role,
    input_field_role,
    search_bar_role,
    search_modal_role,
    tasks_role,
    palette_role,
    palette_role,
    history_role,
    properties_role,
    history_role,
    tooltip_role,
    panel,
    drag_role,
    picker_window_role,
    picker_path_role,
    picker_places_role,
    picker_entries_role,
    picker_filter_role,
    picker_choices_role,
    picker_save_role,
    picker_new_folder_role,
    picker_dialog_role,
    picker_messages_role,
];

impl LayoutMetrics {
    /// Build the complete geometry for one resolved text size.
    pub fn for_text_size(text_size: f32) -> Self {
        Self {
            text_size,
            row_height: px(text_size + 9.0),
            caret_width: px(2.0),
            caret_height: px(16.0),
            separator_height: px(1.0),
            separator_margin_x: px(4.0),
            separator_margin_y: px(2.0),
            status_height: px(22.0),
            heading_margin_top: px(4.0),
            heading_padding_top: px(6.0),
            search_bar_top: px(8.0),
            resize_gutter_width: px(4.0),
            picker_list_row_height: px(30.0),
            picker_place_row_height: px(30.0),
            picker_list_chrome_height: px(132.0),
            picker_place_chrome_height: px(100.0),
        }
    }

    /// The geometry of one layout role.
    pub fn role(&self, role: LayoutRole) -> RoleMetrics {
        ROLE_BUILDERS[role as usize](self)
    }

    /// The edge size of a pane header toolbar button.
    pub fn toolbar_button_size(&self) -> Pixels {
        px(22.0)
    }

    /// The edge size of the tab bar add button.
    pub fn add_button_size(&self) -> Pixels {
        px(22.0)
    }

    /// The width of the properties label column.
    pub fn label_column_width(&self) -> Pixels {
        px(110.0)
    }

    /// The diameter of a status indicator.
    pub fn indicator_size(&self) -> Pixels {
        px(6.0)
    }

    /// The gap before a status indicator.
    pub fn indicator_gap(&self) -> Pixels {
        px(4.0)
    }

    /// The gap between a hovered row and its tooltip.
    pub fn tooltip_gap(&self) -> Pixels {
        px(4.0)
    }

    /// The key column width of the hint panel.
    pub fn key_width(&self) -> Pixels {
        px(60.0)
    }

    /// The geometry of the window frame role.
    pub fn window(&self) -> RoleMetrics {
        self.role(LayoutRole::Window)
    }

    /// The geometry of the sidebar role.
    pub fn sidebar(&self) -> RoleMetrics {
        self.role(LayoutRole::Sidebar)
    }

    /// The geometry of the pane row list role.
    pub fn pane(&self) -> RoleMetrics {
        self.role(LayoutRole::Pane)
    }

    /// The geometry of the pane header role.
    pub fn pane_header(&self) -> RoleMetrics {
        self.role(LayoutRole::PaneHeader)
    }

    /// The geometry of the tab bar role.
    pub fn tabbar(&self) -> RoleMetrics {
        self.role(LayoutRole::Tabbar)
    }

    /// The geometry of the status role.
    pub fn status(&self) -> RoleMetrics {
        self.role(LayoutRole::Status)
    }

    /// The geometry of the tooltip role.
    pub fn tooltip(&self) -> RoleMetrics {
        self.role(LayoutRole::Tooltip)
    }

    /// The geometry of the context menu role.
    pub fn menu(&self) -> RoleMetrics {
        self.role(LayoutRole::Menu)
    }

    /// The geometry of the input panel role.
    pub fn input(&self) -> RoleMetrics {
        self.role(LayoutRole::Input)
    }

    /// The geometry of one text input field role.
    pub fn input_field(&self) -> RoleMetrics {
        self.role(LayoutRole::InputField)
    }

    /// The geometry of the search bar role.
    pub fn search_bar(&self) -> RoleMetrics {
        self.role(LayoutRole::SearchBar)
    }

    /// The geometry of the recursive search modal role.
    pub fn search_modal(&self) -> RoleMetrics {
        self.role(LayoutRole::SearchModal)
    }

    /// The geometry of the notification column role.
    pub fn notices(&self) -> RoleMetrics {
        self.role(LayoutRole::Notices)
    }

    /// The geometry of the tasks column role.
    pub fn tasks(&self) -> RoleMetrics {
        self.role(LayoutRole::Tasks)
    }

    /// The geometry of the command palette column role.
    pub fn palette(&self) -> RoleMetrics {
        self.role(LayoutRole::Palette)
    }

    /// The geometry of the properties column role.
    pub fn properties(&self) -> RoleMetrics {
        self.role(LayoutRole::Properties)
    }

    /// The geometry of the hint panel role.
    pub fn hint(&self) -> RoleMetrics {
        self.role(LayoutRole::Hint)
    }

    /// The geometry of the picker window role.
    pub fn picker_window(&self) -> RoleMetrics {
        self.role(LayoutRole::PickerWindow)
    }

    /// The geometry of the picker path header role.
    pub fn picker_path(&self) -> RoleMetrics {
        self.role(LayoutRole::PickerPath)
    }

    /// The geometry of the picker places column role.
    pub fn picker_places(&self) -> RoleMetrics {
        self.role(LayoutRole::PickerPlaces)
    }

    /// The geometry of the picker entry list role.
    pub fn picker_entries(&self) -> RoleMetrics {
        self.role(LayoutRole::PickerEntries)
    }

    /// The geometry of one picker bar role.
    pub fn picker_bar(&self, role: LayoutRole) -> RoleMetrics {
        self.role(role)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_row_height_follows_the_text_size() {
        let small = LayoutMetrics::for_text_size(13.0);
        assert_eq!(small.row_height, px(22.0));
        let large = LayoutMetrics::for_text_size(15.0);
        assert_eq!(large.row_height, px(24.0));
    }

    #[test]
    fn each_panel_role_keeps_its_own_padding_and_width() {
        let metrics = LayoutMetrics::for_text_size(13.0);
        assert_eq!(metrics.palette().padding_x, px(8.0));
        assert_eq!(metrics.palette().width_share, 0.55);
        assert_eq!(metrics.tasks().padding_x, px(16.0));
        assert_eq!(metrics.tasks().width_share, 0.30);
        assert_eq!(metrics.notices().padding_y, px(12.0));
        assert_eq!(metrics.menu().min_width, px(220.0));
        assert_eq!(metrics.input().width_share, 0.45);
        assert_eq!(metrics.search_modal().width_share, 0.72);
        assert_eq!(metrics.properties().label_column_width, px(110.0));
        assert_eq!(metrics.hint().key_width, px(60.0));
    }

    #[test]
    fn picker_bar_roles_keep_their_own_geometry() {
        let metrics = LayoutMetrics::for_text_size(13.0);
        assert_eq!(
            metrics
                .picker_bar(LayoutRole::PickerFilter)
                .option_padding_x,
            px(12.0)
        );
        assert_eq!(
            metrics
                .picker_bar(LayoutRole::PickerChoices)
                .option_padding_x,
            px(14.0)
        );
        assert_eq!(
            metrics.picker_bar(LayoutRole::PickerSave).control_padding_y,
            px(2.0)
        );
        assert_eq!(
            metrics
                .picker_bar(LayoutRole::PickerNewFolder)
                .control_padding_y,
            px(0.0)
        );
        assert_eq!(metrics.picker_entries().min_height, px(40.0));
        assert_eq!(metrics.picker_places().min_width, px(120.0));
    }

    #[test]
    fn the_fixed_global_geometry_is_complete() {
        let metrics = LayoutMetrics::for_text_size(13.0);
        assert_eq!(metrics.caret_width, px(2.0));
        assert_eq!(metrics.caret_height, px(16.0));
        assert_eq!(metrics.separator_height, px(1.0));
        assert_eq!(metrics.status_height, px(22.0));
        assert_eq!(metrics.search_bar_top, px(8.0));
        assert_eq!(metrics.resize_gutter_width, px(4.0));
        assert_eq!(metrics.picker_list_row_height, px(30.0));
        assert_eq!(metrics.picker_place_row_height, px(30.0));
        assert_eq!(metrics.picker_list_chrome_height, px(132.0));
        assert_eq!(metrics.picker_place_chrome_height, px(100.0));
    }
}
