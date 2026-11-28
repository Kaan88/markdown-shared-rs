//! The Linux backend: the desktop's notification server (`org.freedesktop.Notifications`) on
//! the session bus, through zbus.
//!
//! A notification is sent with `Notify`, which answers the server's number for it; a later one
//! with the same tag passes that number to replace it. The server's `ActionInvoked` and
//! `NotificationClosed` signals are heard on one thread of its own, in the order the server
//! sent them (a click is never lost to the close that follows it), which turns the server's
//! numbers back into [`Id`]s and queues an [`Event`]; it ends at the first signal after the
//! [`Server`] is dropped, or when the bus goes. A closed notification's number is forgotten,
//! whatever closed it.
//!
//! Every call to the server has a time limit ([`METHOD_TIMEOUT`]): a server that owns its name
//! but does not answer makes the call fail, not hang the caller's thread. That includes the
//! first call, which starts a server activated on demand: one slower than that to start makes
//! [`Server::open`] fail. A server that reads
//! markup in the body (`body-markup`) gets the body with `&`, `<` and `>` escaped, so the text
//! shows as it was given.

use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use zbus::blocking::{Connection, MessageIterator, Proxy};
use zbus::message::Type;
use zbus::zvariant::Value;

use super::{Event, Id, Identity, Inbox, Notification, Urgency, file_url};

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

/// The action key the specification gives a click on the notification itself.
const DEFAULT: &str = "default";

/// `NotificationClosed`'s reason when the person closed it.
const DISMISSED: u32 = 2;

/// How long a call to the notification server may take before it fails.
const METHOD_TIMEOUT: Duration = Duration::from_secs(5);

fn err(e: zbus::Error) -> io::Error {
    io::Error::other(e)
}

/// The server's numbers for the notifications shown, both ways, and for each number the serial
/// of the server's message that gave it (the `Notify` reply).
#[derive(Default)]
struct Numbers {
    ids: HashMap<u32, Id>,
    numbers: HashMap<Id, u32>,
    serials: HashMap<u32, u32>,
}

impl Numbers {
    fn insert(&mut self, id: Id, number: u32, serial: u32) {
        if let Some(old) = self.ids.insert(number, id) {
            self.numbers.remove(&old);
        }
        self.numbers.insert(id, number);
        self.serials.insert(number, serial);
    }

    fn remove(&mut self, id: Id) -> Option<u32> {
        let number = self.numbers.remove(&id)?;
        self.ids.remove(&number);
        self.serials.remove(&number);
        Some(number)
    }
}

pub(super) struct Server {
    proxy: Proxy<'static>,
    app_name: String,
    app_id: String,
    numbers: Arc<Mutex<Numbers>>,
    /// The server reads markup in the body, so the body is escaped.
    markup: bool,
    /// Kept so that the listening thread ends once this is dropped.
    _alive: Arc<()>,
}

/// The body as a server that reads markup must get it to show it as text: `&`, `<` and `>`
/// as entities. Nothing else is changed.
fn escape_markup(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    for c in body.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c => out.push(c),
        }
    }
    out
}

/// The `actions` list: key and label in turn, the click on the body first.
pub(super) fn actions(n: &Notification) -> Vec<String> {
    let mut out = vec![DEFAULT.to_string(), String::new()];
    for a in n.shown_actions() {
        out.push(a.id.clone());
        out.push(a.label.clone());
    }
    out
}

/// The `urgency` hint's byte.
pub(super) fn urgency(u: Urgency) -> u8 {
    match u {
        Urgency::Low => 0,
        Urgency::Normal => 1,
        Urgency::Critical => 2,
    }
}

/// The event an `ActionInvoked` key stands for.
pub(super) fn invoked(id: Id, key: &str) -> Event {
    if key == DEFAULT {
        Event::Clicked(id)
    } else {
        Event::Action(id, key.to_string())
    }
}

impl Server {
    pub(super) fn open(identity: &Identity, inbox: Arc<Inbox>) -> io::Result<Server> {
        let bus = zbus::blocking::connection::Builder::session()
            .and_then(|b| b.method_timeout(METHOD_TIMEOUT).build())
            .map_err(err)?;
        let proxy = Proxy::new(&bus, NAME, PATH, NAME).map_err(err)?;
        // Is there a server at all? Asking starts one that is activated on demand.
        proxy
            .call::<_, _, (String, String, String, String)>("GetServerInformation", &())
            .map_err(err)?;
        let markup = proxy
            .call::<_, _, Vec<String>>("GetCapabilities", &())
            .is_ok_and(|caps| caps.iter().any(|c| c == "body-markup"));
        let numbers = Arc::new(Mutex::new(Numbers::default()));
        let alive = Arc::new(());
        listen(&bus, &inbox, &numbers, &alive)?;
        Ok(Server {
            proxy,
            app_name: identity.name.to_string(),
            app_id: identity.app_id.to_string(),
            numbers,
            markup,
            _alive: alive,
        })
    }

    pub(super) fn show(
        &mut self,
        id: Id,
        replaces: Option<Id>,
        n: &Notification,
    ) -> io::Result<()> {
        let replaces_number = replaces
            .and_then(|r| {
                self.numbers
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .numbers
                    .get(&r)
                    .copied()
            })
            .unwrap_or(0);
        let mut hints: HashMap<&str, Value<'_>> = HashMap::new();
        hints.insert("urgency", Value::from(urgency(n.urgency)));
        if !self.app_id.is_empty() {
            hints.insert("desktop-entry", Value::from(self.app_id.as_str()));
        }
        if n.silent || n.urgency == Urgency::Low {
            hints.insert("suppress-sound", Value::from(true));
        }
        let image = n.image.as_deref().map(file_url);
        if let Some(url) = &image {
            hints.insert("image-path", Value::from(url.as_str()));
        }
        let actions = actions(n);
        let actions: Vec<&str> = actions.iter().map(String::as_str).collect();
        let body = if self.markup {
            escape_markup(&n.body)
        } else {
            n.body.clone()
        };
        // -1: the server's own timeout; a critical one stays by the specification.
        // The reply's serial orders it against the server's signals, which come on the same
        // connection: a replacement keeps the old number, and a close of the old one sent
        // before this reply must not forget the new one.
        let reply = self
            .proxy
            .call_method(
                "Notify",
                &(
                    self.app_name.as_str(),
                    replaces_number,
                    "",
                    n.title.as_str(),
                    body.as_str(),
                    actions,
                    hints,
                    -1i32,
                ),
            )
            .map_err(err)?;
        let number: u32 = reply.body().deserialize().map_err(err)?;
        let serial = reply.primary_header().serial_num().get();
        let mut numbers = self.numbers.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(r) = replaces {
            numbers.remove(r);
        }
        numbers.insert(id, number, serial);
        Ok(())
    }

    pub(super) fn close(&mut self, id: Id) -> io::Result<()> {
        let number = self
            .numbers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(id);
        match number {
            Some(n) => self
                .proxy
                .call::<_, _, ()>("CloseNotification", &(n,))
                .map_err(err),
            None => Ok(()),
        }
    }
}

/// What one of the server's signals means for the notifications shown.
#[derive(Debug, PartialEq, Eq)]
enum Heard {
    /// `ActionInvoked`: the server's number and the action's key.
    Invoked(u32, String),
    /// `NotificationClosed`: the server's number, whether the person closed it, and the
    /// signal's serial.
    Closed(u32, bool, u32),
}

/// Reads a signal by its name and body; `None` for any other or a body of the wrong shape.
fn heard(msg: &zbus::Message) -> Option<Heard> {
    let header = msg.header();
    match header.member()?.as_str() {
        "ActionInvoked" => {
            let (number, key) = msg.body().deserialize::<(u32, String)>().ok()?;
            Some(Heard::Invoked(number, key))
        }
        "NotificationClosed" => {
            let (number, reason) = msg.body().deserialize::<(u32, u32)>().ok()?;
            let serial = msg.primary_header().serial_num().get();
            Some(Heard::Closed(number, reason == DISMISSED, serial))
        }
        _ => None,
    }
}

/// What a signal does to the numbers, and the event it gives: a click or a button for a
/// notification still shown, a dismissal for one the person closed. A closed one's number is
/// forgotten whatever closed it (expired, closed by the application or by the server).
fn apply(numbers: &mut Numbers, heard: Heard) -> Option<Event> {
    match heard {
        Heard::Invoked(number, key) => {
            let id = numbers.ids.get(&number).copied()?;
            Some(invoked(id, &key))
        }
        Heard::Closed(number, dismissed, serial) => {
            // A close the server sent before the reply that gave the number again (to a
            // notification that replaced the closed one) is about the old one: nothing.
            if numbers
                .serials
                .get(&number)
                .is_some_and(|&given| serial < given)
            {
                return None;
            }
            let id = numbers.ids.get(&number).copied()?;
            numbers.remove(id);
            dismissed.then_some(Event::Dismissed(id))
        }
    }
}

/// Hears the server's two signals on one thread of its own, in the order they were sent.
fn listen(
    bus: &Connection,
    inbox: &Arc<Inbox>,
    numbers: &Arc<Mutex<Numbers>>,
    alive: &Arc<()>,
) -> io::Result<()> {
    let rule = zbus::MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(NAME)
        .and_then(|b| b.interface(NAME))
        .and_then(|b| b.path(PATH))
        .map_err(err)?
        .build();
    // Subscribed here, before any notification is shown, so no answer is missed.
    let signals = MessageIterator::for_match_rule(rule, bus, None).map_err(err)?;
    let inbox = Arc::downgrade(inbox);
    let numbers = numbers.clone();
    let alive: Weak<()> = Arc::downgrade(alive);
    std::thread::Builder::new()
        .name("notify signals".into())
        .spawn(move || {
            for msg in signals {
                let (Some(inbox), Some(_)) = (inbox.upgrade(), alive.upgrade()) else {
                    break;
                };
                let Ok(msg) = msg else { continue };
                let Some(heard) = heard(&msg) else { continue };
                let event = apply(
                    &mut numbers.lock().unwrap_or_else(PoisonError::into_inner),
                    heard,
                );
                if let Some(event) = event {
                    inbox.push(event);
                }
            }
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_body_click_comes_first_and_buttons_follow_in_pairs() {
        let n = Notification::new("t", "b")
            .action("next", "Next")
            .action("", "no id")
            .action("pause", "Pause");
        assert_eq!(
            actions(&n),
            ["default", "", "next", "Next", "pause", "Pause"]
        );
        assert_eq!(invoked(Id(3), "default"), Event::Clicked(Id(3)));
        assert_eq!(invoked(Id(3), "next"), Event::Action(Id(3), "next".into()));
        assert_eq!(urgency(Urgency::Critical), 2);
    }

    #[test]
    fn numbers_go_both_ways_and_a_reused_number_forgets_the_old_id() {
        let mut n = Numbers::default();
        n.insert(Id(1), 7, 1);
        n.insert(Id(2), 7, 2);
        assert_eq!(n.ids.get(&7), Some(&Id(2)));
        assert_eq!(n.remove(Id(1)), None);
        assert_eq!(n.remove(Id(2)), Some(7));
        assert!(n.ids.is_empty() && n.numbers.is_empty());
    }

    #[test]
    fn a_click_then_the_close_gives_the_click_and_every_close_forgets_the_number() {
        let mut n = Numbers::default();
        n.insert(Id(1), 7, 1);
        n.insert(Id(2), 8, 2);
        n.insert(Id(3), 9, 3);
        // The order the server sends: the click, then the close that follows it.
        assert_eq!(
            apply(&mut n, Heard::Invoked(7, "next".into())),
            Some(Event::Action(Id(1), "next".into()))
        );
        assert_eq!(apply(&mut n, Heard::Closed(7, false, 10)), None);
        assert_eq!(apply(&mut n, Heard::Invoked(7, "next".into())), None);
        // Expired: no event, and the number is gone too.
        assert_eq!(apply(&mut n, Heard::Closed(8, false, 11)), None);
        assert_eq!(
            apply(&mut n, Heard::Closed(9, true, 12)),
            Some(Event::Dismissed(Id(3)))
        );
        assert!(n.ids.is_empty() && n.numbers.is_empty());
        // A number never shown is nothing.
        assert_eq!(apply(&mut n, Heard::Closed(40, true, 13)), None);
    }

    #[test]
    fn a_late_close_of_the_replaced_notification_keeps_its_replacement() {
        let mut n = Numbers::default();
        n.insert(Id(1), 7, 5);
        // Id 2 replaces Id 1 and gets number 7 again in the reply with serial 9; the server
        // had sent the expiry of the old one with serial 8, heard only now.
        n.remove(Id(1));
        n.insert(Id(2), 7, 9);
        assert_eq!(apply(&mut n, Heard::Closed(7, true, 8)), None);
        assert_eq!(n.ids.get(&7), Some(&Id(2)));
        assert_eq!(
            apply(&mut n, Heard::Invoked(7, "default".into())),
            Some(Event::Clicked(Id(2)))
        );
        // A close sent after the reply is the replacement's own.
        assert_eq!(
            apply(&mut n, Heard::Closed(7, true, 10)),
            Some(Event::Dismissed(Id(2)))
        );
        assert!(n.ids.is_empty() && n.numbers.is_empty() && n.serials.is_empty());
    }

    #[test]
    fn markup_is_escaped_and_the_rest_of_the_body_is_kept() {
        assert_eq!(
            escape_markup("a < b & c > d <b>\u{e9}</b>"),
            "a &lt; b &amp; c &gt; d &lt;b&gt;\u{e9}&lt;/b&gt;"
        );
        assert_eq!(escape_markup(""), "");
    }
}
