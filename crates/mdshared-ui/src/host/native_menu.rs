//! Native context menus over the host's content, including its native children. The
//! application owns the nodes and acts on the chosen leaf. Rich painted rows, icons
//! and application-wide shortcut registration belong to the application's other menus.

use std::io;

use super::Cx;
use crate::gfx::Rect;
use crate::submenu::Node;

#[cfg(target_os = "macos")]
mod appkit;
#[cfg(all(target_os = "linux", feature = "host-gtk"))]
mod gtk_menu;

impl<M: 'static> Cx<'_, M> {
    /// Opens the system's context menu just below `anchor`, in logical pixels from the
    /// top left of the content. A zero-sized rectangle anchors it at the pointer. The
    /// system fits the menu to the screen. The result is the chosen leaf's id, or
    /// `None` for dismissal or an empty menu. Shortcuts are displayed as text.
    ///
    /// Call from an input, timer or message callback in a visible window. AppKit and
    /// the GTK X11 host track the menu synchronously above embedded views. Host events,
    /// pending redraws and due timers resume when the current callback returns. The
    /// menu takes no ownership of the child's keyboard focus.
    /// On X11, open from the button release. During the press winit holds an
    /// implicit pointer grab and GTK returns [`io::ErrorKind::Unsupported`].
    /// On macOS, when the callback returns the host sends [`PressLost`](super::Event::PressLost)
    /// for each press interrupted by menu tracking.
    ///
    /// An unavailable backend returns [`io::ErrorKind::Unsupported`]. In that case
    /// the caller can open a [`Cascade`](crate::submenu::Cascade) with the same nodes.
    /// A non-finite anchor or negative extent gives [`io::ErrorKind::InvalidInput`]
    /// on a supported backend.
    pub fn show_native_context_menu<T: Clone>(
        &mut self,
        anchor: Rect,
        items: &[Node<T>],
    ) -> io::Result<Option<T>> {
        #[cfg(target_os = "macos")]
        let popup = |rows: &[mapping::Row]| {
            let selection = appkit::popup(self.window, anchor, rows)?;
            self.st.menu_closed = true;
            Ok(selection)
        };
        #[cfg(all(target_os = "linux", feature = "host-gtk"))]
        let popup = {
            let server = self
                .st
                .children
                .menu_server()
                .ok_or(io::ErrorKind::Unsupported)?;
            let scale = self.scale();
            move |rows: &[mapping::Row]| gtk_menu::popup(server, scale, anchor, rows)
        };
        #[cfg(any(target_os = "macos", all(target_os = "linux", feature = "host-gtk")))]
        {
            mapping::choose(anchor, items, popup)
        }
        #[cfg(not(any(target_os = "macos", all(target_os = "linux", feature = "host-gtk"))))]
        {
            let _ = (anchor, items);
            Err(io::ErrorKind::Unsupported.into())
        }
    }
}

#[cfg(any(
    test,
    target_os = "macos",
    all(target_os = "linux", feature = "host-gtk")
))]
mod mapping {
    use super::*;

    pub(super) struct Row {
        pub title: String,
        pub separator: bool,
        pub enabled: bool,
        pub checked: bool,
        pub checkable: bool,
        pub command: Option<usize>,
        pub children: Vec<Row>,
    }

    fn level<'a, T>(nodes: &'a [Node<T>], ids: &mut Vec<&'a T>, enabled: bool) -> Vec<Row> {
        nodes
            .iter()
            .map(|node| {
                let item = &node.item;
                let enabled = enabled && item.enabled;
                let command = (enabled && !node.opens()).then(|| {
                    ids.push(&item.id);
                    ids.len() - 1
                });
                Row {
                    title: if item.hint.is_empty() {
                        item.label.clone()
                    } else {
                        format!("{}    {}", item.label, item.hint)
                    },
                    separator: item.separator_before,
                    enabled,
                    checked: item.checked,
                    checkable: item.checkable || item.checked,
                    command,
                    children: level(&node.children, ids, enabled),
                }
            })
            .collect()
    }

    pub(super) fn choose<T: Clone>(
        anchor: Rect,
        nodes: &[Node<T>],
        popup: impl FnOnce(&[Row]) -> io::Result<Option<usize>>,
    ) -> io::Result<Option<T>> {
        if !anchor.right().is_finite()
            || !anchor.bottom().is_finite()
            || anchor.w < 0.0
            || anchor.h < 0.0
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        if nodes.is_empty() {
            return Ok(None);
        }
        let mut ids = Vec::new();
        let rows = level(nodes, &mut ids, true);
        Ok(popup(&rows)?.and_then(|index| ids.get(index).map(|&id| id.clone())))
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::menu::Item;

        #[test]
        fn only_enabled_leaves_return_ids_and_every_level_keeps_its_row_attributes() {
            let leaf = Item::new("chosen", "Open")
                .hint("Ctrl+O")
                .checked(true)
                .sep();
            let title = format!("Open    {}", leaf.hint);
            let nodes = [
                Node::new(Item::new("first", "First")),
                Node::submenu(Item::new("parent", "More"), vec![leaf.into()]),
                Node::submenu(
                    Item::new("off", "Unavailable").enabled(false),
                    vec![Item::new("hidden", "Inside").into()],
                ),
            ];
            let anchor = Rect::new(3.0, 7.0, 0.0, 0.0);
            let picked = choose(anchor, &nodes, |rows| {
                assert_eq!(rows[0].command, Some(0));
                assert!(!rows[0].checkable);
                assert_eq!(rows[1].command, None);
                let leaf = &rows[1].children[0];
                assert!(leaf.enabled && leaf.checkable && leaf.checked && leaf.separator);
                assert_eq!(leaf.title, title);
                assert!(!rows[2].enabled);
                assert_eq!(rows[2].children[0].command, None);
                Ok(leaf.command)
            })
            .unwrap();
            assert_eq!(picked, Some("chosen"));
            assert_eq!(choose(anchor, &nodes, |_| Ok(None)).unwrap(), None);
            assert_eq!(choose::<()>(anchor, &[], |_| unreachable!()).unwrap(), None);
        }

        #[test]
        fn invalid_anchors_do_not_enter_native_tracking() {
            for anchor in [
                Rect::new(f32::NAN, 0.0, 0.0, 0.0),
                Rect::new(0.0, 0.0, f32::INFINITY, 0.0),
                Rect::new(0.0, 0.0, 0.0, -1.0),
            ] {
                assert_eq!(
                    choose::<()>(anchor, &[], |_| unreachable!())
                        .unwrap_err()
                        .kind(),
                    io::ErrorKind::InvalidInput
                );
            }
        }
    }
}
