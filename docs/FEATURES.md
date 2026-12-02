# Features added after the move

One file per feature that was added to the shared crates after both applications began to use
them, in [features/](features/). Each says what it is, how the applications use it, and what was
not verified. The summary for a release is in [next/shared-more.md](next/shared-more.md).

To add a feature: write a new file, `docs/features/<slug>.md`, with the feature's name as its
`# ` title, and add one line for it to the list below. The slug is short and kebab-case, with
the roadmap id first when the feature has one (`k5-layout.md`). The list is sorted by file name
(plain byte order, so `k10` stands before `k3`); put the new line where its file name belongs,
not at the end. Do not append sections to this file: it is only the index, so that two pull
requests adding different features do not touch the same lines.

- [animation.md](features/animation.md): Animation (`anim`), and the review's fixes
- [barbican-k-b-field-underline-edge.md](features/barbican-k-b-field-underline-edge.md): A framed field's underline edge (`FramedField::with_underline_edge`)
- [barbican-k-d-rich-toasts.md](features/barbican-k-d-rich-toasts.md): Rich toasts and a toast stack (`overlay::toast_with`, `toast_stack`)
- [barbican-k-c-infobar-layout.md](features/barbican-k-c-infobar-layout.md): InfoBar actions on the title row, action kinds, a meta line and a slot (`infobar`)
- [barbican-k-e-menu-rows.md](features/barbican-k-e-menu-rows.md): Danger, heading, two-line and multi-check menu rows (`menu`)
- [barbican-k-mw-k-ibi-menu-width-infobar-icon.md](features/barbican-k-mw-k-ibi-menu-width-infobar-icon.md): A wider menu and an InfoBar's own glyph (`Menu::max_width`, `InfoBar::icon`)
- [blur-kde-plasma-backdrop.md](features/blur-kde-plasma-backdrop.md): Window backdrop on KDE Plasma (Wayland) (`blur`)
- [colour-picker-apply-cancel.md](features/colour-picker-apply-cancel.md): Apply and Cancel in a colour picker popup
- [colour-picker-explicit-apply.md](features/colour-picker-explicit-apply.md): An explicit Apply told apart from a dismissal
- [colour-picker-focus.md](features/colour-picker-focus.md): The colour picker's focus for the application, and an outside press that changes nothing
- [colour-picker-while-open.md](features/colour-picker-while-open.md): While a colour picker is open (`settings::Form`)
- [combo-box.md](features/combo-box.md): An editable combo box (`combo`)
- [controls-small-badge.md](features/controls-small-badge.md): A small badge for an icon's corner (`controls::display::BadgeSize`)
- [cs1-translucent-terminal-background.md](features/cs1-translucent-terminal-background.md): A translucent terminal background (`termview`)
- [cs2-terminal-cursor-style.md](features/cs2-terminal-cursor-style.md): A cursor style the application chooses (`termview`)
- [cs9-propgrid.md](features/cs9-propgrid.md): A label and value grid (`propgrid`)
- [d4-title-row-hover-flash.md](features/d4-title-row-hover-flash.md): No one-frame hover flash on the title row (`chrome`)
- [datepicker.md](features/datepicker.md): A date picker with a month calendar and an optional time field (`datepicker`)
- [dropdown-and-toggle.md](features/dropdown-and-toggle.md): A drop-down list and a toggle switch on their own (`dropdown`, `toggle`)
- [f1-dir-listing.md](features/f1-dir-listing.md): A folder's entries as a file manager's list (`dirlist`)
- [f2-dirwatch.md](features/f2-dirwatch.md): A watcher that says what changed (`dirwatch`)
- [field-early-keys-and-blink.md](features/field-early-keys-and-blink.md): Input before a field's first draw, and the caret blink of a field drawn without `Cx`
- [focus-g-inner-glow.md](features/focus-g-inner-glow.md): The default focus look of text fields: accent border and a 2 px inner glow (focus G)
- [focus-pane-groups.md](features/focus-pane-groups.md): Pane groups: F6 between a window's panes (`focus`)
- [form-row-marks.md](features/form-row-marks.md): Four row marks of the settings form: a note, a disabled row with its reason, a read-only value, a forced drop-down (`settings::Form`)
- [highlight-vue-svelte.md](features/highlight-vue-svelte.md): Vue and Svelte highlighting
- [host-background.md](features/host-background.md): A host window kept in the background (`host::Config::background`)
- [host-release-when-hidden.md](features/host-release-when-hidden.md): Giving back buffers and caches while a window is minimized or hidden (`host`)
- [html-md-rich-text-paste.md](features/html-md-rich-text-paste.md): Rich text pasted as Markdown (`html_md`, `clipboard_html`)
- [i14-signed-run-records.md](features/i14-signed-run-records.md): Signed run records: undo acts only on a record this account wrote (`runs`, `moves`)
- [i14-undo-folder-link-refused.md](features/i14-undo-folder-link-refused.md): Undo of an unsigned run holds the library folder from before its plan, and on Unix refuses a link under a folder's name (review A1, A2)
- [k-ib-infobar-side-actions.md](features/k-ib-infobar-side-actions.md): InfoBar actions in a column beside a message of several lines, opt in (`InfoBar::side_actions`)
- [k-lh-face-ibtn-composer-options.md](features/k-lh-face-ibtn-composer-options.md): Opt-in line height for `TextArea`, a face for `FramedField`, a leading icon for `button::draw_with_icon`
- [k-undo-single-line-fields.md](features/k-undo-single-line-fields.md): Undo and redo in single-line fields, opt in (`TextField::set_undo`, `FramedField::with_undo`)
- [k1-host-timers-hidden-window-damage.md](features/k1-host-timers-hidden-window-damage.md): Named timers, a hidden window and separate damage regions (`host`)
- [infobar-f-overflow-and-bottom-row.md](features/infobar-f-overflow-and-bottom-row.md): InfoBar F: primary action, "..." overflow menu, bottom row unless one line
- [k10-ime.md](features/k10-ime.md): Input-method focus and preedit
- [k11-scroll-area.md](features/k11-scroll-area.md): A scroll area, and a dialog whose body scrolls (`scrollarea`)
- [k14-pictures.md](features/k14-pictures.md): Pictures kept at their drawn size (`picture`)
- [k3-child-windows.md](features/k3-child-windows.md): Native children in the layout (K3 / BT4)
- [k3-webview2-layout-slot.md](features/k3-webview2-layout-slot.md): A WebView2 in a layout slot (`host` child windows, K3 follow-up)
- [k4-controls-review-fixes.md](features/k4-controls-review-fixes.md): Review of the controls (0b64318): the fixes
- [k4-everyday-controls-second-slice.md](features/k4-everyday-controls-second-slice.md): Everyday controls, second slice (K4/BT2 and L16): labelled choices and dashboard tiles
- [k4-everyday-controls.md](features/k4-everyday-controls.md): Everyday controls, first slice (`controls`)
- [k5-layout.md](features/k5-layout.md): A layout helper: rows and columns of boxes (`layout`)
- [k7-rich-text.md](features/k7-rich-text.md): Rich text through the painter (`richtext`)
- [k8-drag-and-drop.md](features/k8-drag-and-drop.md): Drag and drop inside a window (`dnd`, host file events)
- [k9-textarea.md](features/k9-textarea.md): A multi-line plain text area with undo and find (`textarea`)
- [ka-inline-settings-page.md](features/ka-inline-settings-page.md): The settings form drawn inline as a page (`settings::Form::inline`)
- [ka-settings-pictures-and-row-kinds.md](features/ka-settings-pictures-and-row-kinds.md): Theme cards, layout previews, swatches, an icon button and `Style::on_pill` / `card_fill` for the inline settings page
- [kfiles-files-and-shadow.md](features/kfiles-files-and-shadow.md): K-files and K-shadow: a Files table's full-height hairlines, chevron sort mark and rounded rows, a property grid with a fixed label column and row pitch, a muted icon on subtle buttons, and one scale for every shadow
- [kmail-mail-knobs.md](features/kmail-mail-knobs.md): K-mail: rows of their own heights, one-line menu rows with a small lead, split-button corners, a 72 px dialog footer, a current row, hint pill and chip, columns, colour dots and a filter field in a menu header
- [kset-inline-settings-knobs.md](features/kset-inline-settings-knobs.md): K-set: the inline settings page's opt-in knobs (row pads, heading inset, track and drop-down colours, segments, help on action rows) and a row with several trailing controls
- [l10-colour-row-picker.md](features/l10-colour-row-picker.md): A colour row with an in-form picker (`colour_picker`)
- [l10-drag-number-rows.md](features/l10-drag-number-rows.md): Number rows dragged left and right (`settings::Form::make_draggable`)
- [l10-paged-settings-motion.md](features/l10-paged-settings-motion.md): The paged settings form in motion
- [l10-settings-form-motion.md](features/l10-settings-form-motion.md): The settings form in motion, and a number row as a slider
- [l11-menu-look.md](features/l11-menu-look.md): A menu's look (`menu::Look`)
- [l12-look-as-user-setting.md](features/l12-look-as-user-setting.md): The look as a user setting (`appearance`, joined menus)
- [l12-menu-text-size-and-lead-column.md](features/l12-menu-text-size-and-lead-column.md): A menu's text size and one lead column, a lighter backdrop
- [l12-soft-shadows-and-settings-style.md](features/l12-soft-shadows-and-settings-style.md): Soft shadows and the settings form's style (`Painter::soft_shadow`, `settings::Style`)
- [l14-field-input.md](features/l14-field-input.md): All of one field's input in one model (`textfield::FieldInput`)
- [l15-settings-colour-hex-field.md](features/l15-settings-colour-hex-field.md): The settings colour row's hex field on the pointer route
- [l17-press-lost.md](features/l17-press-lost.md): A press the window lost, and the toolkit's own fields on `FieldInput` (L17, L15)
- [l18-cx-gfx-framed-field.md](features/l18-cx-gfx-framed-field.md): The window's Gfx in events, and a framed field that redraws only itself
- [l2-sections-append.md](features/l2-sections-append.md): Rows added to and removed from a sectioned list without a rebuild (`sections`)
- [l21-field-edit-menu-damage.md](features/l21-field-edit-menu-damage.md): Damage for a field's edit menu
- [l5-rename.md](features/l5-rename.md): Rename in place (`rename`)
- [menu-access-keys.md](features/menu-access-keys.md): Access keys in menus
- [menu-radio-marks.md](features/menu-radio-marks.md): Radio marks for menu choices
- [mu1-macos-update-safety.md](features/mu1-macos-update-safety.md): Safe self-update of a macOS bundle (`bundle`, `updater`)
- [number-field.md](features/number-field.md): A number field with step buttons (`controls::number`)
- [outline-tree.md](features/outline-tree.md): A tree of the caller's own nodes (`outline`)
- [overlay-tip-beside.md](features/overlay-tip-beside.md): A tooltip beside its anchor (`overlay::beside`, `Bubble::tip_beside`)
- [overlay-wrapped-tooltips.md](features/overlay-wrapped-tooltips.md): Wrapped tooltips (`overlay`)
- [p7-selectable-text.md](features/p7-selectable-text.md): Read-only selectable text (`seltext`)
- [p7-seltext-long-text.md](features/p7-seltext-long-text.md): Long read-only text that shapes only what shows (`seltext::LongText`)
- [p8-single-instance-mutex.md](features/p8-single-instance-mutex.md): One instance per session with no socket (`single_mutex`, Windows)
- [p8b-handover-to-winit-window.md](features/p8b-handover-to-winit-window.md): A second launch's hand-over reaching a winit window (`handover`)
- [parts-filing-note-parts.md](features/parts-filing-note-parts.md): File parts of a note into existing notes (`mdshared_app::parts`)
- [pieces-for-the-next-applications.md](features/pieces-for-the-next-applications.md): Pieces for the next applications (2026-11-24)
- [popup-pointer-routing.md](features/popup-pointer-routing.md): The pointer under an open popup (`popup::PointerOutcome`)
- [purge-fast-track-smaller-pieces.md](features/purge-fast-track-smaller-pieces.md): The Purge fast track's smaller pieces (W5b, X8, P1, P2, P3, P5, P6)
- [r3-document-and-release-reach.md](features/r3-document-and-release-reach.md): What a document or a release build may reach: developer hooks, hand-over paths, settings saves, private addresses
- [r3-private-url-behind-proxy.md](features/r3-private-url-behind-proxy.md): A local URL is refused before a proxy is chosen, on every hop (review A4)
- [r3-review-minors-36-38-45-51-52.md](features/r3-review-minors-36-38-45-51-52.md): Review minors the owner decided: close order, REP, local links, export images, engine limits
- [review-updater-textfields-plan-toggles.md](features/review-updater-textfields-plan-toggles.md): Independent review: updater, text fields, plan and task toggles
- [rf3-image-scaled.md](features/rf3-image-scaled.md): `Image::scaled` without a full-size buffer
- [roadmap-foundations-and-music-player-pieces.md](features/roadmap-foundations-and-music-player-pieces.md): The roadmap's foundations and music-player pieces (2026-11-24)
- [settings-edit-menu-labels.md](features/settings-edit-menu-labels.md): Edit menu words for a settings form (`settings::Form::set_edit_labels`)
- [settings-text-rows-mouse-editing.md](features/settings-text-rows-mouse-editing.md): Mouse editing in settings text rows
- [single-instance-handover-review.md](features/single-instance-handover-review.md): Single-instance hand-over review (`mdshared-app`)
- [snap-layouts-flyout.md](features/snap-layouts-flyout.md): The snap-layouts flyout on a hand-drawn maximize button (`snap`)
- [splitter-collapses-to.md](features/splitter-collapses-to.md): A splitter pane that folds to a strip (`Splitter::collapses_to`)
- [submenu-escape-closes-submenu.md](features/submenu-escape-closes-submenu.md): Escape closes the submenu, not the menu (`submenu::Cascade`)
- [t1-terminal-grid.md](features/t1-terminal-grid.md): Terminal grid (`termview`)
- [t2-pty.md](features/t2-pty.md): A pseudo-terminal (`mdshared-pty`)
- [t6-selection-follows-text.md](features/t6-selection-follows-text.md): A selection that follows its text, and words across a soft wrap (`mdshared_term::select`)
- [table-rows-and-check-column.md](features/table-rows-and-check-column.md): A table's row fill with a marked selection, and a check box column (`table`)
- [taskbar-count-badge.md](features/taskbar-count-badge.md): A count on the taskbar button (`taskbar`)
- [text-vertical-hinting.md](features/text-vertical-hinting.md): Vertical-only text hinting (`mdshared_text::text`)
- [textfield-mouse-editing.md](features/textfield-mouse-editing.md): Mouse editing in a single-line field (`textfield`)
- [tk1-fixed-font-files.md](features/tk1-fixed-font-files.md): A fixed list of font files (`fixed_fonts`, `Gfx::with_fonts`)
- [tokenfield.md](features/tokenfield.md): A token field, chips that take the keyboard inside a text field (`tokenfield`)
- [tray-menu-reentry.md](features/tray-menu-reentry.md): The tray's window entered again while its menu is open
- [tray-sturdier-windows.md](features/tray-sturdier-windows.md): A sturdier tray on Windows
- [ts-comparison-sheet.md](features/ts-comparison-sheet.md): The text-sharpness comparison sheet (`examples/text_sheet.rs`, TS2 to TS6)
- [ts6-directwrite.md](features/ts6-directwrite.md): Glyphs rasterised by DirectWrite on Windows, on by default (`mdshared_text::text`, TS6)
- [w1-window-host.md](features/w1-window-host.md): The window host for one window (`host`)
- [w10-macos-tray.md](features/w10-macos-tray.md): The tray on macOS, and being told of a reopen (`tray`, `open_documents`)
- [w8-accessibility.md](features/w8-accessibility.md): Accessibility for UI Automation (`a11y`)
- [windows-file-identity.md](features/windows-file-identity.md): Windows file identity for filing note parts
- [x10-page-switch-resize.md](features/x10-page-switch-resize.md): A page switch that survives a resize (`PageTransition`)
- [x13-markdown-page-renderer.md](features/x13-markdown-page-renderer.md): The Markdown page renderer
- [x3-tree-disclosure.md](features/x3-tree-disclosure.md): The tree's disclosure turns (`Painter::icon_rotated`, `glyph::draw_disclosure`)
- [x5-pool-cancel-and-ordered-results.md](features/x5-pool-cancel-and-ordered-results.md): The pool: cancel by key, and results in the order asked for
- [x9-system-is-dark-off-ui-thread.md](features/x9-system-is-dark-off-ui-thread.md): `system_is_dark` off the UI thread on Linux
