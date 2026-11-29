# A tree of the caller's own nodes (`outline`, 2026-11-29, `feat/outline-tree`)

**Why.** A request from Barbican: a mail client's sidebar is accounts, folders and subfolders,
nodes that are the application's data, not files. `tree::FileTree` reads children with
`fs::read_dir` and cannot hold them.

**Design.** A model only; the application draws the rows and the chevron
(`glyph::draw_disclosure_animated`). A node is an id of the caller's type and nothing else:
labels, icons and counts stay with the caller under the same id, and `rename` changes a node's
id in place (for ids that are paths). The tree is kept a forest by refusing every change that
would break it (a node under itself, an unknown id, an id in two places), so no walk can loop;
walks keep their own stack, so depth does not grow the call stack. Children may come late:
`Node::branch` claims them, and `wanted()` is a pure question over the open, on-screen rows still
waiting for children, not a queue, so the caller tracks its own fetches in flight. The rows are
rebuilt after every change and the selection is always one of them: `select` opens the ancestors
of a hidden node; closing a node, or moving one under a closed node, hands a selection inside it
to that node; a removed selection goes to the nearest row above that still exists (the parent
when a first child goes), else the new first row. A node answered with no children loses its
chevron but shows open again if later given children. `*` (`Key::ExpandAll`) opens the whole
subtree, including branches not yet listed, each of which then becomes wanted. Row geometry and
the Up, Down, Home, End and page keys are `rows::Rows`; Left and Right fold and move as in a
Windows tree view.

**API added.** `Outline<K: Clone + Eq + Hash>`, `Node::leaf` / `Node::branch`, `Row`
(non-exhaustive: `id`, `depth`, `has_children`, `expanded`, `is_last`, `loading`), `Key`;
`set_children`, `insert`, `remove`, `rename`, `move_to`; `visible`, `index_of`, `wanted`;
`expand`, `collapse`, `toggle`, `expand_all`, `reveal`, `expanded`; `select`, `deselect`,
`key(Key, page)`; `rows`, `row_at`, `rect`.

**Verified.** Windows, Rust 1.99.1: 14 unit tests, among them 6000 pseudo-random changes checked
against a recursive flattening and the forest invariants, a chain 50,000 deep, unknown ids on
every function, NaN sizes and the empty tree; fmt; clippy for the workspace and for
`mdshared-ui` with its features. Written by a Claude worker, reviewed by the lead. Not run:
Linux, macOS (CI only). Not used by an application yet; nothing is drawn.
