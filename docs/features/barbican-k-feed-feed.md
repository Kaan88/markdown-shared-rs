# A feed, a list that follows its end (K-feed, 2026-12-04)

mdmail ask M2a (the AI side panel). `feed::Feed` is a list of items of different heights,
appended at the end, any of which may change height afterwards: the last one while an answer
streams in, an earlier one when a step folds open or a card changes from pending to approved. It
follows its end while the person is at the end, and holds what they are reading still once they
have scrolled up. It draws nothing and takes no key or wheel; the application keeps those.

## API

`Feed::new(view)` with `with_gap`, `with_padding(top, bottom)` and `with_stick_slop`. `push(h) ->
usize`, `set_height(i, h) -> bool`, `pop() -> bool`, `clear()`, `set_view`, `set_tail` (an extra
extent after the bottom padding, a "..." row of the application's), `set_focus_item` and
`focus_item`. Questions: `len`, `is_empty`, `height`, `top`, `view`, `content`, `max_scroll`,
`scroll`, `is_stuck`, `visible` (a range of items), `rect`, `tail_rect`, `item_at`, `thumb`.
Scrolling: `scroll_by`, `scroll_to`, `jump_to_latest`, `reveal`, each answering whether the view
moved.

## Decisions

- **A wrapper, not an extension of `Sections`.** `Sections` has public `scroll` and `view`
  fields, so anyone could write the offset and skip the follow rule; and its own `set_height` adds
  a change to a raw, unclamped offset, so a shrink and a growth bring a stale offset back. Inside
  `Feed` a private `Sections` does the prefix sums and hit tests (group 0 is a heading of the top
  padding then the items, each laid with its leading gap; group 1 is a heading of the bottom
  padding and tail), and every write of the offset goes through the rules. Nothing in `Sections`,
  `Anchor`, `rows::Nav`, `a11y::List`, `ScrollArea` or `scroll` changed.
- **Stuck is a pure function**: `max_scroll() - scroll() <= slop + 0.5`, no stored flag. With
  `with_stick_slop(120.0)` this is mdmail's rule in its `log.rs` (`max_scroll - scroll <= 120`),
  including sticking again after a shrink; its test's numbers (content 700, 800, 1000 in a view
  of 300 give 400, 280, 500, 379) are a test here, both through an item's height and through the
  tail. An empty list, or one that fits, is stuck.
- **Every change of content** (`push`, `set_height`, `pop`, `set_tail`, `set_view`, a builder on a
  feed with items) takes before it: whether it is stuck, the entry at the top of the view with its
  offset into it, and the focus item's screen position when the change is to the focus item and
  its top is in the view. After it: the focus item's top keeps its screen y; else a stuck feed goes
  to the end; else the top entry keeps its place, with its offset held to its new height (so an item
  shrinking under the view's top brings the next one to the top). The result is clamped and written
  back every time. A `set_height` that changes nothing changes nothing.
- **The focus item** (mdmail's answer: the focused item's top stays put, and following stops once it
  grows past the slop). While unstuck the rule changes nothing, since the focus item is at or
  below the top entry. The streaming last item is treated the same unless mdmail says otherwise
  (open question in its brief; not answered).
- **`pop`** removes only the last item, the next `push` reuses its index, and the focus is forgotten
  with it (mdmail's `finish_segment` pops a blank answer). `clear` keeps view, gap, padding, slop
  and tail, goes to 0, forgets the focus, and adds `Sections`' two groups again (its `clear` drops
  them, and rows appended to a missing group are lost).
- NaN, infinite and negative heights, views, gaps, paddings, tails and slops are 0. A NaN scroll
  changes nothing. `scroll_by(f64::INFINITY)` is the end and negative infinity the top, which are
  mdmail's End and Home. The view is cleaned in `new` and `set_view` because `Sections::visible`
  walks every entry for a NaN view.

## The sign and unit contract with M2b (selectable rich text)

A positive `Feed::scroll_by(dy)` moves toward the end, in logical pixels, with no negation, in the
same unit and sign as the vertical part of what a wheel step leaves over after an inner scroller
(`Wheeled.rest.1`, from `viewport::wheel_delta`'s down part). mdmail forwards it straight:

```text
feed.scroll_by(rest.1 as f64);
```

(`ScrollArea::wheel` subtracts, because it takes the host's delta where a notch away from the user
is positive and scrolls up; the feed takes the remainder, which is already toward the end.)

## How mdmail uses it

It replaces `Log`'s `max_scroll` and `scroll` and `resize_view`: `Feed::new(view)
.with_gap(12.0).with_padding(12.0, 12.0).with_stick_slop(120.0)`; each row's measured height goes
in with `push` and `set_height` (`toggle`, `answer` and `changed` become `set_height`),
`finish_segment`'s blank pop is `pop`, the window's resize is `set_view`, the "..." row is
`set_tail(20.0)`, the keyboard's item is `set_focus_item`, Home and End are `scroll_by(-inf)` and
`scroll_by(inf)`, its bar drag is `scroll_to`, and its jump button shows when `!is_stuck()` and
calls `jump_to_latest`. `reveal_pending` is `reveal(i)`. mdmail keeps its own key steps, wheel
routing and bar drag, and draws the button itself.

## Not here

Drawing; keys and the wheel; host input; dragging the bar (a `Viewport` from `content`, `view` and
`scroll`, written back with `scroll_to`, after TK-4); screen-reader support (`Cx::announce` and
`a11y::Announcer`, K12, for a new message or the jump button, kept apart from the feed); insertion
in the middle; removal other than `pop` and `clear`; estimated heights.

## Verified

Run, on Windows: the 25 `feed` tests (release), plain numbers only, no fonts. They check content,
tops, `rect`, `visible` and `item_at` against an O(n) sum, mdmail's numbers, each rule, the
stale-offset trap, view of 0, nonsense input, and a run of 6000 LCG-driven pushes, height changes,
pops, clears, scrolls, view and tail changes and focus changes under a fixed seed, checking the
offset stays in the list, a stuck feed ends at the end, an unstuck feed keeps its top entry, a held
focus item keeps its y, and the arithmetic equals the plain sum.

Not run: in a window, on Linux or macOS beyond CI, in mdmail. Nothing is drawn, so no specimen and
no person needs to look.
