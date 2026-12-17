# theme-surfaces: requirements

**Status:** draft
**Builds on:** [theme](../theme/requirements.md)

The theme file styles groups today. Every overlay panel shares one panel background, border, radius, and shadow. One text style sets the app font. A panel cannot set its own font, size, shape, border, or radius. This feature adds one style table for each named surface. Shared tokens stay as the fallback.

## Behaviours

| ID | Requirement |
| --- | --- |
| R-251 | `theme.toml` accepts one `[surface.<name>]` table for each known surface. Each table sets overrides for that surface only. |
| R-252 | Each surface sets `bg` and `fg` colours. Each colour accepts a hex value or a `palette.<name>` reference. |
| R-253 | Each surface sets `font.family` and `font.size` for its body text. A surface heading uses one pixel less than `font.size`. |
| R-254 | Each surface sets `border.color`, `border.width`, and `border.focus_width`. |
| R-255 | Each surface sets `radius`. A missing value uses the current `radius` group value for that surface. |
| R-256 | Each surface sets `shape.padding_x`, `shape.padding_y`, `shape.gap`, and `shape.min_width`. |
| R-257 | Each surface sets shadow colour, offsets, blur, and spread. A missing shadow key uses the matching key in `[shadow]`. |
| R-258 | The known surfaces are `sidebar`, `pane`, `tabbar`, `status`, `hint`, `palette`, `tasks`, `search`, `menu`, `notices`, `picker_places`, `picker_entries`, `picker_path`, and `picker_controls`. |
| R-259 | The default theme text holds one table for each known surface. Each default value keeps the current look. |
| R-260 | An old `theme.toml` without `[surface]` loads without changes. A missing surface or key uses the current token or current surface default. |
| R-261 | An unknown surface name or a bad surface value gives a `ConfigError` with the file, line, surface, and key. |
| R-262 | The main window and the picker use one surface resolver. No view parses or merges surface values itself. |

## Quality attributes

| ID | Requirement |
| --- | --- |
| N-52 | The default theme contrast gate covers each surface `fg` on its `bg`. The 4.5 gate still applies. |
| N-53 | Surface resolution stays one map lookup per field and one merge per panel frame. |
| N-54 | The view source scan rejects a local panel font, size, padding, gap, border, radius, or shadow literal. |

## Out of scope

| ID | Item |
| --- | --- |
| NG-59 | An in-app theme editor or live preview UI. |
| NG-60 | Per-row or per-entry style tables beyond the named surfaces. |
| NG-61 | Live theme replacement in a running window. |
| NG-62 | Font files shipped with the app. |
| NG-63 | Built-in named themes or a theme switcher. |
| AG-43 | A shared token stops working as the fallback for a missing surface key. |
| AG-44 | The default theme changes the current look. |
| AG-45 | A surface name typo loads and does nothing. |
| AG-46 | A surface override leaks into another surface. |

## Constraints

| ID | Constraint |
| --- | --- |
| C-54 | The theme format stays TOML at `~/.config/bower/theme.toml`. |
| C-55 | GPUI supplies font, border, radius, and shadow drawing. This feature adds no runtime dependency. |
| C-56 | The current `palette`, `region`, `row`, `icon`, `text`, `border`, `radius`, and `shadow` keys stay valid. |
| C-57 | Surface names use snake_case. |

## Answered by you

| ID | Question | Answer |
| --- | --- | --- |
| Q-15 | Do you want each panel to set its own font, size, shape, border, and radius? | Yes. The group table is too general. |
| Q-16 | Should panels inherit shared tokens and override local values? | Yes. The per-surface table with fallback is the chosen approach. |

## Decisions made for you

Override any row by telling me the ID and what you want instead.

| ID | Question | Chose | Why |
| --- | --- | --- | --- |
| A-124 | Shape key set | `padding_x`, `padding_y`, `gap`, and `min_width`. | These keys cover current panel spacing and minimum width. |
| A-125 | Surface names | Fourteen fixed snake_case names in R-258. | Fixed names catch typos and keep the list small. |
| A-126 | Unknown surface name | Reject with `ConfigError`. | A typo must not load and do nothing. |
| A-127 | Default theme text | Hold all fourteen surface tables. | The user can see and edit every key without a doc lookup. |
| A-128 | Missing surface key | Fall back to the current group token or current panel value. | Old theme files must keep the current look. |
