//! The command palette and the `:` line (R-42, R-70, design section 9).
//!
//! The palette lists the command groups that a person picks by name: File,
//! View, Tab, and App. It hides Navigate and Select, because a key moves the
//! cursor faster than a palette row. The `:` line still names any command.
//! The module holds plain data and pure functions, so a test reads it with no
//! window.

use bower_core::Registry;
use bower_core::command::PaletteContext;

/// The points of one matched character.
const CHAR_POINTS: u32 = 1;

/// The extra points of a match at the first character of the text.
const START_BONUS: u32 = 10;

/// The extra points of a match next to the match before it.
const ADJACENT_BONUS: u32 = 5;

/// The score of one query against one text, or `None` for no match.
///
/// Every character of the query must appear in the text, in order, and the
/// ASCII case does not count. Each matched character gives one point. A match
/// at the first character gives the start bonus, and a match next to the match
/// before it gives the adjacency bonus. The scan takes the leftmost match of
/// each character, so the score is not always the highest possible one. An
/// empty query gives the score 0 for every text.
pub fn score(query: &str, text: &str) -> Option<u32> {
    if query.is_empty() {
        return Some(0);
    }
    let mut wanted = query.chars();
    let mut target = wanted.next()?;
    let mut total = 0;
    let mut last: Option<usize> = None;
    for (index, character) in text.chars().enumerate() {
        if !character.eq_ignore_ascii_case(&target) {
            continue;
        }
        total += CHAR_POINTS;
        if index == 0 {
            total += START_BONUS;
        }
        if last.is_some_and(|last| last + 1 == index) {
            total += ADJACENT_BONUS;
        }
        last = Some(index);
        match wanted.next() {
            Some(next) => target = next,
            None => return Some(total),
        }
    }
    None
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// One row of the palette. The id is a command id of the registry.
pub struct PaletteRow {
    /// The command id of the registry.
    pub id: &'static str,
    /// The command title of the row.
    pub title: String,
    /// The command group, so a row states what the app can do (R-131).
    pub group: bower_core::Group,
    /// The match score of the row.
    pub score: u32,
}

/// Every command of the registry that matches the query in the place `ctx`,
/// best score first.
///
/// A command takes the score of its title. A command with no title match takes
/// the score of its id, so a user reaches a command by its id too. A command
/// with no match on either text gives no row. A command that cannot run in
/// `ctx` gives no row, so the palette draws no dead row (R-90, R-131, R-132,
/// D-69, D-106).
///
/// A leading `:` is optional, so a `:` line lists the commands of the rest of
/// its text. An archive rejects a write command, and that command gives no row
/// there. A motion command gives no row, because a key beats a palette row
/// (R-91). Two rows with the same score stand in title order.
pub fn rows(commands: &Registry, query: &str, ctx: &PaletteContext) -> Vec<PaletteRow> {
    let query = query.strip_prefix(':').unwrap_or(query);
    let mut rows: Vec<PaletteRow> = commands
        .iter()
        .filter(|command| command.available(ctx))
        .filter(|command| command.in_palette())
        .filter_map(|command| {
            let id = command.id().as_str();
            let score = score(query, command.title()).or_else(|| score(query, id))?;
            Some(PaletteRow {
                id,
                title: command.title().to_string(),
                group: command.group(),
                score,
            })
        })
        .collect();
    rows.sort_by(|left, right| {
        // An empty query lists the groups in their order, with File first, so
        // the reader sees what the app can do (R-131).
        if query.is_empty() {
            return group_rank(left.group)
                .cmp(&group_rank(right.group))
                .then_with(|| left.title.cmp(&right.title));
        }
        right
            .score
            .cmp(&left.score)
            .then_with(|| left.title.cmp(&right.title))
    });
    rows
}

/// The order of one group in an empty palette (R-131).
fn group_rank(group: bower_core::Group) -> u8 {
    match group {
        bower_core::Group::File => 0,
        bower_core::Group::Select => 1,
        bower_core::Group::View => 2,
        bower_core::Group::Tab => 3,
        bower_core::Group::App => 4,
        bower_core::Group::Navigate => 5,
    }
}

/// The command name and the arguments of one `:` line.
///
/// A leading `:` is optional, so `":tab:select 3"` and `"tab:select 3"` give
/// the same pair. The line splits on whitespace. A double quote keeps a space
/// inside one argument, so `"file:create-file \"new name\""` gives one
/// argument. Empty text and a line with no command name give `None`.
pub fn parse_line(text: &str) -> Option<(String, Vec<String>)> {
    let body = text.trim();
    let body = body.strip_prefix(':').unwrap_or(body);
    let mut tokens: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for character in body.chars() {
        match character {
            '"' => quoted = !quoted,
            character if character.is_whitespace() && !quoted => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(character),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    let mut tokens = tokens.into_iter();
    let name = tokens.next()?;
    Some((name, tokens.collect()))
}

/// The number of rows the palette shows at once.
pub const PALETTE_ROWS: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
/// The palette of the window: the query, the cursor, and the listed rows.
///
/// `first` is the index of the top row of the window, so the cursor stays in
/// view as it moves down the rows.
pub struct Palette {
    /// The query text of the palette.
    pub query: String,
    /// The row under the cursor.
    pub cursor: usize,
    /// The index of the top row of the window.
    pub first: usize,
    /// The matched rows, in display order.
    pub rows: Vec<PaletteRow>,
    /// The row under the pointer, when one row draws a hover tint (R-14).
    pub hover: Option<usize>,
}

impl Palette {
    /// A palette with an empty query in the place `ctx`, so it lists every
    /// command that can run there.
    pub fn new(commands: &Registry, ctx: &PaletteContext) -> Self {
        Self {
            query: String::new(),
            cursor: 0,
            first: 0,
            rows: rows(commands, "", ctx),
            hover: None,
        }
    }

    /// Take a new query, rebuild the rows for `ctx`, and keep the cursor
    /// inside them.
    pub fn set_query(&mut self, query: &str, commands: &Registry, ctx: &PaletteContext) {
        self.query = query.to_string();
        self.rows = rows(commands, query, ctx);
        self.cursor = self.cursor.min(self.rows.len().saturating_sub(1));
        self.hover = None;
        self.follow();
    }

    /// Move the window so the cursor stays inside it.
    pub fn follow(&mut self) {
        if self.cursor < self.first {
            self.first = self.cursor;
            return;
        }
        if self.cursor >= self.first.saturating_add(PALETTE_ROWS) {
            self.first = (self.cursor + 1).saturating_sub(PALETTE_ROWS);
        }
    }

    /// The rows the palette shows at once, from `first`.
    pub fn window(&self) -> &[PaletteRow] {
        let start = self.first.min(self.rows.len());
        let end = start.saturating_add(PALETTE_ROWS).min(self.rows.len());
        &self.rows[start..end]
    }

    /// The row under the cursor.
    pub fn selected(&self) -> Option<&PaletteRow> {
        self.rows.get(self.cursor)
    }

    /// Move the cursor to the next row, and wrap at the last row.
    pub fn down(&mut self) {
        if self.rows.is_empty() {
            return;
        }
        self.cursor = (self.cursor + 1) % self.rows.len();
        self.follow();
    }

    /// Move the cursor to the row before, and wrap at the first row.
    pub fn up(&mut self) {
        if self.rows.is_empty() {
            return;
        }
        self.cursor = (self.cursor + self.rows.len() - 1) % self.rows.len();
        self.follow();
    }

    /// Set the palette row under the pointer, or clear it (R-14).
    ///
    /// A missing row index clears the hover state.
    pub fn hover(&mut self, index: Option<usize>) {
        self.hover = index.filter(|index| *index < self.rows.len());
    }

    /// The command name and the arguments of the query as a `:` line.
    pub fn line_command(&self) -> Option<(String, Vec<String>)> {
        parse_line(&self.query)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::MenuContext;
    use bower_core::{CmdCtx, Command, CommandId, Group, Outcome};

    struct Fake {
        id: CommandId,
        title: &'static str,
        group: Group,
        archive_ok: bool,
    }

    impl Command for Fake {
        fn id(&self) -> CommandId {
            self.id
        }

        fn title(&self) -> &'static str {
            self.title
        }

        fn group(&self) -> Group {
            self.group
        }

        fn default_keys(&self) -> &'static [&'static str] {
            &[]
        }

        fn archive_ok(&self) -> bool {
            self.archive_ok
        }

        fn run(&self, _cx: &mut CmdCtx) -> Outcome {
            Outcome::Handled
        }
    }

    fn fake(id: &'static str, title: &'static str) -> Box<dyn Command> {
        fake_in(id, title, Group::Tab, true)
    }

    /// One command in `group` that an archive allows when `archive_ok` is true.
    fn fake_in(
        id: &'static str,
        title: &'static str,
        group: Group,
        archive_ok: bool,
    ) -> Box<dyn Command> {
        Box::new(Fake {
            id: CommandId(id),
            title,
            group,
            archive_ok,
        })
    }

    /// Three commands: two tab commands and one file command.
    fn three_commands() -> Registry {
        let mut registry = Registry::new();
        registry.add(fake("tab:close", "Tab close")).unwrap();
        registry.add(fake("tab:new", "Tab new")).unwrap();
        registry.add(fake("file:trash", "File trash")).unwrap();
        registry
    }

    fn titles(rows: &[PaletteRow]) -> Vec<&str> {
        rows.iter().map(|row| row.title.as_str()).collect()
    }

    fn selected_title(palette: &Palette) -> Option<&str> {
        palette.selected().map(|row| row.title.as_str())
    }

    /// A palette of `count` rows with the cursor at the top row.
    fn palette_of(count: usize) -> Palette {
        let rows = (0..count)
            .map(|index| PaletteRow {
                id: Box::leak(format!("cmd:{index}").into_boxed_str()),
                title: format!("Command {index}"),
                group: bower_core::Group::App,
                score: 0,
            })
            .collect();
        Palette {
            query: String::new(),
            cursor: 0,
            first: 0,
            rows,
            hover: None,
        }
    }

    #[test]
    fn an_empty_query_scores_every_text() {
        assert_eq!(score("", "Tab close"), Some(0));
        assert_eq!(score("", ""), Some(0));
    }

    #[test]
    fn a_missing_character_gives_no_score() {
        assert_eq!(score("tz", "Tab close"), None);
        assert_eq!(score("tab", "Ta"), None);
    }

    #[test]
    fn a_start_and_adjacent_characters_score_higher() {
        let start = score("tab", "Table").expect("a score");
        let inside = score("tab", "x table").expect("a score");
        assert!(start > inside);
        let adjacent = score("ab", "xab").expect("a score");
        let apart = score("ab", "xa b").expect("a score");
        assert!(adjacent > apart);
    }

    #[test]
    fn the_case_does_not_count() {
        assert_eq!(score("Tab", "tab"), score("tab", "Tab"));
        assert_eq!(score("TAB", "tab"), Some(23));
    }

    #[test]
    fn a_fuzzy_title_match_selects_one_command() {
        let registry = three_commands();
        let rows = rows(&registry, "tc", &PaletteContext::local());
        assert_eq!(titles(&rows), ["Tab close"]);
        assert_eq!(rows[0].id, "tab:close");
    }

    #[test]
    fn an_empty_query_lists_every_command() {
        let registry = three_commands();
        let rows = rows(&registry, "", &PaletteContext::local());
        assert_eq!(rows.len(), 3);
        assert_eq!(titles(&rows), ["File trash", "Tab close", "Tab new"]);
    }

    #[test]
    fn the_rows_put_the_best_score_first_and_break_a_tie_by_title() {
        let registry = three_commands();
        let rows = rows(&registry, "t", &PaletteContext::local());
        assert_eq!(titles(&rows), ["Tab close", "Tab new", "File trash"]);
    }

    #[test]
    fn a_title_match_comes_before_an_id_match() {
        let mut registry = Registry::new();
        registry
            .add(fake("file:trash", "Delete the entry"))
            .unwrap();
        registry
            .add(fake("file:delete", "Trash the entry"))
            .unwrap();
        let rows = rows(&registry, "trash", &PaletteContext::local());
        assert_eq!(titles(&rows), ["Trash the entry", "Delete the entry"]);
    }

    #[test]
    fn a_colon_query_lists_every_command() {
        let registry = three_commands();
        let ctx = PaletteContext::local();
        assert_eq!(rows(&registry, ":", &ctx), rows(&registry, "", &ctx));
    }

    #[test]
    fn a_colon_query_finds_a_command_by_id() {
        let registry = bower_core::catalog::full_registry();
        let rows = rows(&registry, ":paste", &PaletteContext::local());
        assert!(
            rows.iter().any(|row| row.id == "file:paste"),
            ":paste lists file:paste"
        );
    }

    #[test]
    fn a_line_splits_the_command_and_its_arguments() {
        assert_eq!(
            parse_line("tab:select 3"),
            Some(("tab:select".to_string(), vec!["3".to_string()]))
        );
        assert_eq!(
            parse_line(":tab:select 3"),
            Some(("tab:select".to_string(), vec!["3".to_string()]))
        );
        assert_eq!(
            parse_line(":app:quit"),
            Some(("app:quit".to_string(), Vec::new()))
        );
        assert_eq!(parse_line(""), None);
        assert_eq!(parse_line("   "), None);
        assert_eq!(parse_line(":"), None);
    }

    #[test]
    fn a_quoted_argument_keeps_its_space() {
        assert_eq!(
            parse_line("file:create-file \"new name.txt\""),
            Some((
                "file:create-file".to_string(),
                vec!["new name.txt".to_string()]
            ))
        );
        assert_eq!(
            parse_line("file:create-file  first   second"),
            Some((
                "file:create-file".to_string(),
                vec!["first".to_string(), "second".to_string()]
            ))
        );
    }

    #[test]
    fn the_palette_moves_the_cursor_and_wraps() {
        let registry = three_commands();
        let mut palette = Palette::new(&registry, &PaletteContext::local());
        assert_eq!(palette.cursor, 0);
        assert_eq!(selected_title(&palette), Some("File trash"));
        palette.down();
        assert_eq!(selected_title(&palette), Some("Tab close"));
        palette.down();
        palette.down();
        assert_eq!(palette.cursor, 0);
        palette.up();
        assert_eq!(palette.cursor, 2);
        assert_eq!(selected_title(&palette), Some("Tab new"));
    }

    #[test]
    fn a_new_query_clamps_the_cursor() {
        let registry = three_commands();
        let mut palette = Palette::new(&registry, &PaletteContext::local());
        palette.down();
        palette.down();
        assert_eq!(palette.cursor, 2);
        palette.set_query("tc", &registry, &PaletteContext::local());
        assert_eq!(palette.rows.len(), 1);
        assert_eq!(palette.cursor, 0);
        assert_eq!(selected_title(&palette), Some("Tab close"));
        palette.set_query("zzz", &registry, &PaletteContext::local());
        assert!(palette.rows.is_empty());
        assert_eq!(palette.cursor, 0);
        assert!(palette.selected().is_none());
        palette.down();
        palette.up();
        assert_eq!(palette.cursor, 0);
    }

    #[test]
    fn an_empty_query_lists_file_rows_before_view_rows() {
        let registry = bower_core::catalog::full_registry();
        let palette = Palette::new(&registry, &PaletteContext::local());
        let first_file = palette
            .rows
            .iter()
            .position(|row| row.group == bower_core::Group::File);
        let first_view = palette
            .rows
            .iter()
            .position(|row| row.group == bower_core::Group::View);
        assert!(first_file.is_some(), "the palette lists file rows");
        assert!(first_view.is_some(), "the palette lists view rows");
        assert!(first_file < first_view, "file rows stand first");
    }

    #[test]
    fn the_window_follows_the_cursor_down() {
        let mut palette = palette_of(75);
        for _ in 0..(PALETTE_ROWS + 1) {
            palette.down();
        }
        assert_eq!(palette.cursor, PALETTE_ROWS + 1);
        assert_eq!(palette.first, 2);
        assert_eq!(palette.window().len(), PALETTE_ROWS);
        assert_eq!(
            palette.window().last().map(|row| row.id),
            Some("cmd:17"),
            "the cursor row is the last row of the window"
        );
        assert_eq!(palette.selected().map(|row| row.id), Some("cmd:17"));
    }

    #[test]
    fn the_window_returns_to_the_first_row_on_a_wrap() {
        let mut palette = palette_of(75);
        for _ in 0..74 {
            palette.down();
        }
        assert_eq!(palette.cursor, 74);
        assert_eq!(palette.first, 75 - PALETTE_ROWS);
        palette.down();
        assert_eq!(palette.cursor, 0);
        assert_eq!(palette.first, 0);
        assert_eq!(palette.window()[0].id, "cmd:0");
    }

    #[test]
    fn the_window_never_holds_more_than_the_visible_rows() {
        let mut palette = palette_of(75);
        for _ in 0..75 {
            assert!(palette.window().len() <= PALETTE_ROWS);
            palette.down();
        }
        assert!(palette.window().len() <= PALETTE_ROWS);
        for _ in 0..75 {
            assert!(palette.window().len() <= PALETTE_ROWS);
            palette.up();
        }
        assert!(palette.window().len() <= PALETTE_ROWS);
        assert_eq!(palette_of(3).window().len(), 3);
    }

    #[test]
    fn the_line_command_reads_the_query() {
        let registry = three_commands();
        let mut palette = Palette::new(&registry, &PaletteContext::local());
        assert_eq!(palette.line_command(), None);
        palette.set_query("tab:select 3", &registry, &PaletteContext::local());
        assert_eq!(
            palette.line_command(),
            Some(("tab:select".to_string(), vec!["3".to_string()]))
        );
    }

    #[test]
    fn a_tab_select_line_resolves_only_with_the_registry_row() {
        let mut registry = Registry::new();
        registry.add(fake("tab:select", "Select a tab")).unwrap();
        let (id, arguments) = parse_line("tab:select 3").expect("a command line");
        assert_eq!(id, "tab:select");
        assert_eq!(arguments, ["3"]);
        assert_eq!(rows(&registry, &id, &PaletteContext::local()).len(), 1);
        assert_eq!(
            rows(&registry, &id, &PaletteContext::local())[0].id,
            "tab:select"
        );

        let other = three_commands();
        assert!(
            rows(&other, &id, &PaletteContext::local())
                .iter()
                .all(|row| row.id != id)
        );
    }

    #[test]
    fn the_palette_hides_a_command_that_is_not_ready() {
        let registry = bower_core::catalog::full_registry();
        let palette = Palette::new(&registry, &PaletteContext::local());
        let not_ready = [
            "app:keymap-editor",
            "app:open-config",
            "file:keymap-reset",
            "file:keymap-reset-all",
            "sidebar:toggle",
        ];
        let ids: Vec<&str> = palette.rows.iter().map(|row| row.id).collect();
        for id in not_ready {
            assert!(!ids.contains(&id), "{id} holds a row");
        }
        assert!(ids.contains(&"drag:cancel"), "drag:cancel holds no row");
        assert!(ids.contains(&"tab:new"), "tab:new holds no row");
        assert!(
            ids.contains(&"file:create-dir"),
            "file:create-dir holds no row"
        );
        for id in ["file:compress", "file:extract"] {
            assert!(ids.contains(&id), "{id} holds no row");
        }
    }

    #[test]
    fn the_palette_hides_a_motion_command() {
        let registry = bower_core::catalog::full_registry();
        let palette = Palette::new(&registry, &PaletteContext::local());
        let hidden = [
            "focus:next",
            "focus:left",
            "cursor:down",
            "cursor:top",
            "sidebar:cursor-down",
            "pane:enter",
        ];
        let ids: Vec<&str> = palette.rows.iter().map(|row| row.id).collect();
        for id in hidden {
            assert!(!ids.contains(&id), "{id} holds a row");
        }
        for id in [
            "view:split-v",
            "view:split-h",
            "pane:close",
            "tab:new",
            "select:toggle",
            "select:visual",
            "preview:open",
        ] {
            assert!(ids.contains(&id), "{id} holds no row");
        }
        // `preview:open` joins the view rows in wave 3 (R-97, D-80). The
        // wave 4 file, select, and trash rows join the file and select groups
        // (R-109, R-115, R-118).
        //
        // `archive:browse` joins the file group in wave 5 (R-121). The wave 6
        // metadata, copy-text, and device rows join the file group (R-113,
        // R-119, R-116). `pane:follow-link` stays in Navigate. The wave 7
        // root-mode rows join the view group (R-103, R-104).
        //
        // The file favorite add row joins the file group (R-161). The two
        // find rows join the palette in Navigate (R-216, D-201). The Add SSH
        // server row joins the file group (R-1). `drag:cancel` joins the file
        // group in ux-ergonomics wave 2 (R-13). The three main-panel view
        // column and auto-hide rows are hidden navigation rows or visible as
        // designed.
        let add_favorites: Vec<&str> = palette
            .rows
            .iter()
            .filter(|row| row.id.ends_with(":favorite-add"))
            .map(|row| row.id)
            .collect();
        assert_eq!(add_favorites, vec!["file:favorite-add"]);
        // `view:toggle-theme` adds the theme row (R-7, R-8, W2).
        assert_eq!(palette.rows.len(), 96);
    }

    #[test]
    fn the_find_rows_are_ready_locally_and_recursive_hides_in_an_archive() {
        let registry = bower_core::catalog::full_registry();
        let local = Palette::new(&registry, &PaletteContext::local());
        let local_ids: Vec<&str> = local.rows.iter().map(|row| row.id).collect();
        assert!(local_ids.contains(&"find:current"));
        assert!(local_ids.contains(&"find:recursive"));
        let archive = Palette::new(&registry, &PaletteContext::archive());
        let archive_ids: Vec<&str> = archive.rows.iter().map(|row| row.id).collect();
        assert!(archive_ids.contains(&"find:current"));
        assert!(!archive_ids.contains(&"find:recursive"));
    }

    /// One file command that an archive allows and one that it rejects.
    fn archive_registry() -> Registry {
        let mut registry = Registry::new();
        registry
            .add(fake_in("file:copy", "File copy", Group::File, true))
            .unwrap();
        registry
            .add(fake_in("file:trash", "File trash", Group::File, false))
            .unwrap();
        registry
    }

    fn row_ids(rows: &[PaletteRow]) -> Vec<&str> {
        rows.iter().map(|row| row.id).collect()
    }

    #[test]
    fn a_local_pane_shows_the_write_row() {
        let registry = archive_registry();
        let rows = rows(&registry, "", &PaletteContext::local());
        assert_eq!(row_ids(&rows), ["file:copy", "file:trash"]);
    }

    #[test]
    fn an_archive_hides_the_write_row_and_keeps_an_allowed_row() {
        let registry = archive_registry();
        let rows = rows(&registry, "", &PaletteContext::archive());
        assert_eq!(row_ids(&rows), ["file:copy"]);
    }

    #[test]
    fn a_select_row_draws_in_the_palette() {
        let mut registry = Registry::new();
        registry
            .add(fake_in(
                "select:toggle",
                "Select toggle",
                Group::Select,
                true,
            ))
            .unwrap();
        let rows = rows(&registry, "", &PaletteContext::local());
        assert_eq!(row_ids(&rows), ["select:toggle"]);
    }

    #[test]
    fn the_menu_and_the_palette_agree_in_a_local_pane_and_in_an_archive() {
        let registry = archive_registry();
        let menu_context = MenuContext {
            group: Group::File,
            has_selection: true,
            multi_selection: false,
            has_second_pane: true,
            tabs: 3,
            is_favorite: true,
            cursor_kind: bower_shared::Kind::File,
            is_archive: false,
            is_executable: false,
            is_trash_place: false,
            is_mount_place: false,
            remote_lost: false,
        };
        for place in [PaletteContext::local(), PaletteContext::archive()] {
            let mut palette_ids: Vec<&str> = rows(&registry, "", &place)
                .into_iter()
                .filter(|row| {
                    registry
                        .get(CommandId(row.id))
                        .is_some_and(|command| command.group() == Group::File)
                })
                .map(|row| row.id)
                .collect();
            let mut menu_ids: Vec<&str> = crate::menu::rows(&registry, &menu_context, &place)
                .into_iter()
                .map(|row| row.id)
                .collect();
            palette_ids.sort_unstable();
            menu_ids.sort_unstable();
            assert_eq!(menu_ids, palette_ids, "the lists disagree in {place:?}");
        }
    }

    fn full_ids(place: &PaletteContext) -> Vec<&'static str> {
        let registry = bower_core::catalog::full_registry();
        Palette::new(&registry, place)
            .rows
            .into_iter()
            .map(|row| row.id)
            .collect()
    }

    #[test]
    fn ssh_pointer_palette_rows_follow_scheme_availability() {
        let local = full_ids(&PaletteContext::local());
        assert!(local.contains(&"ssh:add"));
        assert!(!local.contains(&"ssh:reconnect"));
        assert!(!local.contains(&"file:delete"));
        assert!(local.contains(&"file:trash"));

        let archive = full_ids(&PaletteContext::archive());
        assert!(archive.contains(&"ssh:add"));
        assert!(!archive.contains(&"ssh:reconnect"));
        assert!(!archive.contains(&"file:delete"));
        assert!(!archive.contains(&"file:trash"));

        let ssh = full_ids(&PaletteContext::ssh());
        assert!(ssh.contains(&"ssh:add"));
        assert!(ssh.contains(&"ssh:reconnect"));
        assert!(ssh.contains(&"file:delete"));
        assert!(!ssh.contains(&"file:trash"));
        assert!(ssh.contains(&"find:current"));
        assert!(!ssh.contains(&"find:recursive"));
        assert!(!ssh.contains(&"archive:browse"));
        assert!(!ssh.contains(&"ssh:remove"));
    }

    #[test]
    fn ssh_pointer_palette_rows_hold_their_command_titles() {
        let registry = bower_core::catalog::full_registry();
        let rows = rows(&registry, "", &PaletteContext::ssh());
        let titles: Vec<(&str, &str)> = rows
            .iter()
            .filter(|row| matches!(row.id, "ssh:add" | "ssh:reconnect" | "file:delete"))
            .map(|row| (row.id, row.title.as_str()))
            .collect();
        assert_eq!(
            titles,
            vec![
                ("ssh:add", "Add SSH server"),
                ("file:delete", "Delete permanently"),
                ("ssh:reconnect", "Reconnect"),
            ]
        );
    }

    #[test]
    fn ssh_pointer_palette_hover_tracks_a_valid_row_and_clears() {
        let registry = three_commands();
        let mut palette = Palette::new(&registry, &PaletteContext::local());
        palette.hover(Some(1));
        assert_eq!(palette.hover, Some(1));
        palette.hover(Some(9));
        assert_eq!(palette.hover, None);
        palette.hover(Some(0));
        palette.set_query("tc", &registry, &PaletteContext::local());
        assert_eq!(palette.hover, None);
    }
}
