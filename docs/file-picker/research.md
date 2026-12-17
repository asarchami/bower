# file-picker: research

This note records the research for a Bower file picker. It explains how Linux
applications choose a picker and what Bower must supply.

## 1. How an application opens a file dialog

On Linux, an application has three main paths.

1. **A toolkit dialog in the application process.** GTK and Qt draw the
   dialog inside the application. The toolkit can ignore the desktop portal.
   Older GTK 2 applications and custom dialog widgets stay on this path.
2. **A native toolkit theme plugin.** Qt asks a platform theme for a native
   file dialog. The KDE theme supplies the Dolphin-style `KFileWidget`. The
   `xdgdesktopportal` theme asks the XDG Desktop Portal. GTK 4.10 and later
   added `GtkFileDialog`, which talks to the portal. GTK 3 uses
   `GtkFileChooserNative` only when the application or environment enables
   portals.
3. **The XDG Desktop Portal.** The application calls the portal frontend on
   the session bus. The frontend selects a backend implementation. The backend
   shows the dialog. The frontend gives the result to the application.

The portal is the normal route for Flatpak and Snap applications. It is also
the normal route for recent Firefox releases and for Chromium and Electron
builds that report a compatible FileChooser version.

### Why the Dolphin picker appears on this machine

The captured shell reports `XDG_CURRENT_DESKTOP=Hyprland`. The active portal
services are `xdg-desktop-portal`, `xdg-desktop-portal-gtk`, and
`xdg-desktop-portal-hyprland`. No `xdg-desktop-portal-kde` unit or
`kde.portal` file appears in the captured paths. The `gtk-portals.conf` sets
`default=gtk`, and the `hyprland-portals.conf` sets `default=hyprland`.

A Dolphin-style dialog can still appear for two reasons.

- A KDE application uses `KFileWidget` directly. The Qt KDE theme does this.
  The portal is not involved.
- A session or application starts with a different portal configuration. A
  flatpak or packaged KDE portal backend can supply the FileChooser interface.

Use these checks on the live session before a change.

```sh
echo "$XDG_CURRENT_DESKTOP"
systemctl --user status xdg-desktop-portal.service
busctl --user list | grep -i portal
cat ~/.config/xdg-desktop-portal/portals.conf 2>/dev/null
cat /usr/share/xdg-desktop-portal/*-portals.conf 2>/dev/null
dbus-monitor --session "interface=org.freedesktop.portal.FileChooser"
```

The `dbus-monitor` call shows whether a test application asks the portal. If
the monitor stays quiet while the dialog opens, the application uses a local
toolkit dialog.

## 2. Portal architecture

- The frontend bus name is `org.freedesktop.portal.Desktop`.
- The frontend object path is `/org/freedesktop/portal/desktop`.
- The frontend interface is `org.freedesktop.portal.FileChooser`.
- The backend bus name follows `org.freedesktop.impl.portal.desktop.<name>`.
  Bower can use `org.freedesktop.impl.portal.desktop.bower`.
- The backend object path is `/org/freedesktop/portal/desktop`.
- The backend interface is `org.freedesktop.impl.portal.FileChooser`.
- The frontend `org.freedesktop.portal.FileChooser` reports version 4.
  Version 4 includes `OpenFile`, `SaveFile`, and `SaveFiles`.
  The backend `org.freedesktop.impl.portal.FileChooser` has no `version`
  property. Its XML and docs list no property.
  An old frontend reports version 3. Issue 1445 records that Electron needs
  version 4.

The frontend reads `.portal` files. The usual system directory is
`/usr/share/xdg-desktop-portal/portals/`. A per-user directory can be
`$XDG_DATA_HOME/xdg-desktop-portal/portals/`.

A backend portal file has this shape.

```ini
[portal]
DBusName=org.freedesktop.impl.portal.desktop.bower
Interfaces=org.freedesktop.impl.portal.FileChooser
UseIn=Hyprland
```

The frontend selects a backend through `portals.conf`.
The user file is `$XDG_CONFIG_HOME/xdg-desktop-portal/portals.conf`.
A desktop-specific file can be
`$XDG_CONFIG_HOME/xdg-desktop-portal/hyprland-portals.conf`.
In one directory, the desktop-specific file takes precedence over
`portals.conf`.

The keys in the `[preferred]` group hold semicolon-separated backend names.

```ini
[preferred]
org.freedesktop.impl.portal.FileChooser=bower;gtk
```

Write only the FileChooser key. Do not add `default=gtk`.
The user directory has higher precedence than system files.
A `default=gtk` line would override the Hyprland default for every interface.
Lower-precedence system files keep their other interfaces when the user file
holds only the FileChooser key.

A user desktop-specific file takes precedence over user `portals.conf`.
The install helper detects and edits that file when it exists.

The frontend activates the backend through D-Bus. A service file in
`$XDG_DATA_HOME/dbus-1/services/` can name the Bower portal executable. A
systemd user unit can hold the same command for packaging.

### Request lifecycle

The portal uses a request object for every dialog. This avoids the D-Bus
method timeout while a person chooses a file.

1. The application calls `OpenFile`, `SaveFile`, or `SaveFiles` on the
   frontend. The call returns a Request object path.
2. The frontend calls the backend method with a `handle` path. The backend
   exports an `org.freedesktop.impl.portal.Request` object at that path and
   emits `Created`.
3. The backend holds the method reply while the dialog is open.
4. The user accepts, cancels, or closes the dialog. The backend releases the
   method reply with `(response, results)`.
5. The frontend emits `Response(response, results)` on the application Request
   object.

The response codes are `0` for success, `1` for user cancel, and `2` for
another failure. The backend must handle `Close()` from the frontend at any
time. A `Close` call cancels the pending backend method call with response
`1`. The frontend emits no `Response` signal to the application for that close.
The frontend has a known race when the application closes a request before the
backend creates its Request object. A fast backend that exports the Request
object before it waits helps this race.

The backend docs name a `Created` signal on the Request object.
The installed 1.22.1 Request XML contains only `Close`.
The frontend tolerates a backend without `Created` through a polling fallback.

The backend exports the Request at the exact `handle` path from the method
call.
The path has the form
`/org/freedesktop/portal/desktop/request/SENDER/TOKEN`.
Remove `:` from SENDER and replace `.` with `_`.
A collision element can follow the token.

### FileChooser options and results

`OpenFile` options include `accept_label`, `modal`, `multiple`, `directory`,
`filters`, `current_filter`, `current_folder`, and `choices`.
`handle_token` is a frontend-only option.
The frontend strips it and passes the resolved `handle` path to the backend.

Defaults are `modal=true`, `multiple=false`, and `directory=false`.
It returns `uris`, `choices`, `current_filter`, and `writable`.
Return `writable=false` for a read-only open dialog.
The current frontend treats an absent `writable` key as writable.

`SaveFile` options include `accept_label`, `modal`, `filters`,
`current_filter`, `choices`, `current_name`, `current_folder`, and
`current_file`. It returns one `file://` URI in `uris`, plus `choices` and
`current_filter`.

`SaveFiles` options include `accept_label`, `modal`, `choices`,
`current_folder`, and `files`.
The current frontend source also passes `current_name` when present.
`SaveFiles` returns one `file://` URI for each name in the same order, plus
`choices`. It has no `current_filter` result. It creates no file.

A filter is a list of `(name, patterns)` pairs. A pattern holds either a glob
or a MIME type. Glob patterns are case-sensitive. MIME subtype wildcards are
allowed. `current_filter` is one full `(name, patterns)` filter. It must match
a filter in the list when the list is non-empty.

The portal may allow a user to select a file outside the listed filters.
The application must accept that result.

A choice is a labeled combo box or a boolean check box. The shape is
`a(ssa(ss)s)`. An empty options array means a boolean choice with `true` and
`false`. An empty initial value lets the portal choose. The result returns one
`id` and value pair for each input choice.

`current_folder`, `current_file`, and each `files` entry are byte arrays in
file system encoding with one trailing NUL byte. `current_name` is a UTF-8
string. Filter arrays use `(us)` pattern entries with `0` for glob and `1` for
MIME.

The backend returns host `file://` URIs. The frontend opens the document
portal for a sandboxed caller. The backend must percent-encode a path into a
valid URI. The backend drops a path that it cannot normalize to `file://`.

## 3. Toolkit routing findings

An application must ask the portal for the Bower picker to serve it. The
portal alone cannot change an application that ignores the portal.

| Application family | Route to the portal | Notes |
| --- | --- | --- |
| GTK 4.10 and later | `GtkFileDialog` uses the portal | New code uses this route. |
| GTK 3 and some GTK 4 apps | `GTK_USE_PORTAL=1` or `GDK_DEBUG=portals` | Unverified. The GTK 3 running and class pages do not document these variables. |
| Firefox | `widget.use-xdg-desktop-portal.file-picker=1` | Unverified value map. Recent Firefox defaults to the portal on Linux. Verify on the live session. |
| Chromium and Electron | Portal if the portal reports FileChooser version 4 or later | Electron needs version 4 (issue 1445). Chromium behavior is unverified. Older builds fall back to `kdialog` or GTK. |
| Qt 6 and 5.15 | `QT_QPA_PLATFORMTHEME=xdgdesktopportal` | The `xdgdesktopportal` platform theme plugin exists in qtbase 5.15 and 6.0 through 6.8. The plugin must be installed. |
| KDE applications | KDE apps often use `KFileWidget` directly | The KDE theme picks Dolphin-style widgets. Some apps honor the Qt portal theme. |
| Flatpak and Snap | Portal route by design | The frontend also handles sandbox file access. |
| GTK 2 and custom dialogs | No general route | The application must change its code or use a wrapper. |

Session variables matter for bus-activated services. A variable in a shell
profile does not reach `xdg-desktop-portal.service` or a desktop launcher.
Set persistent variables in `~/.config/environment.d/*.conf` for the systemd
user manager, and in the Hyprland or `uwsm` session configuration. Run
`dbus-update-activation-environment --systemd` after a session change.

The `GTK_USE_PORTAL=1` variable has mixed reports across GTK versions. Some
newer applications read `GDK_DEBUG=portals`. Test both variables per
application before a global setting. A global value can break an application
with a custom GTK dialog.

## 4. Bower integration points

- `crates/bower` already uses `zbus` for `org.freedesktop.Application` and
  `org.freedesktop.FileManager1`. The binary crate owns D-Bus services.
- `crates/bower-ui` holds GPUI views and starts no file system call.
- `crates/bower-fs` holds the storage seam and already uses `zbus` for device
  calls.
- `crates/bower-core` and `crates/bower-ui` must stay free of direct file
  system calls. A picker uses the `Storage` trait.
- `install.sh` copies one desktop file. Its contract is narrow. A separate
  script can install user portal files and optional environment settings.
- `assets/org.bower.Bower.desktop` declares `DBusActivatable=true` and the
  `inode/directory` MIME type. Bower already answers the desktop file manager
  calls through its own service.
- The current single-instance socket uses the abstract name `bower-<uid>`.
  A portal backend must not fight that socket. A separate service process
  keeps the running file manager independent.

## 5. Risks and limits

- The portal cannot replace a toolkit dialog that never calls D-Bus. An app
  audit is necessary for the goal "all file related work in Bower".
- KDE apps that hard-code `KFileWidget` need per-app work or an environment
  override where the app supports one.
- Chromium and Electron depend on the frontend FileChooser version. An old
  frontend can report version 3 and cause a fallback.
- The `Request.Close()` race can leave a dialog open if the backend exports
  the request object late. Export it before the wait starts.
- A user `portals.conf` override can hide a distribution default. The install
  helper must change only the FileChooser key and must keep a fallback entry.
  It must also edit a desktop-specific user file when one exists.
- The frontend picks one backend from the portal files at startup. A selected
  Bower backend that fails to activate does not retry `gtk`. The `gtk`
  fallback covers only a missing `.portal` file or interface at selection.
- A backend that omits `writable` in the OpenFile result can give a sandboxed
  app write access in current frontend code. Return `writable=false`.
- A Wayland parent window cannot always attach to a separate process. Test
  focus and modality on Hyprland before relying on `parent_window`.
- A malicious or buggy application can send large strings, bad filters, bad
  folder paths, or path traversal names in `SaveFiles`. Validate and limit
  every option.

## 6. References

- XDG Desktop Portal FileChooser frontend:
  https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.FileChooser.html
- XDG Desktop Portal FileChooser backend:
  https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.impl.portal.FileChooser.html
- XDG Desktop Portal Request backend interface:
  https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.impl.portal.Request.html
- Writing a New Backend:
  https://flatpak.github.io/xdg-desktop-portal/docs/writing-a-new-backend.html
- portals.conf manual:
  https://flatpak.github.io/xdg-desktop-portal/docs/portals.conf.html
- ArchWiki XDG Desktop Portal:
  https://wiki.archlinux.org/title/XDG_Desktop_Portal
- ArchWiki Uniform look for Qt and GTK applications:
  https://wiki.archlinux.org/title/Uniform_look_for_Qt_and_GTK_applications
- ArchWiki Firefox portal settings:
  https://wiki.archlinux.org/title/Firefox
- XDG Desktop Portal issue 854, Request.Close race:
  https://github.com/flatpak/xdg-desktop-portal/issues/854
- XDG Desktop Portal issue 1445, FileChooser version 3 vs 4:
  https://github.com/flatpak/xdg-desktop-portal/issues/1445
- Electron portal support write-up:
  https://tristan.partin.io/blog/2021/04/01/electron-linux-and-your-file-chooser/
- XDG Desktop Portal source file chooser and request handling:
  https://github.com/flatpak/xdg-desktop-portal/blob/main/desktop-portal/file-chooser.c
- XDG Desktop Portal frontend Request interface:
  https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Request.html
- XDG Desktop Portal portal config source:
  https://github.com/flatpak/xdg-desktop-portal/blob/main/desktop-portal/xdp-portal-config.c
