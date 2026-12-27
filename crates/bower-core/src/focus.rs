use bower_shared::PaneId;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
/// The region that holds the focus (design section 3.4, D-32).
pub enum FocusId {
    #[default]
    Sidebar,
    Pane(PaneId),
    Breadcrumb(PaneId),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_panes_hold_two_focus_values() {
        assert_ne!(FocusId::Pane(PaneId(1)), FocusId::Pane(PaneId(2)));
        assert_eq!(FocusId::Sidebar, FocusId::Sidebar);
    }

    #[test]
    fn a_breadcrumb_focus_names_its_pane() {
        assert_ne!(FocusId::Breadcrumb(PaneId(1)), FocusId::Pane(PaneId(1)));
        assert_ne!(
            FocusId::Breadcrumb(PaneId(1)),
            FocusId::Breadcrumb(PaneId(2))
        );
        assert_eq!(
            FocusId::Breadcrumb(PaneId(1)),
            FocusId::Breadcrumb(PaneId(1))
        );
    }
}
