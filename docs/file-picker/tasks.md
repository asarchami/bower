# file-picker: tasks

**Progress:** 9/9 tasks across 4 waves

The four waves build the pure contract first. Then the portal mapping and UI
model run in parallel. Then the D-Bus service and picker window run in
parallel. The last wave wires the binary, script helpers, and README.

- [x] W1 3/3 [wave-1.md](waves/wave-1.md) Core picker types, URI helper, and install script core
- [x] W2 2/2 [wave-2.md](waves/wave-2.md) D-Bus mapping and picker model and actions
- [x] W3 2/2 [wave-3.md](waves/wave-3.md) D-Bus service and picker window view
- [x] W4 2/2 [wave-4.md](waves/wave-4.md) Binary modes, diagnostic, script routing, and README

## Follow-up tasks

- [x] W5-T1 Match the picker sidebar sections | files: crates/bower/src/lib.rs, crates/bower-ui/src/picker/view.rs, crates/bower-ui/src/picker/tests.rs, assets/i18n/en-US/bower.ftl | test: `cargo test -p bower-ui picker && cargo test -p bower portal` | commit: `feat(ui): match picker sidebar and remove title row`
  - Done: glyph rows and the Favorites and Favorite files headings.
- [x] W5-T2 Remove the picker title row | files: crates/bower-ui/src/picker/view.rs, crates/bower-ui/src/picker/tests.rs, assets/i18n/en-US/bower.ftl | test: `cargo test -p bower-ui picker` | commit: `feat(ui): match picker sidebar and remove title row`
  - Done: the path bar starts the content and no Close button remains.
- [x] W5-T3 Keep the portal service alive and active | files: crates/bower-ui/src/picker/run.rs, scripts/install-file-picker.sh, crates/bower/tests/portal_install.rs, README.md | test: `cargo test -p bower-ui picker && cargo test -p bower portal_install` | commit: `fix(ui): keep portal picker process alive between requests`
  - Done: explicit quit mode and installer unit enable and start.
- [x] W6-T1 Remove the picker preview controls, align the places sidebar with Bower, and add long-name tooltips | files: crates/bower-ui/src/picker/model.rs, crates/bower-ui/src/picker/actions.rs, crates/bower-ui/src/picker/keys.rs, crates/bower-ui/src/picker/view.rs, crates/bower-ui/src/picker/tests.rs, crates/bower-ui/src/surface.rs, assets/i18n/en-US/bower.ftl, docs/file-picker/requirements.md, docs/file-picker/design.md, docs/file-picker/tasks.md | test: `cargo test -p bower-ui picker && cargo test -p bower-ui --test theme` | commit: `fix(ui): align picker sidebar and add name tooltips`
  - Done: no preview button or panel; picker places use Bower sidebar style and headings; long entry and place names use ellipsis and full-name tooltips.

## Manual checks

These rows need a live session. A unit test does not close them.

| ID | Check | Requirement |
| --- | --- | --- |
| M-1 | On Hyprland, open a portal picker. Check title, places, path entry, hidden toggle, sort, New Folder, filters, choices, multi-select, double click, Enter, wheel, hover, screen reader labels, theme, and window close. | R-229, R-234 to R-236, N-46, N-48, C-46 |
| M-2 | Run `scripts/test-file-picker-portal.sh` in a private session bus with xdg-desktop-portal 1.22.1. Check OpenFile, SaveFile, SaveFiles, Close, two open requests, and response codes. | R-225, R-228, N-47 |
| M-3 | Test Firefox, Chromium or Electron, GTK 3, GTK 4, Qt 6, a KDE app, a Flatpak app, and a terminal tool. Record each route and each app exception. | R-231, NG-45 |
| M-4 | Check SaveFile overwrite confirmation, SaveFiles `name (1).ext`, absent file creation, invalid name rejection, and `current_file` precedence. | R-227, R-238, A-107, A-113 |
| M-5 | Check `--default-files` backup and reversal, the live `org.freedesktop.FileManager1` service, and `bower --portal-check` output and trace commands. | R-232, R-233 |
