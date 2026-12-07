# DR-2 spike — scale factor

**Status:** pass
**Task:** W1-T7
**Risk:** DR-2
**Result:** gpui follows a fractional compositor scale on Wayland and draws a
13 px row with no clipping.

## Question

Open one gpui window at a fractional scale on Hyprland. Check that a 13 px text
row does not clip a glyph. Answer DR-2 before the layout work of W2 starts.

## Answer

| Item | Value |
| --- | --- |
| Compositor | Hyprland 0.57.2, `wayland-1` |
| Backend | native Wayland, no XWayland (R-54) |
| Scale that Hyprland applied | 1.6 |
| Scale that gpui read | 1.6 |
| Glyph clipping | none |
| Screenshot | [spike-scaling-1.6.png](spike-scaling-1.6.png) |

The window printed one line per frame:

```text
frame=1 scale=1   viewport=Size { 720px × 260px }   requested size
frame=2 scale=1   viewport=Size { 900px × 800px }   compositor resize
frame=3 scale=1.6 viewport=Size { 900px × 800px }   fractional scale arrives
frame=4 scale=1.6 viewport=Size { 896px × 796px }   final surface
```

gpui binds `wp_fractional_scale_v1` and calls `rescale(scale / 120.0)` in
`gpui-pre-linux` 0.3.15. A first frame at scale 1 is correct, and the rescale
arrives after the surface maps.

Hyprland rounds the requested 1.5 to 1.6. The code path is the same for any
fractional value, so the 1.6 run answers the 1.5 question.

## Two findings on the way

### 1. The toolchain pin (D-35)

`gpui-kit` does not build on stable Rust. The builds that failed:

| Try | Failure |
| --- | --- |
| `gpui-kit 0.12.0`, `gpui-pre` backend | `gpui-pre-macros 0.3.15` calls `str::trim_prefix` (unstable, issue 142312) |
| `gpui-kit 0.12.0`, `gpui-fast` backend | `gpui-fast-macros 0.1.20` calls the same function |
| `gpui-kit 0.11.0`, `gpui-pre` backend | `gpui-pre 0.3.14` calls `std::hint::cold_path` (unstable, issue 136873) |

`gpui-kit` 0.12.0 pins `gpui_platform = "=0.3.15"`, so one transitive crate
cannot go back to a stable-only build. The workspace pins the nightly channel
`nightly-2026-12-06` in `rust-toolchain.toml` (D-35).

Revisit trigger: when `gpui-kit` builds on stable, delete
`rust-toolchain.toml`, set C-1 back to stable, and drop the pin. The check runs
at each wave close (`tasks.md` section 11).

### 2. The Wayland feature gap

`gpui-kit` forwards only `x11` to `gpui_platform`. It has no `wayland` feature,
so a Wayland-only build adds `gpui-pre-platform` with the `wayland` feature
directly. Design section 12 already names that dependency.
`spikes/scaling/Cargo.toml` shows the shape.

## How to repeat

1. Read the monitor layout. Do not change the config file.
2. Set the scale in memory:
   `hyprctl eval 'hl.monitor({ output = "DP-1", mode = "2560x1440@59.95", position = "7680x215", scale = 1.5, transform = 3 })'`
3. Move to a workspace on that output, then start the spike.
4. Capture the output with `grim -o DP-1 shot.png`.
5. Restore the scale with the same line and `scale = 1.0`, then restore the
   workspace.

The spike makes no change to a monitor line in `~/.config/hypr/monitors.lua`.
The session keeps its own file.

## Files

| File | Job |
| --- | --- |
| `spikes/scaling/Cargo.toml` | the pins, plus the direct `gpui_platform` Wayland feature |
| `spikes/scaling/src/main.rs` | one window, four text rows, one 1 px divider, one line per frame |
| `spike-scaling-1.6.png` | the crop of the window at scale 1.6 |
