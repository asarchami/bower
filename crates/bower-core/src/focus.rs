use bower_shared::PaneId;

/// The region that holds the focus (design section 3.4, D-32).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FocusId {
    #[default]
    Sidebar,
    Pane(PaneId),
    Preview,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_panes_hold_two_focus_values() {
        assert_ne!(FocusId::Pane(PaneId(1)), FocusId::Pane(PaneId(2)));
        assert_eq!(FocusId::Sidebar, FocusId::Sidebar);
    }
}
