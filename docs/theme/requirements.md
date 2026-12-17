# theme: requirements

**Status:** draft

Bower reads its theme from one `~/.config/bower/theme.toml` file. The file controls colours and text style today. Some views keep local colour fallbacks. Borders, corner radius, and shadows have no theme keys. This feature expands the theme file so it controls the whole app, including the picker.

## Behaviours

| ID | Requirement |
| --- | --- |
| R-241 | The theme file at `~/.config/bower/theme.toml` stays the only theme source. The app has no theme editor. |
| R-242 | Every colour in the main window, overlays, status bar, task panel, tab bar, notification area, and picker comes from a theme token. No view keeps a local hex fallback. |
| R-243 | The theme file controls border width and focus border width. Border colours continue to come from theme colour tokens. |
| R-244 | The theme file controls corner radius for panels, controls, and rows. |
| R-245 | The theme file controls the shadow colour, offset, blur, and spread. Floating panels and menus use this shadow. |
| R-246 | The default theme keeps the current look. Default radius is 0, default shadow is absent, and default border width stays as today. |
| R-247 | An old `theme.toml` loads without changes. A missing new section uses its default value. |
| R-248 | A bad new value gives a `ConfigError` with the file, line, and reason. The last good theme stays in use. |
| R-249 | A colour value accepts `#rrggbbaa` with alpha. The current `#rgb` and `#rrggbb` forms continue to load. |
| R-250 | The default theme text shows every new key with its default value. |

## Quality attributes

| ID | Requirement |
| --- | --- |
| N-49 | The default theme keeps a contrast ratio of at least 4.5 on every text pair. Radius and shadow do not change this gate. |
| N-50 | Theme load and validation stay linear in file size. A missing key costs no extra parse. |
| N-51 | The main window and the picker share one colour, radius, and shadow helper in `bower-ui`. They parse no token twice. |

## Out of scope

| ID | Item |
| --- | --- |
| NG-54 | An in-app theme editor or live preview UI. |
| NG-55 | Built-in named themes or a theme switcher. |
| NG-56 | Automatic light and dark mode switching. |
| NG-57 | Theme packs with images, icon fonts, or sound assets. |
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
| Q-2 | What does the expansion cover? | Picker colours, borders, shadows, and rounded surfaces. You edit the file by hand. |

## Decisions made for you

Override any row by telling me the ID and what you want instead.

| ID | Question | Chose | Why |
| --- | --- | --- | --- |
| A-117 | Default visuals | Radius 0, no shadow, border width 1, focus width 2. | The update must not change the current look. |
| A-118 | Shadow shape | One `[shadow]` table for all floating surfaces. | One preset is easy to read and stays small. |
| A-119 | Radius names | `panel`, `control`, and `row`. | These names match the current surfaces and controls. |
| A-120 | Alpha colours | Shadow and palette values accept `#rrggbbaa`. | A shadow needs transparency. |
