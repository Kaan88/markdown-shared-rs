# Damage for a field's edit menu (`mdshared-ui`, roadmap L21)

`FieldInput`, `Palette` and `PlanScreen` add `edit_menu_bounds(&self) -> Option<Rect>`.
The rectangle uses the same logical coordinates as the owner's draw and follows the menu's
last placement, including any flip or shift at the window edge. It covers the shadow and
allows for pixel rounding. `None` means the menu is closed or has not been placed yet.

Opening a menu still needs a draw to place it. Once placed, an application can use this
rectangle to repaint just the menu and keep the old rectangle to clear it when the menu
closes or moves. `FieldInput::menu_bounds` and the card-only `Palette::presence_bounds` are
unchanged. No drawing or event handling changed.

Tests check every changed pixel at 1× and 1.5× with both regular and soft menu shadows, and
compare the palette and plan drawings with and without their menus. The palette test also
shows that the menu paints outside the card's bounds.

**Run and not run.** On Windows with Rust 1.99.1, formatting, all five CI Clippy checks and the
catalogue check passed. The workspace suite had 2,601 passes and two known flaky pixel failures
in `gfx::covered` and `settings::pages::motion_tests`. The combined UI feature suite passed 176
tests, host alone 59, preview with `server` 22, and the focused edit-menu run 5. Linux and macOS
were left to CI. The host's real-window example and sibling applications were not run; no
drawing changed or was reviewed by a person.
