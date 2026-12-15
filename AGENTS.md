# Project rules

## Mouse parity

Apply this rule to every feature in this repository.

- Add one pointer path for each new user-visible action or surface. The pointer
  path calls the same command as the keyboard path.
- Add a right-click context-menu row when the action fits that surface. When it
  does not fit, state the reason in the feature design.
- Add a hover state for each clickable row or control.
- Add a pointer test for each new interaction. Use a manual check when a live
  window is required.
- Add a `Mouse support` section to the feature design. It lists each surface
  and its left, right, double, wheel, and drag behavior.
- A feature does not reach `done` while a new surface has no pointer behavior
  and no recorded reason.
