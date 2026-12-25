# ssh: tasks

**Progress:** 21/21 tasks across 8 waves

The waves build contracts first, then the SFTP transport, connection pool, backend, and window worker. The last waves add routing, surfaces, persistence, owner names, and verification.

- [x] W1 3/3 [wave-1.md](waves/wave-1.md) Shared location, storage contract, and server store
- [x] W2 2/2 [wave-2.md](waves/wave-2.md) SFTP protocol and core session state
- [x] W3 3/3 [wave-3.md](waves/wave-3.md) Connection pool, remote sidebar, and SSH commands
- [x] W4 3/3 [wave-4.md](waves/wave-4.md) SSH read backend, task rules, and cross-tab routing
- [x] W5 2/2 [wave-5.md](waves/wave-5.md) SSH write backend and window worker
- [x] W6 3/3 [wave-6.md](waves/wave-6.md) Router transfers, pointer surfaces, and boot persistence
- [x] W7 2/2 [wave-7.md](waves/wave-7.md) Owner metadata and live verification
- [x] W8 3/3 [wave-8.md](waves/wave-8.md) Sidebar SSH section, session connect, error copy

## Manual checks

These rows need a live window. A unit test does not close them.

| ID | Check | Requirement |
| --- | --- | --- |
| M-1 | Add a server through the palette with a local SSH config entry. Check the remote home. | R-1, R-3 |
| M-2 | Split the remote pane. Check browsing without a second authentication event. | R-5, R-6 |
| M-3 | Copy a local file to the remote pane and back. Check content and progress. | R-9, N-2 |
| M-4 | Add a remote folder to favorites. Check badge, same tab reopen, and new tab behavior. | R-11, R-15 |
| M-5 | Use an unknown host key. Check the refusal and verification message. | R-13 |
| M-6 | Use only the pointer for Add, server open, favorite open, Retry, and delete. Check hover. | R-14 |
| M-7 | Drop the connection, then reconnect from Retry. Check that marks and paths remain. | R-15 |
| M-8 | Open properties and change owner on a remote file. Check names and the numeric rule. | R-12 |
| M-9 | Copy a remote file in one tab, switch tabs, and paste. Check a separate connection. | R-9, AG-1 |
| M-10 | Open a saved server from the sidebar SSH section. Check the heading, remote home, and no missing-session error. | R-4, R-3 |
| M-11 | Cause an SSH error. Select and copy the notice, then paste it. Check the terminal shows one `bower error:` line. | R-16 |
