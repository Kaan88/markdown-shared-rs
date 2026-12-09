//! The Linux backend: a StatusNotifierItem with its menu as `com.canonical.dbusmenu`, served by
//! zbus on a connection of its own and registered with the desktop's StatusNotifierWatcher.
//!
//! The tray reads the properties when it likes and is told of a change by the item's
//! `NewIcon` and `NewToolTip` signals and the menu's `LayoutUpdated`, which this sends itself.
//! The icon is sent as pixels (`IconPixmap`, ARGB in network order), so no icon theme is
//! needed. The menu's items are numbered from 1 in the order shown (0 is the root), anew with
//! each [`Item::set_menu`]; its revision counts the changes.
//!
//! Every call on the bus is made on a thread of the tray's own ([`Worker`]), never on the
//! caller's: the setters change what the bus answers from and hand the signal to that thread,
//! which takes everything queued at once and tells each kind of change once. Every call it makes
//! has a time limit ([`METHOD_TIMEOUT`]). The thread registers with the watcher, and registers
//! again after a pause that grows when the watcher did not answer in time, when the watcher
//! comes on the bus (heard through `NameOwnerChanged` on a second thread), and with the next
//! change while it is not registered. Its outcome is the inbox's [`Presence`]. Dropping the
//! [`Item`] closes the connection at once (on a short thread of its own, so the drop never
//! waits for the socket), which releases the name, takes the icon away, fails a registration
//! still waiting for the watcher, and ends the second thread; the tray's thread then ends.

use std::collections::HashMap;
use std::io;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};

use mdshared_text::image::Image;
use zbus::blocking::{Connection, MessageIterator, Proxy, connection};
use zbus::zvariant::{ObjectPath, OwnedValue, Value};
use zbus::{fdo, interface};

use super::{Entry, Event, Identity, Inbox, Presence, marked};

const ITEM_PATH: &str = "/StatusNotifierItem";
const MENU_PATH: &str = "/MenuBar";
const ITEM: &str = "org.kde.StatusNotifierItem";
const MENU: &str = "com.canonical.dbusmenu";

/// How long a call on the tray's connection may take before it fails.
const METHOD_TIMEOUT: Duration = Duration::from_secs(5);

fn err(e: zbus::Error) -> io::Error {
    io::Error::other(e)
}

/// An icon as StatusNotifierItem sends it: width, height and ARGB32 in network byte order.
pub(super) type Pixmap = (i32, i32, Vec<u8>);

/// The picture as pixmaps: at 22 and 32 px for a tray that picks the nearest, and as it is.
pub(super) fn pixmaps(image: &Image) -> Vec<Pixmap> {
    let mut out = Vec::new();
    let mut put = |im: &Image| {
        let mut argb = Vec::with_capacity(im.rgba.len());
        for p in im.rgba.as_chunks::<4>().0 {
            argb.extend_from_slice(&[p[3], p[0], p[1], p[2]]);
        }
        out.push((im.width as i32, im.height as i32, argb));
    };
    for size in [22, 32] {
        if image.width != size
            && let Some(s) = image.scaled(size, size)
        {
            put(&s);
        }
    }
    put(image);
    out
}

/// What the item and its menu answer from, shared with zbus's thread.
struct Shown {
    title: String,
    tooltip: String,
    icon: Vec<Pixmap>,
    menu: Vec<Entry>,
    revision: u32,
}

fn lock(shown: &Mutex<Shown>) -> std::sync::MutexGuard<'_, Shown> {
    shown.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The properties of a menu's entry as dbusmenu names them.
pub(super) fn properties(entry: &Entry) -> HashMap<String, OwnedValue> {
    let mut m = HashMap::new();
    let mut put = |k: &str, v: Value<'_>| {
        if let Ok(v) = OwnedValue::try_from(v) {
            m.insert(k.to_string(), v);
        }
    };
    match entry {
        Entry::Separator => put("type", Value::from("separator")),
        Entry::Item {
            text,
            access,
            enabled,
            checked,
            hint,
            ..
        } => {
            put("label", Value::from(marked(text, *access, '_')));
            if !enabled {
                put("enabled", Value::from(false));
            }
            if let Some(on) = checked {
                put("toggle-type", Value::from("checkmark"));
                put("toggle-state", Value::from(i32::from(*on)));
            }
            // dbusmenu's shortcut is a list of key names that trays draw differently or not
            // at all; the hint goes to the accessible description instead.
            if !hint.is_empty() {
                put("accessible-desc", Value::from(hint.as_str()));
            }
        }
    }
    m
}

/// A menu's layout as `GetLayout` answers it: the root (0) with every entry (1, 2, ...) as its
/// child.
pub(super) type Layout = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);

/// The root's properties.
fn root_properties() -> HashMap<String, OwnedValue> {
    let mut root = HashMap::new();
    if let Ok(v) = OwnedValue::try_from(Value::from("submenu")) {
        root.insert("children-display".to_string(), v);
    }
    root
}

pub(super) fn layout(menu: &[Entry]) -> Layout {
    let children = menu
        .iter()
        .enumerate()
        .filter_map(|(i, e)| {
            let props: HashMap<String, Value<'_>> = properties(e)
                .into_iter()
                .map(|(k, v)| (k, Value::from(v)))
                .collect();
            let child = (i as i32 + 1, props, Vec::<Value<'_>>::new());
            OwnedValue::try_from(Value::from(child)).ok()
        })
        .collect();
    (0, root_properties(), children)
}

/// The application's id of the menu's entry `n` (counted from 1), if it is an enabled item.
pub(super) fn chosen(menu: &[Entry], n: i32) -> Option<u32> {
    let i = usize::try_from(n).ok()?.checked_sub(1)?;
    match menu.get(i)? {
        Entry::Item { id, enabled, .. } if *enabled => Some(*id),
        _ => None,
    }
}

/// The properties of entry `id` (0 the root) of `menu`.
fn properties_of(menu: &[Entry], id: i32) -> HashMap<String, OwnedValue> {
    if id == 0 {
        return root_properties();
    }
    usize::try_from(id)
        .ok()
        .and_then(|i| i.checked_sub(1))
        .and_then(|i| menu.get(i))
        .map(properties)
        .unwrap_or_default()
}

struct StatusItem {
    id: String,
    shown: Arc<Mutex<Shown>>,
    inbox: Arc<Inbox>,
}

#[interface(name = "org.kde.StatusNotifierItem")]
impl StatusItem {
    fn activate(&self, _x: i32, _y: i32) {
        self.inbox.push(Event::Clicked);
    }

    fn secondary_activate(&self, _x: i32, _y: i32) {
        self.inbox.push(Event::MiddleClicked);
    }

    /// The tray shows the menu itself from `Menu`; nothing to do here.
    fn context_menu(&self, _x: i32, _y: i32) {}

    fn scroll(&self, _delta: i32, _orientation: &str) {}

    #[zbus(property)]
    fn category(&self) -> &str {
        "ApplicationStatus"
    }

    #[zbus(property)]
    fn id(&self) -> String {
        self.id.clone()
    }

    #[zbus(property)]
    fn title(&self) -> String {
        lock(&self.shown).title.clone()
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "Active"
    }

    #[zbus(property)]
    fn window_id(&self) -> i32 {
        0
    }

    #[zbus(property)]
    fn icon_name(&self) -> &str {
        ""
    }

    #[zbus(property)]
    fn icon_pixmap(&self) -> Vec<Pixmap> {
        lock(&self.shown).icon.clone()
    }

    #[zbus(property)]
    fn tool_tip(&self) -> (String, Vec<Pixmap>, String, String) {
        let s = lock(&self.shown);
        (
            String::new(),
            Vec::new(),
            s.title.clone(),
            s.tooltip.clone(),
        )
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn menu(&self) -> ObjectPath<'static> {
        ObjectPath::from_static_str_unchecked(MENU_PATH)
    }
}

struct DbusMenu {
    shown: Arc<Mutex<Shown>>,
    inbox: Arc<Inbox>,
}

impl DbusMenu {
    fn clicked(&self, id: i32, event_id: &str) {
        if event_id == "clicked"
            && let Some(app_id) = chosen(&lock(&self.shown).menu, id)
        {
            self.inbox.push(Event::Chosen(app_id));
        }
    }
}

#[interface(name = "com.canonical.dbusmenu")]
impl DbusMenu {
    fn get_layout(
        &self,
        parent_id: i32,
        _recursion_depth: i32,
        _property_names: Vec<String>,
    ) -> (u32, Layout) {
        let s = lock(&self.shown);
        if parent_id == 0 {
            return (s.revision, layout(&s.menu));
        }
        // The entries have no children of their own.
        (
            s.revision,
            (parent_id, properties_of(&s.menu, parent_id), Vec::new()),
        )
    }

    fn get_group_properties(
        &self,
        ids: Vec<i32>,
        _property_names: Vec<String>,
    ) -> Vec<(i32, HashMap<String, OwnedValue>)> {
        let s = lock(&self.shown);
        let ids = if ids.is_empty() {
            (0..=s.menu.len() as i32).collect()
        } else {
            ids
        };
        ids.into_iter()
            .map(|id| (id, properties_of(&s.menu, id)))
            .collect()
    }

    fn get_property(&self, id: i32, name: &str) -> fdo::Result<OwnedValue> {
        properties_of(&lock(&self.shown).menu, id)
            .remove(name)
            .ok_or_else(|| fdo::Error::InvalidArgs(format!("no property {name} on {id}")))
    }

    fn event(&self, id: i32, event_id: &str, _data: OwnedValue, _timestamp: u32) {
        self.clicked(id, event_id);
    }

    fn event_group(&self, events: Vec<(i32, String, OwnedValue, u32)>) -> Vec<i32> {
        for (id, event_id, _, _) in events {
            self.clicked(id, &event_id);
        }
        Vec::new()
    }

    fn about_to_show(&self, _id: i32) -> bool {
        false
    }

    fn about_to_show_group(&self, _ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        (Vec::new(), Vec::new())
    }

    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }

    #[zbus(property)]
    fn text_direction(&self) -> &str {
        "ltr"
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "normal"
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        Vec::new()
    }
}

/// Which bus the tray goes on: the session's, or (in tests) a private one.
pub(super) enum Bus {
    Session,
    #[cfg(test)]
    Address(String),
}

/// What the tray's thread is asked to do.
enum Cmd {
    /// The icon, the tooltip or the menu changed: tell the tray (and register, if not yet).
    Changed(Change),
    /// The watcher came on the bus (the desktop's shell started or restarted).
    WatcherAppeared,
    /// The watcher left the bus: the icon is gone with it.
    WatcherGone,
    /// The [`Item`] was dropped.
    Quit,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Change {
    Icon,
    Tooltip,
    Menu,
}

/// The first pause before a watcher that did not answer in time is asked again; it doubles
/// with each failure up to [`RETRY_MAX`].
const RETRY_FIRST: Duration = Duration::from_secs(5);
const RETRY_MAX: Duration = Duration::from_secs(60);

const WATCHER: &str = "org.kde.StatusNotifierWatcher";

/// The connection as both sides see it, so that dropping the [`Item`] can close it while the
/// tray's thread is held in a call.
#[derive(Default)]
struct Link {
    /// The tray's connection, once the thread made it.
    connection: Option<Connection>,
    /// The [`Item`] was dropped: a connection made after this is closed at once.
    dropped: bool,
}

fn lock_link(link: &Mutex<Link>) -> std::sync::MutexGuard<'_, Link> {
    link.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The tray's side the caller holds: the shared state the bus answers from, and the way to
/// the tray's thread, which makes every call on the bus.
pub(super) struct Item {
    tx: mpsc::Sender<Cmd>,
    shown: Arc<Mutex<Shown>>,
    inbox: Arc<Inbox>,
    link: Arc<Mutex<Link>>,
}

impl Item {
    /// Starts the tray's thread. With `wait`, waits for the first registration's answer and
    /// answers its error, as the tray always did; without, returns at once.
    pub(super) fn open(
        identity: &Identity,
        icon: &Image,
        inbox: Arc<Inbox>,
        bus: Bus,
        wait: bool,
    ) -> io::Result<Item> {
        static COUNT: AtomicU32 = AtomicU32::new(1);
        let shown = Arc::new(Mutex::new(Shown {
            title: identity.name.to_string(),
            tooltip: String::new(),
            icon: pixmaps(icon),
            menu: Vec::new(),
            revision: 1,
        }));
        // The first tray of a process keeps the name it always had.
        let name = format!(
            "org.kde.StatusNotifierItem-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        );
        let (tx, rx) = mpsc::channel();
        let (first_tx, first_rx) = mpsc::channel();
        let link = Arc::new(Mutex::new(Link::default()));
        let mut worker = Worker {
            link: link.clone(),
            bus,
            name,
            id: identity.id.to_string(),
            shown: shown.clone(),
            inbox: inbox.clone(),
            tx: tx.clone(),
            connection: None,
            registered: false,
            retry_at: None,
            backoff: RETRY_FIRST,
            first: wait.then_some(first_tx),
        };
        std::thread::Builder::new()
            .name("tray bus".into())
            .spawn(move || worker.run(rx))?;
        let item = Item {
            tx,
            shown,
            inbox,
            link,
        };
        if wait {
            // The thread always answers before it ends; a closed channel is a thread that
            // panicked.
            first_rx
                .recv()
                .unwrap_or_else(|_| Err(io::Error::other("the tray's thread ended")))?;
        }
        Ok(item)
    }

    fn changed(&self, change: Change) -> io::Result<()> {
        self.tx
            .send(Cmd::Changed(change))
            .map_err(|_| io::Error::other("the tray's thread ended"))
    }

    pub(super) fn set_icon(&mut self, icon: &Image) -> io::Result<()> {
        lock(&self.shown).icon = pixmaps(icon);
        self.changed(Change::Icon)
    }

    pub(super) fn set_tooltip(&mut self, text: &str) -> io::Result<()> {
        lock(&self.shown).tooltip = text.to_string();
        self.changed(Change::Tooltip)
    }

    pub(super) fn set_menu(&mut self, menu: &[Entry]) -> io::Result<()> {
        {
            let mut s = lock(&self.shown);
            if s.menu == menu {
                return Ok(());
            }
            s.menu = menu.to_vec();
            s.revision = s.revision.wrapping_add(1);
        }
        self.changed(Change::Menu)
    }
}

impl Drop for Item {
    fn drop(&mut self) {
        // Nobody reads the tray's events or presence any more.
        self.inbox.mute();
        // Closing the socket releases the name now, and fails a call the tray's thread is
        // waiting in (a registration the watcher holds), instead of after its time limit. It
        // is closed on a thread of its own: closing waits for a write in progress, which a
        // socket that backed up can hold, and the caller must not wait for that.
        let connection = {
            let mut link = lock_link(&self.link);
            link.dropped = true;
            link.connection.take()
        };
        if let Some(c) = connection {
            // A thread that cannot start leaves the close to the tray's thread, as before.
            _ = std::thread::Builder::new()
                .name("tray close".into())
                .spawn(move || _ = c.close());
        }
        _ = self.tx.send(Cmd::Quit);
    }
}

/// The tray's thread: owns the connection and makes every call on it, in the order asked.
struct Worker {
    /// The connection shared with the [`Item`], which closes it when dropped.
    link: Arc<Mutex<Link>>,
    bus: Bus,
    name: String,
    id: String,
    shown: Arc<Mutex<Shown>>,
    inbox: Arc<Inbox>,
    /// For the thread that hears the watcher come and go.
    tx: mpsc::Sender<Cmd>,
    connection: Option<Connection>,
    registered: bool,
    /// When to ask a watcher that did not answer in time again.
    retry_at: Option<Instant>,
    backoff: Duration,
    /// Where the first registration's answer goes, for an [`Item::open`] that waits.
    first: Option<mpsc::Sender<io::Result<()>>>,
}

/// Whether a failed registration is worth asking again after a pause: not when there is no
/// watcher (its coming is heard) nor when it refused.
fn transient(e: &zbus::Error) -> bool {
    match e {
        zbus::Error::InputOutput(e) => e.kind() == io::ErrorKind::TimedOut,
        zbus::Error::MethodError(name, _, _) => !matches!(
            name.as_str(),
            "org.freedesktop.DBus.Error.ServiceUnknown"
                | "org.freedesktop.DBus.Error.NameHasNoOwner"
                | "org.freedesktop.DBus.Error.UnknownMethod"
                | "org.freedesktop.DBus.Error.UnknownObject"
                | "org.freedesktop.DBus.Error.UnknownInterface"
        ),
        zbus::Error::FDO(e) => !matches!(
            **e,
            fdo::Error::ServiceUnknown(_)
                | fdo::Error::NameHasNoOwner(_)
                | fdo::Error::UnknownMethod(_)
                | fdo::Error::UnknownObject(_)
                | fdo::Error::UnknownInterface(_)
        ),
        _ => false,
    }
}

impl Worker {
    fn run(&mut self, rx: mpsc::Receiver<Cmd>) {
        let mut changes: Vec<Change> = Vec::new();
        let mut register = true;
        loop {
            self.step(&mut changes, register);
            register = false;
            // Wait for the next command, or for the time to ask the watcher again; nothing
            // else wakes this thread, so an idle tray does no work.
            let first = match self.retry_at {
                Some(at) => match rx.recv_timeout(at.saturating_duration_since(Instant::now())) {
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        self.retry_at = None;
                        register = true;
                        None
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => Some(Cmd::Quit),
                    Ok(cmd) => Some(cmd),
                },
                None => Some(rx.recv().unwrap_or(Cmd::Quit)),
            };
            // Take everything queued at once: a burst of changes is told once each.
            let mut quit = false;
            for cmd in first
                .into_iter()
                .chain(std::iter::from_fn(|| rx.try_recv().ok()))
            {
                match cmd {
                    Cmd::Changed(c) => {
                        if !changes.contains(&c) {
                            changes.push(c);
                        }
                        // While a pause runs out, the pause decides: a starved watcher is
                        // not asked again with every tooltip.
                        register |= !self.registered && self.retry_at.is_none();
                    }
                    Cmd::WatcherAppeared => {
                        self.registered = false;
                        register = true;
                    }
                    Cmd::WatcherGone => {
                        self.registered = false;
                        self.inbox.set_presence(Presence::Hidden);
                    }
                    Cmd::Quit => quit = true,
                }
            }
            if quit {
                break;
            }
        }
        // Closing the socket, not only dropping this handle (the watcher's listener holds
        // another), releases the name at once, which takes the icon away.
        if let Some(c) = self.connection.take() {
            _ = c.close();
        }
    }

    /// Registers when asked to and not registered, then tells the tray of the changes.
    fn step(&mut self, changes: &mut Vec<Change>, register: bool) {
        if register && !self.registered {
            match self.register() {
                Ok(()) => {
                    self.registered = true;
                    self.retry_at = None;
                    self.backoff = RETRY_FIRST;
                    // A fresh registration makes the tray read every property anew.
                    changes.clear();
                    self.inbox.set_presence(Presence::Shown);
                    if let Some(first) = self.first.take() {
                        _ = first.send(Ok(()));
                    }
                }
                Err((e, again)) => {
                    if again {
                        self.retry_at = Some(Instant::now() + self.backoff);
                        self.backoff = (self.backoff * 2).min(RETRY_MAX);
                    }
                    match self.first.take() {
                        // A tray made by waiting answers its failure to the caller, who gets
                        // no tray: nothing to wake for, so the presence is left alone.
                        Some(first) => _ = first.send(Err(e)),
                        None => self.inbox.set_presence(Presence::Hidden),
                    }
                }
            }
        }
        if self.registered {
            for change in changes.drain(..) {
                // A failed signal is not reported: the next change tells again, and a
                // registration makes the tray read everything.
                _ = self.tell(change);
            }
        }
        changes.clear();
    }

    /// Connects (once) and registers with the watcher; the error, and whether a pause and
    /// another try may help.
    fn register(&mut self) -> Result<(), (io::Error, bool)> {
        if self.connection.is_none() {
            let c = self.connect().map_err(|e| (err(e), false))?;
            let mut link = lock_link(&self.link);
            if link.dropped {
                // The Item went while the connection was made: give the name back now.
                drop(link);
                _ = c.close();
                return Err((io::Error::other("the tray was dropped"), false));
            }
            link.connection = Some(c.clone());
            drop(link);
            self.connection = Some(c);
        }
        let Some(connection) = &self.connection else {
            return Err((io::Error::other("no connection"), false));
        };
        let watcher = Proxy::new(connection, WATCHER, "/StatusNotifierWatcher", WATCHER)
            .map_err(|e| (err(e), false))?;
        watcher
            .call::<_, _, ()>("RegisterStatusNotifierItem", &(self.name.as_str(),))
            .map_err(|e| {
                let again = transient(&e);
                (
                    io::Error::new(
                        io::ErrorKind::Unsupported,
                        format!("no tray on this desktop (no StatusNotifierWatcher): {e}"),
                    ),
                    again,
                )
            })
    }

    fn connect(&self) -> zbus::Result<Connection> {
        let builder = match &self.bus {
            Bus::Session => connection::Builder::session()?,
            #[cfg(test)]
            Bus::Address(a) => connection::Builder::address(a.as_str())?,
        };
        let connection = builder
            .name(self.name.clone())?
            .serve_at(
                ITEM_PATH,
                StatusItem {
                    id: self.id.clone(),
                    shown: self.shown.clone(),
                    inbox: self.inbox.clone(),
                },
            )?
            .serve_at(
                MENU_PATH,
                DbusMenu {
                    shown: self.shown.clone(),
                    inbox: self.inbox.clone(),
                },
            )?
            .method_timeout(METHOD_TIMEOUT)
            .build()?;
        self.follow_watcher(&connection)?;
        Ok(connection)
    }

    /// Hears the watcher come and go on a thread of its own, which ends when the connection is
    /// closed or the tray's thread is gone.
    fn follow_watcher(&self, connection: &Connection) -> zbus::Result<()> {
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender("org.freedesktop.DBus")?
            .interface("org.freedesktop.DBus")?
            .member("NameOwnerChanged")?
            .add_arg(WATCHER)?
            .build();
        let signals = MessageIterator::for_match_rule(rule, connection, None)?;
        let tx = self.tx.clone();
        std::thread::Builder::new()
            .name("tray watcher".into())
            .spawn(move || {
                for msg in signals {
                    let Ok(msg) = msg else { break };
                    let Ok((_, _, owner)) = msg.body().deserialize::<(String, String, String)>()
                    else {
                        continue;
                    };
                    let cmd = if owner.is_empty() {
                        Cmd::WatcherGone
                    } else {
                        Cmd::WatcherAppeared
                    };
                    if tx.send(cmd).is_err() {
                        break;
                    }
                }
            })
            .map_err(|e| zbus::Error::InputOutput(Arc::new(e)))?;
        Ok(())
    }

    fn tell(&self, change: Change) -> zbus::Result<()> {
        let Some(connection) = &self.connection else {
            return Ok(());
        };
        match change {
            Change::Icon => connection.emit_signal(None::<&str>, ITEM_PATH, ITEM, "NewIcon", &()),
            Change::Tooltip => {
                connection.emit_signal(None::<&str>, ITEM_PATH, ITEM, "NewToolTip", &())
            }
            Change::Menu => {
                let revision = lock(&self.shown).revision;
                connection.emit_signal(
                    None::<&str>,
                    MENU_PATH,
                    MENU,
                    "LayoutUpdated",
                    &(revision, 0i32),
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menu() -> Vec<Entry> {
        super::super::entries(&[
            crate::menu::Item::new(7, "&Play"),
            crate::menu::Item::new(8, "Shuffle").checked(true),
            crate::menu::Item {
                separator_before: true,
                enabled: false,
                ..crate::menu::Item::new(9, "Q_uit")
            },
        ])
    }

    #[test]
    fn pixels_go_to_argb_in_network_order_at_the_trays_sizes() {
        let image = Image::new(1, 1, vec![10, 20, 30, 40]).unwrap();
        let p = pixmaps(&image);
        assert_eq!(p.len(), 3);
        assert_eq!(p[2], (1, 1, vec![40, 10, 20, 30]));
        assert_eq!((p[0].0, p[1].0), (22, 32));
    }

    #[test]
    fn the_layout_numbers_the_entries_from_one_under_the_root() {
        let m = menu();
        let (root, props, children) = layout(&m);
        assert_eq!(root, 0);
        assert!(props.contains_key("children-display"));
        assert_eq!(children.len(), 4);
        let label = |e: &Entry| {
            properties(e)
                .get("label")
                .and_then(|v| v.downcast_ref::<String>().ok())
        };
        assert_eq!(label(&m[0]).as_deref(), Some("_Play"));
        assert!(properties(&m[2]).contains_key("type"));
        assert_eq!(label(&m[3]).as_deref(), Some("Q__uit"));
        assert!(properties(&m[3]).contains_key("enabled"));
        assert!(properties(&m[1]).contains_key("toggle-state"));
    }

    #[test]
    fn a_click_names_the_applications_id_and_only_an_enabled_items() {
        let m = menu();
        assert_eq!(chosen(&m, 1), Some(7));
        assert_eq!(chosen(&m, 2), Some(8));
        assert_eq!(chosen(&m, 3), None, "the separator");
        assert_eq!(chosen(&m, 4), None, "disabled");
        assert_eq!(chosen(&m, 0), None);
        assert_eq!(chosen(&m, 99), None);
    }

    // The bus thread against a fake watcher on a private bus (crate::testbus).

    use crate::testbus::{Gate, TestBus};

    /// How long a test waits for an answer that must come; never reached when it passes.
    const LIMIT: Duration = Duration::from_secs(20);

    /// A watcher that reports each registration's name when it is asked, holds it at a gate,
    /// and then reports the name again.
    struct FakeWatcher {
        gate: Gate,
        asked: Mutex<mpsc::Sender<String>>,
        seen: Mutex<mpsc::Sender<String>>,
    }

    #[interface(name = "org.kde.StatusNotifierWatcher")]
    impl FakeWatcher {
        fn register_status_notifier_item(&self, service: String) {
            _ = self.asked.lock().unwrap().send(service.clone());
            self.gate.wait(LIMIT);
            _ = self.seen.lock().unwrap().send(service);
        }
    }

    /// The fake watcher on the bus: its connection, the names it answered, and the names it
    /// was asked to register (before its gate).
    fn watcher(
        bus: &TestBus,
        gate: Gate,
    ) -> (Connection, mpsc::Receiver<String>, mpsc::Receiver<String>) {
        let (tx, rx) = mpsc::channel();
        let (asked_tx, asked) = mpsc::channel();
        let c = connection::Builder::address(bus.address())
            .and_then(|b| b.name(WATCHER))
            .and_then(|b| {
                b.serve_at(
                    "/StatusNotifierWatcher",
                    FakeWatcher {
                        gate,
                        asked: Mutex::new(asked_tx),
                        seen: Mutex::new(tx),
                    },
                )
            })
            .and_then(|b| b.build())
            .expect("the fake watcher");
        (c, rx, asked)
    }

    /// A channel that is sent to when `name` leaves the bus, heard through the bus's
    /// NameOwnerChanged on a connection and a thread of their own (the fake watcher's
    /// connection is busy while its gate holds a call, and would hear nothing).
    fn gone(bus: &TestBus, name: &str) -> mpsc::Receiver<()> {
        let on = connection::Builder::address(bus.address())
            .and_then(|b| b.build())
            .expect("a listener's connection");
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender("org.freedesktop.DBus")
            .unwrap()
            .member("NameOwnerChanged")
            .unwrap()
            .add_arg(name)
            .unwrap()
            .build();
        let signals = MessageIterator::for_match_rule(rule, &on, None).unwrap();
        let (tx, gone) = mpsc::channel();
        std::thread::spawn(move || {
            let _on = on;
            for msg in signals.flatten() {
                if let Ok((_, _, owner)) = msg.body().deserialize::<(String, String, String)>()
                    && owner.is_empty()
                {
                    _ = tx.send(());
                    break;
                }
            }
        });
        gone
    }

    /// An inbox whose wake sends on a channel, so a test waits for a wake without sleeping.
    fn inbox(presence: Presence) -> (Arc<Inbox>, mpsc::Receiver<()>) {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let inbox =
            Inbox::with_presence(Box::new(move || _ = tx.lock().unwrap().send(())), presence);
        (inbox, rx)
    }

    /// Waits (on wakes) until the inbox's presence is `want`.
    fn wait_for(inbox: &Inbox, wakes: &mpsc::Receiver<()>, want: Presence) {
        let end = Instant::now() + LIMIT;
        while inbox.presence() != want {
            let left = end.saturating_duration_since(Instant::now());
            assert!(
                wakes.recv_timeout(left).is_ok(),
                "no wake; the presence stayed {:?}, not {want:?}",
                inbox.presence()
            );
        }
    }

    fn identity() -> Identity<'static> {
        Identity {
            name: "Test",
            id: "test",
        }
    }

    fn icon() -> Image {
        Image::new(1, 1, vec![1, 2, 3, 255]).unwrap()
    }

    #[test]
    fn a_watcher_that_does_not_answer_holds_neither_the_tray_nor_its_changes() {
        let Some(bus) = TestBus::start() else { return };
        let gate = Gate::default();
        let (watcher_bus, seen, _asked) = watcher(&bus, gate.clone());
        let (inbox, wakes) = inbox(Presence::Unknown);
        let mut item = Item::open(
            &identity(),
            &icon(),
            inbox.clone(),
            Bus::Address(bus.address().into()),
            false,
        )
        .unwrap();
        // Every call returns while the watcher still holds the registration at its gate: it
        // cannot have waited for the watcher's answer.
        item.set_tooltip("Song").unwrap();
        item.set_icon(&icon()).unwrap();
        item.set_menu(&super::super::entries(&[crate::menu::Item::new(
            1, "&Play",
        )]))
        .unwrap();
        assert!(seen.try_recv().is_err(), "the watcher answered nothing yet");
        assert_eq!(inbox.presence(), Presence::Unknown);
        gate.open();
        wait_for(&inbox, &wakes, Presence::Shown);
        let name = seen.recv_timeout(LIMIT).unwrap();
        assert!(name.starts_with("org.kde.StatusNotifierItem-"), "{name}");
        // The tray reads what the setters left, from the item's name on the bus.
        let props = zbus::blocking::fdo::PropertiesProxy::builder(&watcher_bus)
            .destination(name.as_str())
            .unwrap()
            .path(ITEM_PATH)
            .unwrap()
            .build()
            .unwrap();
        let tip = props.get(ITEM.try_into().unwrap(), "ToolTip").unwrap();
        let (_, _, title, text): (String, Vec<Pixmap>, String, String) = tip.try_into().unwrap();
        assert_eq!((title.as_str(), text.as_str()), ("Test", "Song"));
    }

    #[test]
    fn an_absent_watcher_hides_the_icon_and_its_coming_shows_it() {
        let Some(bus) = TestBus::start() else { return };
        let (inbox, wakes) = inbox(Presence::Unknown);
        let item = Item::open(
            &identity(),
            &icon(),
            inbox.clone(),
            Bus::Address(bus.address().into()),
            false,
        )
        .unwrap();
        wait_for(&inbox, &wakes, Presence::Hidden);
        let gate = Gate::default();
        gate.open();
        let (_watcher_bus, seen, _asked) = watcher(&bus, gate);
        wait_for(&inbox, &wakes, Presence::Shown);
        assert!(seen.recv_timeout(LIMIT).is_ok());
        drop(item);
    }

    #[test]
    fn waiting_for_an_absent_watcher_answers_the_error_it_always_did_without_a_wake() {
        let Some(bus) = TestBus::start() else { return };
        let (inbox, wakes) = inbox(Presence::Shown);
        let e = Item::open(
            &identity(),
            &icon(),
            inbox.clone(),
            Bus::Address(bus.address().into()),
            true,
        )
        .err()
        .expect("no watcher, no tray");
        assert_eq!(e.kind(), io::ErrorKind::Unsupported);
        // As before the bus thread: a tray not made calls nobody's wake.
        assert!(
            wakes.try_recv().is_err(),
            "nobody to wake for a tray not made"
        );
        assert_eq!(inbox.presence(), Presence::Shown);
    }

    #[test]
    fn dropping_the_tray_takes_its_name_off_the_bus() {
        let Some(bus) = TestBus::start() else { return };
        let gate = Gate::default();
        gate.open();
        let (_watcher_bus, seen, _asked) = watcher(&bus, gate);
        let (inbox, _wakes) = inbox(Presence::Shown);
        let item = Item::open(
            &identity(),
            &icon(),
            inbox,
            Bus::Address(bus.address().into()),
            true,
        )
        .unwrap();
        let name = seen.recv_timeout(LIMIT).unwrap();
        let gone = gone(&bus, &name);
        drop(item);
        assert!(
            gone.recv_timeout(LIMIT).is_ok(),
            "the name stayed on the bus"
        );
    }

    #[test]
    fn dropping_the_tray_while_the_watcher_holds_its_registration_takes_its_name_off_at_once() {
        let Some(bus) = TestBus::start() else { return };
        let gate = Gate::default();
        let (_watcher_bus, _seen, asked) = watcher(&bus, gate.clone());
        let (inbox, wakes) = inbox(Presence::Unknown);
        let item = Item::open(
            &identity(),
            &icon(),
            inbox.clone(),
            Bus::Address(bus.address().into()),
            false,
        )
        .unwrap();
        // The tray's thread is now in the registration, which the watcher holds at its gate.
        let name = asked.recv_timeout(LIMIT).unwrap();
        let gone = gone(&bus, &name);
        let dropped = Instant::now();
        drop(item);
        let took = dropped.elapsed();
        // Before this fix the tray's thread closed the connection only once the call gave up,
        // at its time limit; half of that is the line between "at once" and "when it gave up".
        assert!(
            gone.recv_timeout(METHOD_TIMEOUT / 2).is_ok(),
            "the name stayed on the bus while the registration waited"
        );
        assert!(took < METHOD_TIMEOUT / 2, "the drop waited: {took:?}");
        // The failed registration wakes nobody: the tray was dropped.
        assert!(wakes.try_recv().is_err());
        gate.open();
    }

    #[test]
    fn only_a_timeout_or_a_watchers_own_failure_is_tried_again_after_a_pause() {
        let timed_out =
            zbus::Error::InputOutput(Arc::new(io::Error::from(io::ErrorKind::TimedOut)));
        assert!(transient(&timed_out));
        let absent = zbus::Error::FDO(Box::new(fdo::Error::ServiceUnknown("gone".into())));
        assert!(!transient(&absent));
        assert!(transient(&zbus::Error::FDO(Box::new(fdo::Error::Failed(
            "busy".into()
        )))));
        assert!(!transient(&zbus::Error::InvalidReply));
    }
}
