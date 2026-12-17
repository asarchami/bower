# theme: requirements

**Status:** planned
**Builds on:** [initial](../initial/requirements.md), [file-manager](../file-manager/requirements.md), [file-picker](../file-picker/requirements.md)

Bower reads its theme from one `~/.config/bower/theme.toml` file. The file controls colours and text style today. Some views keep local colour fallbacks. Borders, corner radius, and shadows have no theme keys. This feature expands the theme file so it controls the whole app, including the picker.

## Behaviours

| ID | Requirement |
| --- | --- |
| R-241 | The theme file at `~/.config/bower/theme.toml` stays the only theme source. The app has no theme editor. |
| R-242 | Every visible colour in every view comes through the shared token helper. The helper keeps one fallback pair for a missing colour. A missing `palette.transparent` reads as clear. No view keeps a local colour fallback. |
| R-243 | The theme file controls normal border width and focus marker width. Border colours come from colour tokens. |
| R-244 | The theme file controls corner radius for panels, controls, and rows. |
| R-245 | The theme file controls the shadow colour, offset, blur, and spread. The shadow colour accepts a hex value or a palette reference. Floating panels and menus use this shadow. |
| R-246 | The default theme keeps the current look. Default radius is 0, default shadow is invisible, border width is 1, and focus marker width is 2. |
| R-247 | An old `theme.toml` loads without changes. A missing new section uses its default value. |
| R-248 | A bad new value gives a `ConfigError` with the file, line, and reason. At startup the app prints the error and uses the default theme. |
| R-249 | Every colour value accepts `#rrggbbaa` with alpha. The `#` is mandatory. The `#rgb` and `#rrggbb` forms continue to load. |
| R-250 | The default theme text shows every new key with its default value. It also shows `palette.transparent`. |

## Quality attributes

| ID | Requirement |
| --- | --- |
| N-49 | The default theme keeps a contrast ratio of at least 4.5 on every text pair listed in the design. Radius and shadow do not change this gate. |
| N-50 | Theme load and validation stay linear in file size. A missing key costs no extra parse. |
| N-51 | The main window and the picker share one colour, radius, and shadow helper in `bower-ui`. They parse no token twice. |

## Out of scope

| ID | Item |
| --- | --- |
| NG-54 | An in-app theme editor or live preview UI. |
| NG-55 | Built-in named themes or a theme switcher. |
| NG-56 | Automatic light and dark mode switching. |
| NG-57 | Theme packs with images, icon fonts, or sound assets. |
| NG-58 | Live theme replacement in a running window. |
| AG-39 | A view hard-codes a colour, border width, radius, or shadow value. |
| AG-40 | An old theme file fails to load after the update. |
| AG-41 | The default theme changes the current look. |
| AG-42 | A shadow or radius makes text unreadable. |

## Constraints

| ID | Constraint |
| --- | --- |
| C-50 | The theme format stays TOML at `~/.config/bower/theme.toml`. |
| C-51 | GPUI supplies borders, corner radius, and box shadows. This feature adds no runtime dependency. |
| C-52 | The old `region.preview_bg` key stays accepted and ignored (D-131). |
| C-53 | New keys use snake_case and the existing group layout. |

## Answered by you

| ID | Question | Answer |
| --- | --- | --- |
| Q-1 | Do you want an in-app theme editor? | No. The theme stays a TOML file. |
| Q-2 | What does the expansion cover? | Picker colours, borders, and rounded controls. Borders, shadows, and rounded surfaces across the app. You edit the file by hand. |

## Decisions made for you

Override any row by telling me the ID and what you want instead.

| ID | Question | Chose | Why |
| --- | --- | --- | --- |
| A-117 | Default visuals | Radius 0, invisible shadow, border width 1, focus marker width 2. | The update must not change the current look. |
| A-118 | Shadow shape | One `[shadow]` table for all floating surfaces. | One preset is easy to read and stays small. |
| A-119 | Radius names | `panel`, `control`, and `row`. | These names match the current surfaces and controls. |
| A-120 | Alpha colours | Every colour value accepts `#rrggbbaa`. | A shadow and a clear marker need transparency. |
| A-121 | Clear colour | `palette.transparent` defaults to `#00000000`. | Views need a token for an empty marker. |
| A-122 | Focus marker width | `border.focus_width` sets the active row left bar. Focused fields use `border.width` with the accent colour. | The current window uses 2 px row bars and 1 px field borders. |
| A-123 | Theme load time | The app loads the theme at startup and does not start a file watcher in the window. | The window code starts no `Reloader` today. |
