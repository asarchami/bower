# ssh: wave 8

Depends on: W7
Delivers: A separate sidebar SSH section, lazy session connect with remote home startup, and selectable, terminal-logged error notices.

- [x] W8-T1 Put saved server rows in their own sidebar SSH section. | files: crates/bower-ui/src/{sidebar,root/drag}.rs | test: `cargo test -p bower-ui sidebar && cargo test -p bower-ui drag` | commit: `fix(ui): put saved servers in an ssh section`
  - Why: R-4, R-14, A-10
  - Context: Read `SidebarView::headings`, the root drag heading path, and the design Mouse support row.
  - Steps:
    1. Add one `SSH` heading before the first saved server row.
    2. Keep the section order and stepping separate from the fixed rows and favorites.
    3. Reject a favorite drop on the SSH heading.
    4. Test the heading order and the drag guard.
  - Done when: The sidebar shows the SSH heading and the two test commands pass.

- [x] W8-T2 Connect a missing session and open the remote home. | files: crates/bower-fs/src/ssh/backend.rs, crates/bower-core/src/commands/{common,sidebar_cmds,ssh_cmds}.rs, crates/bower-ui/src/root/ssh.rs | test: `cargo test -p bower-fs ssh_read && cargo test -p bower-core ssh_sidebar && cargo test -p bower-core ssh_command` | commit: `fix(fs): connect ssh sessions and open home`
  - Why: R-3, R-4, R-8, R-11, R-15, D-7
  - Context: Read `SshStorage::session_of`, `read_dir`, `probe_home`, and every `IoReply::Listing` constructor.
  - Steps:
    1. Connect a session in the pool when its first backend call finds no child.
    2. On a fresh connection to `/`, probe the remote home and list that path.
    3. Build every listing reply from `listing.at`.
    4. Test the missing-session connect attempt, the home probe, and the sidebar open path.
  - Done when: The three test commands pass. The first click on a saved server connects and opens remote home.

- [x] W8-T3 Copy error notices and write errors to the terminal. | files: crates/bower-core/src/notifier.rs, crates/bower-ui/src/{notification,root/tests/overlays}.rs | test: `cargo test -p bower-core notifier && cargo test -p bower-ui notification` | commit: `fix(ui): copy error notices and log to terminal`
  - Why: R-16, N-4, A-11, A-12
  - Context: Read `NotificationArea`, `Notifier::push`, and the root notification click test.
  - Steps:
    1. Draw each notice row with `SelectableText`.
    2. Ignore a notice-row click when the pointer moved more than two pixels.
    3. Write each error notice to stderr as `bower error: <text>`.
    4. Test drag selection, Ctrl+C copy, drag-safe dismissal, plain click dismiss, and the terminal line.
  - Done when: The two test commands pass. An error selects, copies, and writes one stderr line.

## Decisions made during implementation

| Task | Decision | Why |
| --- | --- | --- |
| W8-T1 | Label the saved server section `SSH` | It matches the badge and separates saved servers from favorites. |
| W8-T2 | Resolve the remote home only on a fresh connection to `/` | A later visit to `/` must stay at the remote root. |
| W8-T3 | Treat pointer movement over two pixels as a selection drag | A plain click still dismisses the notice while a drag keeps it for copy. |
| W8-T3 | Print errors with the `bower error:` prefix | A terminal run shows the error once and keeps no log file. |
