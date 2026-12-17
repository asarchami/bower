# theme-surfaces: requirements

**Status:** planned
**Builds on:** [theme](../theme/requirements.md)

The theme styles groups, not surfaces. Every overlay shares one panel style. One font size serves each view. A panel cannot set its own colours, heading, font, geometry, border, radius, shadow, caret, or separator. This feature gives every named surface one complete style with local overrides.

## Behaviours

| ID | Requirement |
| --- | --- |
| R-251 | `theme.toml` accepts one `[surface.<name>]` table for each known surface. An unknown surface name gives a `ConfigError`. |
| R-252 | Each surface sets `bg`, `fg`, `muted_fg`, `accent`, `rejected`, `hidden_fg`, `hover_bg`, `active_bg`, and `marked_bg`. Each value accepts a hex colour or a `palette.<name>` reference. |
| R-253 | Each surface sets its icon colours by icon class. A missing class uses the `icon` group value. |
| R-254 | Each surface sets body `font.family`, `font.size`, and `font.weight`. Family and weight apply when set. |
| R-255 | Each surface sets heading `size`, `color`, `margin_top`, `padding_top`, `border_color`, and `border_width`. |
| R-256 | Each surface sets `border.color`, `border.width`, `border.focus_color`, and `border.focus_width`. Focus colour serves focused outlines and active markers. |
| R-257 | Each surface sets `radius` and shape values: container, item, control, option, and button padding. It also sets gap, item gap, control gap, option gap, margins, height, minimum width, minimum height, row height, icon width, key width, and width share. |
| R-258 | Each surface sets `caret.color`, `caret.width`, `caret.height`, and separator colour, height, and margins. It also sets `opacity` and shadow colour, offsets, blur, and spread. |
| R-259 | A surface key overrides its shared token or current literal. A missing surface or key uses the current built-in value. An old theme file keeps the current look. |
| R-260 | A surface shadow field merges with `[shadow]`. A shadow draws when the merged colour has alpha and the geometry is not zero. Only surfaces that draw a shadow today gain one from `[shadow]` alone. An explicit surface shadow field lets any surface use the merged shadow. |
| R-261 | The known surface set covers the window, sidebar, pane, pane empty column, pane header, prompt, tab bar, status, every overlay, drag marks, and every picker area. The design maps each drawn surface and element. |
| R-262 | The default theme text shows one commented surface example and names every known surface. It sets no active surface override. |
| R-263 | The main window and the picker use one resolver in `bower-ui`. A view holds no local style literal outside that resolver and the colour helper. |
| R-264 | A bad surface value gives a `ConfigError` with the file, line, surface, and key. The error also works for nested tables and dotted keys. |

## Quality attributes

| ID | Requirement |
| --- | --- |
| N-52 | The default contrast gate covers each surface `fg`, `muted_fg`, and heading colour on its `bg`. It keeps the 4.5 ratio. |
| N-53 | One surface resolves once per panel frame. Field lookups are one map read and one merge. |
| N-54 | The source scan rejects local colour, font, size, styled spacing, border, radius, shadow, caret, and separator literals in views. Fixed layout offsets and flex alignment stay outside the theme. The scan allows the resolver and colour helper. |

## Out of scope

| ID | Item |
| --- | --- |
| NG-59 | An in-app theme editor or live preview. |
| NG-60 | Per-row or per-entry style tables. Rows use the style of their surface. |
| NG-61 | Live theme replacement in a running window. |
| NG-62 | Font files shipped with the app. |
| NG-63 | Built-in named themes or a theme switcher. |
| NG-64 | Font style beyond family, size, and weight. |
| AG-43 | A shared token stops serving as the fallback where the current view reads it. |
| AG-44 | An old theme file changes the current look. |
| AG-45 | A surface name typo loads and does nothing. |
| AG-46 | A surface override leaks into another surface. |
| AG-47 | A view keeps a fixed style literal and ignores its surface table. |

## Constraints

| ID | Constraint |
| --- | --- |
| C-54 | The theme format stays TOML at `~/.config/bower/theme.toml`. |
| C-55 | GPUI supplies fonts, borders, radius, shadows, caret boxes, and separators. This feature adds no runtime dependency. |
| C-56 | Current `palette`, `region`, `row`, `icon`, `text`, `border`, `radius`, and `shadow` keys stay valid. |
| C-57 | Surface names use snake_case. |
| C-58 | `text.family` remains valid and keeps its current no-draw role. A surface `font.family` applies through GPUI. |

## Answered by you

| ID | Question | Answer |
| --- | --- | --- |
| Q-15 | Do you want each panel to set its own font, size, shape, border, and radius? | Yes. The group table is too general. |
| Q-16 | Should panels inherit shared tokens and override local values? | Yes. The per-surface table with fallback is the chosen approach. |
| Q-17 | Does "every aspect" include state colours, icons, opacity, carets, separators, and picker messages? | Yes. Theme every visible aspect of every surface. |

## Decisions made for you

Override any row by telling me the ID and what you want instead.

| ID | Question | Chose | Why |
| --- | --- | --- | --- |
| A-124 | Shape key set | Padding, item padding, gaps, margins, minimum size, row height, icon and key widths, and width share. | These keys cover the current layout constants. |
| A-125 | Surface names | Thirty-three fixed snake_case names in the design. | Fixed names catch typos and cover each draw site. |
| A-126 | Unknown surface name | Reject with `ConfigError`. | A typo must not load and do nothing. |
| A-127 | Default theme text | A commented `palette` example and the full surface-name list. | The file stays readable and shared fallbacks still apply. |
| A-128 | Missing surface key | Use the built-in value from the current view. | Old files keep the current look. |
| A-129 | Built-in defaults | Keep them in `bower-ui::surface`. | Views and tests read one default table. |
| A-130 | Non-floating shadows | A global shadow reaches only surfaces that draw one today. | An old `[shadow]` must not add shadows to sidebars or status bars. |
| A-131 | Picker coverage | Separate surfaces for window, path, places, entries, filter, choices, save, new folder, dialog, and messages. | Each picker area needs independent control. |
| A-132 | Global `text.family` | Keep valid and apply no draw call. | The current code ignores it, and old files must keep the same look. |
