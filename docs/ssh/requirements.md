# ssh: requirements

**Status:** draft

The file manager shows local files and archive files today. A user needs to browse and change files on an SSH host in a pane. A tab owns each live SSH connection. Splits in that tab share the connection. Local and remote panes use the same file commands.

## Behaviours

| ID | Requirement |
| --- | --- |
| R-1 | The command palette has an Add SSH server command. It asks for one destination token, such as `<user>@<host>` or an OpenSSH config alias. |
| R-2 | Bower passes the destination to system OpenSSH. Bower does not read, parse, or edit `~/.ssh/config`. OpenSSH config options, agent keys, and ProxyJump apply unchanged. |
| R-3 | A successful connection starts in the remote home directory. A failed connection keeps the active tab and pane unchanged. |
| R-4 | Bower saves each added destination in its own data file. The sidebar lists saved servers for later connections. Bower stores no password, key, or passphrase. |
| R-5 | A tab owns each live SSH connection. A split in the tab reuses the connection for that destination. A new tab opens a separate connection. |
| R-6 | A split inherits the location of the focused pane. Each pane can then move to a local folder or a remote place in the same tab. The connection stays live while the tab stays open. |
| R-7 | Remote folders and files have the same listing, navigation, sorting, and filtering behavior as local folders. |
| R-8 | Remote panes support create file, create folder, rename, copy, move, permissions, owner, times, symlink, hard link, properties, checksum, and folder size. |
| R-9 | Copy and move work between local and remote paths and between two SSH destinations. They use the normal paste flow, task list, progress, and conflict rules. |
| R-10 | Remote delete is permanent. The confirmation names the remote host and states that undo is not available. The trash command refuses a remote entry. |
| R-11 | A remote folder or file can be a favorite. The sidebar marks every remote favorite with a visible SSH indicator. |
| R-12 | Opening a remote favorite uses the active tab connection for that destination. The tab connects when no connection exists. A new tab does not inherit another tab connection. |
| R-13 | Bower refuses an unknown SSH host key. The error tells the user to verify the host with OpenSSH once. Bower asks for no password and accepts no new key automatically. |
| R-14 | The session file does not save live SSH connections or remote pane paths. A restored tab starts at the local home directory. |
| R-15 | Each new command, saved server row, and remote favorite has a pointer path and a hover state. The sidebar context menu includes Add SSH server. |

## Quality attributes

| ID | Requirement |
| --- | --- |
| N-1 | The window stays responsive while a connection opens or a transfer runs. No SSH call runs on the UI thread. |
| N-2 | A transfer uses a bounded buffer and reports progress. A large file does not load into memory as one block. |
| N-4 | No SSH secret enters bower config, favorites, sessions, logs, or notifications. |

## Out of scope

| ID | Item |
| --- | --- |
| NG-1 | Credential or SSH config management. Bower has no credential prompt and no host editor. |
| NG-2 | Remote trash, mount, eject, root elevation, archive write, background watch, search, external preview, open-with, terminal, and shell commands. |
| AG-1 | Persist a password, private key, passphrase, or host key. |
| AG-2 | Share a live SSH connection between two tabs. |
| AG-3 | Send pane paths or user text through a shell command line. |
| AG-4 | Block the UI thread on a network call. |

## Constraints

| ID | Constraint |
| --- | --- |
| C-1 | The feature uses the `ssh` binary on `PATH` and SFTP version 3. |
| C-2 | `bower-core` and `bower-ui` keep no `std::fs` call. SSH process code lives in `bower-fs`. |
| C-3 | Existing local and archive formats stay compatible. Servers and favorites use XDG data paths. |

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
| A-3 | Tab isolation mechanism | A runtime session id in the SSH location | A split shares the id. A new tab gets a new id. |
| A-4 | Persisted location form | `ssh://<destination><path>` with no session id | Favorites do not keep a live tab connection. |
| A-5 | Saved server store | `$XDG_DATA_HOME/bower/servers.toml`, destination only | The destination is the label. No secret enters the file. |
| A-6 | New tab from a remote pane | Open the same destination with a new connection | This meets the separate connection rule. |
| A-7 | Remote change notification | No background poll. Refresh after operations and navigation. | SFTP has no watch service. |
| A-8 | Remote undo | Disabled. The journal keeps no SSH destination. | A later undo must not reconnect without the tab. |
| A-9 | Unsupported SFTP extensions | Return a clear error for a required action. Free space is unknown. | Servers differ in extension support. |
