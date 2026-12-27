//! Items of a cascade that can carry a radio mark. The application chooses which entries are
//! selected; the cascade only makes the corresponding menus and returns the chosen item's id.

use super::{Cascade, DELAY, Node, RootAlign, RootFit};
use crate::gfx::Rect;
use crate::menu::Item;
use crate::menu::{Look, MarkedItem};

/// A node for [`Cascade::new_marked`]. Unlike a [`Node`] literal, it can hold an item made with
/// [`Item::radio`](crate::menu::Item::radio) as well as an ordinary item or toggle.
#[derive(Clone, Debug)]
pub struct MarkedNode<T> {
    pub(super) item: MarkedItem<T>,
    pub(super) children: Vec<MarkedNode<T>>,
    /// The filter field of the submenu this node opens ([`MarkedNode::with_filter`]).
    pub(super) filter: Option<String>,
    /// Children to be loaded ([`MarkedNode::lazy`]).
    pub(super) lazy: Option<super::levels::Lazy>,
    pub(super) picker: Option<Box<super::FolderPicker<T>>>,
}

impl<T> MarkedNode<T> {
    /// A leaf the application can choose. Give it an ordinary [`Item`](crate::menu::Item) or
    /// one made with [`Item::radio`](crate::menu::Item::radio); this does not change activation.
    pub fn new(item: impl Into<MarkedItem<T>>) -> Self {
        Self::submenu(item, Vec::new())
    }

    /// A node that opens `children` beside it. As with [`Node::submenu`], an empty list makes
    /// it a leaf instead.
    pub fn submenu(item: impl Into<MarkedItem<T>>, children: Vec<Self>) -> Self {
        Self {
            item: item.into(),
            children,
            filter: None,
            lazy: None,
            picker: None,
        }
    }

    /// Whether the node opens a submenu: it has children, or its children are to be loaded.
    pub(super) fn opens(&self) -> bool {
        !self.children.is_empty() || self.lazy.is_some() || self.picker.is_some()
    }
}

impl<T> From<Item<T>> for MarkedNode<T> {
    /// A leaf holding the item, so a list of items can be given where nodes are asked for
    /// ([`Cascade::set_children`]).
    fn from(item: Item<T>) -> Self {
        Self::new(item)
    }
}

impl<T> From<Node<T>> for MarkedNode<T> {
    fn from(node: Node<T>) -> Self {
        Self::submenu(
            node.item,
            node.children.into_iter().map(Self::from).collect(),
        )
    }
}

impl<T: Clone> Cascade<T> {
    /// Anchors a cascade that can mix radio items and ordinary items at `anchor`, like
    /// [`Cascade::new`]. For a context menu at the pointer, give an anchor of zero size.
    /// The mark kind is kept when a submenu is closed and opened again.
    pub fn new_marked(nodes: Vec<MarkedNode<T>>, anchor: Rect) -> Self {
        let mut cascade = Self {
            nodes,
            anchor,
            menus: Vec::new(),
            path: Vec::new(),
            focus: 0,
            pending: None,
            apex: None,
            last: None,
            delay: DELAY,
            access: false,
            access_visible: true,
            keys_cancel_wait: false,
            picker_escape_closed: false,
            picker_tab_forwarded: false,
            #[cfg(feature = "host")]
            hosted_picker_session: None,
            look: Look::ROUNDED,
            keep_open: false,
            min_w: 0.0,
            align: RootAlign::Left,
            fit: RootFit::Flip,
            high_contrast: false,
            root_filter: None,
            wanted: Vec::new(),
            by_key: false,
            bar_down: false,
        };
        cascade.menus.push(cascade.root());
        cascade
    }
}
