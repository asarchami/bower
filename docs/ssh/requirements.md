# ssh: requirements

**Status:** done

The file manager shows local files and archive files today. A user needs to browse and change files on an SSH host in a pane. A tab owns each live SSH connection. Splits in that tab share the connection. Local and remote panes use the same file commands.

## Behaviours

| ID | Requirement |
| --- | --- |
| R-1 | The command palette has an Add SSH server command. It asks for one destination token, such as `<user>@<host>` or an OpenSSH config alias. The destination holds no slash. |
| R-2 | Bower passes the destination to system OpenSSH. Bower does not read, parse, or edit `~/.ssh/config`. Host, port, user, identity, proxy, and agent settings apply unchanged. Security and connection options use fixed bower values. The connection uses only the SFTP subsystem. |
| R-3 | A successful connection starts in the remote home directory. A failed connection keeps the active tab and pane unchanged. Bower asks for no password. |
| R-4 | Bower saves each added destination in its own data file. A duplicate destination reuses its saved row. The sidebar lists saved servers in a separate SSH section, and the server menu removes a saved row without closing a live connection. Bower stores no password, key, or passphrase. |
| R-5 | A tab owns each live SSH connection and can hold several destinations. A split reuses the tab connection for its destination. A new tab opens a separate connection. The session file saves no live connection. A restored tab starts at local home. |
| R-6 | A split inherits the focused location. Each pane can move to a local folder or a remote place in the same tab. The connection stays live while the tab stays open. Listings, sorting, and filtering match local panes. |
| R-7 | Remote folders and files have the same navigation and selection behavior as local folders. |
| R-8 | Remote panes support create file, create folder, rename, copy, move, permissions, owner, times, symlink, hard link when advertised, properties, checksum, and folder size. Raw file name bytes are preserved. |
| R-9 | Copy and move work between local and remote paths and between two SSH destinations. They use the normal paste flow, task list, progress, and conflict rules. A paste in another tab binds remote sources to the active tab connection. |
| R-10 | Remote delete is permanent and recursive for a non-empty folder. The confirmation names the remote host and states that undo is not available. The trash command refuses a remote entry. Delete and trash refuse a mark set with mixed schemes. |
| R-11 | A remote folder or file can be a favorite. The sidebar marks it with an SSH indicator. Opening the favorite binds it to the active tab connection, or connects one. A new tab does not inherit another tab connection. |
| R-12 | Remote properties show server owner and group names when the server supplies them. Otherwise they show numeric IDs. Remote chown accepts numeric UID:GID only. |
| R-13 | Bower refuses an unknown or changed SSH host key. The error tells the user to verify the host with OpenSSH once. Bower accepts no new key automatically. |
| R-14 | Each new command, saved server row, and remote favorite has a pointer path and a hover state. The sidebar context menu includes Add SSH server. |
| R-15 | A dropped connection has a visible disconnected state. A reconnect command applies to a lost connection and restores that tab session. It keeps remote marks and pane paths. |
| R-16 | A user can select and copy an error notice in the notification area. A plain click still dismisses the notice. Each error notice also writes one line to stderr. |

## Quality attributes

| ID | Requirement |
| --- | --- |
| N-1 | The window stays responsive. No SSH call runs on the UI thread. Listing and navigation stay responsive while a transfer runs on the same tab connection. |
| N-2 | A transfer uses a bounded buffer and reports progress. It obeys the server packet and handle limits. A large file does not load into memory as one block. |
| N-3 | A completed remote write reaches the server before bower reports success when the server offers fsync. |
| N-4 | No SSH secret enters bower config, favorites, sessions, logs, or notifications. |

## Out of scope

| ID | Item |
| --- | --- |
| NG-1 | Credential or SSH config management. Bower has no credential prompt and no host editor. |
| NG-2 | Remote trash, mount, eject, root elevation, archive browse or write, background watch, search, external preview, open-with, terminal, and shell commands. |
| AG-1 | Share a live SSH connection between two tabs. |
| AG-2 | Send pane paths or user text through a shell command line. |
| AG-3 | Block the UI thread on a network call. |

## Constraints

| ID | Constraint |
| --- | --- |
| C-1 | `bower-core` and `bower-ui` keep no `std::fs` call. SSH process code lives in `bower-fs`. |
| C-2 | Existing local and archive formats stay compatible. Servers and favorites use XDG data paths. |
| C-3 | The feature uses the `ssh` binary on `PATH` and SFTP version 3. Optional features depend on server extensions. |

## Answered by you

| ID | Question | Answer |
| --- | --- | --- |
| Q-1 | How does a split pane start and move between local and remote? | Inherit the location, then let each pane navigate. |
| Q-2 | Do added SSH destinations persist for later use? | Save destinations and show saved servers in the sidebar. |
| Q-3 | What does the delete command do for a remote entry? | Permanent delete with a remote confirmation. |
| Q-4 | How does bower handle an unknown SSH host key? | Fail and tell the user to verify the host with OpenSSH once. |

## Decisions made for you

Override any row by telling me the ID and what you want instead.

| ID | Question | Chose | Why |
| --- | --- | --- | --- |
| A-5 | Saved server store | `$XDG_DATA_HOME/bower/servers.toml`, destination only | The destination is the label. No secret enters the file. |
| A-6 | New tab from a remote pane | Open the same destination with a new connection | This meets the separate connection rule. |
| A-7 | Remote change notification | No background poll. Refresh after operations and navigation. | SFTP has no watch service. |
| A-8 | Remote undo | Disabled. The journal keeps no SSH destination. | A later undo must not reconnect without the tab. |
| A-9 | Optional server extensions | Use an extension when advertised. Give a clear error or a fallback. | Servers differ in extension support. |
| A-10 | Sidebar SSH heading | `SSH` before the saved server rows | Saved servers form one section that is separate from the fixed folders and favorites. |
| A-11 | Copy an error notice | Drag selects text and Ctrl+C copies it | The window uses the shared selectable text layer. A plain click still dismisses the notice. |
| A-12 | Terminal error line | `bower error: <text>` on stderr | A terminal run shows each error once. A file holds no log line. |
