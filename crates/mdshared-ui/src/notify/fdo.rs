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
//! Every call to the server is made on a thread of the notifier's own ([`Worker`]), never on the
//! caller's: [`Server::show`] and [`Server::close`] hand the notification to that thread and
//! return at once, so a notification server starved for time (a machine at full load) cannot
//! freeze the application's window. The thread makes the calls in the order they were asked, so
//! a replacement finds the number of the notification it replaces, and a close the number of
//! the one it closes. Each call has a time limit ([`METHOD_TIMEOUT`]). Its first question
//! (`GetServerInformation`, which starts a server activated on demand, then `GetCapabilities`)
//! is asked when the thread starts; a server that did not answer it is asked again before the
//! next notification. Whether the last call was answered is the inbox's [`Availability`].
//! Dropping the [`Server`] ends the thread once what was asked before is done, and the thread
//! closes the connection, which ends the signals' thread too. A server that reads
//! markup in the body (`body-markup`) gets the body with `&`, `<` and `>` escaped, so the text
//! shows as it was given.

use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::Duration;

use zbus::blocking::{Connection, MessageIterator, Proxy};
use zbus::message::Type;
use zbus::zvariant::Value;

use super::{Availability, Event, Id, Identity, Inbox, Notification, Urgency, file_url};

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

/// Which bus the notifications go on: the session's, or (in tests) a private one.
pub(super) enum Bus {
    Session,
    #[cfg(test)]
    Address(String),
}

/// What the notifications' thread is asked to do.
enum Cmd {
    Show {
        id: Id,
        replaces: Option<Id>,
        n: Notification,
    },
    Close(Id),
}

/// The caller's side: the way to the thread that makes every call to the server. Dropping it
/// ends the thread once what was asked before is done.
pub(super) struct Server {
    tx: mpsc::Sender<Cmd>,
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
    /// Starts the notifications' thread. With `wait`, waits for its first question to the
    /// server (is there one?) and answers its error, as [`super::Notifier::new`] always did;
    /// without, returns at once and the answer comes as the inbox's availability.
    pub(super) fn open(
        identity: &Identity,
        inbox: Arc<Inbox>,
        bus: Bus,
        wait: bool,
    ) -> io::Result<Server> {
        let (tx, rx) = mpsc::channel();
        let (first_tx, first_rx) = mpsc::channel();
        let mut worker = Worker {
            bus,
            app_name: identity.name.to_string(),
            app_id: identity.app_id.to_string(),
            inbox,
            numbers: Arc::new(Mutex::new(Numbers::default())),
            connection: None,
            markup: None,
            first: wait.then_some(first_tx),
        };
        std::thread::Builder::new()
            .name("notify bus".into())
            .spawn(move || worker.run(rx))?;
        if wait {
            first_rx
                .recv()
                .unwrap_or_else(|_| Err(io::Error::other("the notifications' thread ended")))?;
        }
        Ok(Server { tx })
    }

    fn send(&self, cmd: Cmd) -> io::Result<()> {
        self.tx
            .send(cmd)
            .map_err(|_| io::Error::other("the notifications' thread ended"))
    }

    pub(super) fn show(
        &mut self,
        id: Id,
        replaces: Option<Id>,
        n: &Notification,
    ) -> io::Result<()> {
        self.send(Cmd::Show {
            id,
            replaces,
            n: n.clone(),
        })
    }

    pub(super) fn close(&mut self, id: Id) -> io::Result<()> {
        self.send(Cmd::Close(id))
    }
}

/// The notifications' thread: owns the connection and makes every call to the server, in the
/// order the application asked.
struct Worker {
    bus: Bus,
    app_name: String,
    app_id: String,
    inbox: Arc<Inbox>,
    numbers: Arc<Mutex<Numbers>>,
    /// The connection and a proxy to the server on it, once made.
    connection: Option<(Connection, Proxy<'static>)>,
    /// Whether the server reads markup in the body; `None` until it answered.
    markup: Option<bool>,
    /// Where the first question's answer goes, for a [`Server::open`] that waits.
    first: Option<mpsc::Sender<io::Result<()>>>,
}

impl Worker {
    fn run(&mut self, rx: mpsc::Receiver<Cmd>) {
        let probed = self.ask();
        match self.first.take() {
            // A notifier made by waiting answers its failure to the caller, who gets no
            // notifier: nothing to wake for.
            Some(first) => {
                if probed.is_ok() {
                    self.answered(true);
                }
                _ = first.send(probed);
            }
            None => self.answered(probed.is_ok()),
        }
        // Ends when the Server is dropped and what it asked before is done.
        for cmd in rx {
            match cmd {
                Cmd::Show { id, replaces, n } => {
                    let shown = self.show(id, replaces, &n);
                    self.answered(shown.is_ok());
                }
                Cmd::Close(id) => {
                    // A close that fails is the server's business (the notification may be
                    // gone already); it does not change whether there is a server.
                    _ = self.close(id);
                }
            }
        }
        // Closing the socket ends the signals' thread now, not at the next signal.
        if let Some((c, _)) = self.connection.take() {
            _ = c.close();
        }
    }

    /// Records whether the server answered, and wakes the application when that changed.
    fn answered(&self, ok: bool) {
        self.inbox.set_availability(if ok {
            Availability::Available
        } else {
            Availability::Unavailable
        });
    }

    /// Connects (once), asks whether there is a server (which starts one activated on
    /// demand) and what it reads.
    fn ask(&mut self) -> io::Result<()> {
        let proxy = self.proxy()?;
        proxy
            .call::<_, _, (String, String, String, String)>("GetServerInformation", &())
            .map_err(err)?;
        self.markup = Some(
            proxy
                .call::<_, _, Vec<String>>("GetCapabilities", &())
                .is_ok_and(|caps| caps.iter().any(|c| c == "body-markup")),
        );
        Ok(())
    }

    /// The proxy to the server, connecting (and starting to hear its signals) the first time.
    fn proxy(&mut self) -> io::Result<Proxy<'static>> {
        if let Some((_, p)) = &self.connection {
            return Ok(p.clone());
        }
        let builder = match &self.bus {
            Bus::Session => zbus::blocking::connection::Builder::session(),
            #[cfg(test)]
            Bus::Address(a) => zbus::blocking::connection::Builder::address(a.as_str()),
        };
        let bus = builder
            .and_then(|b| b.method_timeout(METHOD_TIMEOUT).build())
            .map_err(err)?;
        let proxy = Proxy::new(&bus, NAME, PATH, NAME).map_err(err)?;
        // Subscribed before any notification is shown, so no answer is missed.
        listen(&bus, &self.inbox, &self.numbers)?;
        self.connection = Some((bus, proxy.clone()));
        Ok(proxy)
    }

    fn show(&mut self, id: Id, replaces: Option<Id>, n: &Notification) -> io::Result<()> {
        // A server that did not answer at first is asked again with each notification.
        if self.markup.is_none() {
            self.ask()?;
        }
        let proxy = self.proxy()?;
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
        let body = if self.markup == Some(true) {
            escape_markup(&n.body)
        } else {
            n.body.clone()
        };
        // -1: the server's own timeout; a critical one stays by the specification.
        // The reply's serial orders it against the server's signals, which come on the same
        // connection: a replacement keeps the old number, and a close of the old one sent
        // before this reply must not forget the new one.
        let reply = proxy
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

    fn close(&mut self, id: Id) -> io::Result<()> {
        let number = self
            .numbers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(id);
        match number {
            Some(n) => self
                .proxy()?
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
fn listen(bus: &Connection, inbox: &Arc<Inbox>, numbers: &Arc<Mutex<Numbers>>) -> io::Result<()> {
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
    std::thread::Builder::new()
        .name("notify signals".into())
        .spawn(move || {
            for msg in signals {
                let Some(inbox) = inbox.upgrade() else { break };
                // An error is the connection closed (the notifications' thread ended).
                let Ok(msg) = msg else { break };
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

    // The thread against a fake notification server on a private bus (crate::testbus).

    use crate::testbus::{Gate, TestBus};
    use std::time::Instant;

    const LIMIT: Duration = Duration::from_secs(20);

    /// A notification server that holds every call at a gate, numbers the notifications from
    /// 100, and reports each number it gave.
    struct FakeServer {
        gate: Gate,
        next: Mutex<u32>,
        given: Mutex<mpsc::Sender<(u32, String)>>,
    }

    #[zbus::interface(name = "org.freedesktop.Notifications")]
    impl FakeServer {
        fn get_server_information(&self) -> (String, String, String, String) {
            self.gate.wait(LIMIT);
            ("fake".into(), "test".into(), "1".into(), "1.2".into())
        }

        fn get_capabilities(&self) -> Vec<String> {
            vec!["body".into(), "actions".into(), "body-markup".into()]
        }

        #[allow(clippy::too_many_arguments)]
        fn notify(
            &self,
            _app_name: String,
            replaces_id: u32,
            _app_icon: String,
            _summary: String,
            body: String,
            _actions: Vec<String>,
            _hints: HashMap<String, zbus::zvariant::OwnedValue>,
            _expire_timeout: i32,
        ) -> u32 {
            self.gate.wait(LIMIT);
            let number = if replaces_id != 0 {
                replaces_id
            } else {
                let mut next = self.next.lock().unwrap();
                *next += 1;
                *next
            };
            _ = self.given.lock().unwrap().send((number, body));
            number
        }

        fn close_notification(&self, _id: u32) {}
    }

    fn server(bus: &TestBus, gate: Gate) -> (Connection, mpsc::Receiver<(u32, String)>) {
        let (tx, rx) = mpsc::channel();
        let c = zbus::blocking::connection::Builder::address(bus.address())
            .and_then(|b| b.name(NAME))
            .and_then(|b| {
                b.serve_at(
                    PATH,
                    FakeServer {
                        gate,
                        next: Mutex::new(99),
                        given: Mutex::new(tx),
                    },
                )
            })
            .and_then(|b| b.build())
            .expect("the fake notification server");
        (c, rx)
    }

    fn inbox(availability: Availability) -> (Arc<Inbox>, mpsc::Receiver<()>) {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let inbox = Arc::new(Inbox {
            events: Mutex::new(Vec::new()),
            availability: std::sync::atomic::AtomicU8::new(availability.to_u8()),
            wake: Box::new(move || _ = tx.lock().unwrap().send(())),
        });
        (inbox, rx)
    }

    /// Waits (on wakes) until `done` holds.
    fn wait_until(wakes: &mpsc::Receiver<()>, mut done: impl FnMut() -> bool) {
        let end = Instant::now() + LIMIT;
        while !done() {
            let left = end.saturating_duration_since(Instant::now());
            assert!(wakes.recv_timeout(left).is_ok(), "no wake in time");
        }
    }

    fn identity() -> Identity<'static> {
        Identity {
            name: "Test",
            app_id: "test",
            icon: None,
        }
    }

    #[test]
    fn a_server_that_does_not_answer_holds_neither_the_notifier_nor_a_notification() {
        let Some(bus) = TestBus::start() else { return };
        let gate = Gate::default();
        let (server_bus, given) = server(&bus, gate.clone());
        let (inbox, wakes) = inbox(Availability::Unknown);
        let mut notifier = Server::open(
            &identity(),
            inbox.clone(),
            Bus::Address(bus.address().into()),
            false,
        )
        .unwrap();
        // Every call returns while the server holds even its first answer at the gate.
        notifier
            .show(
                Id(1),
                None,
                &Notification::new("t", "a < b").action("next", "Next"),
            )
            .unwrap();
        notifier
            .show(Id(2), Some(Id(1)), &Notification::new("t", "second"))
            .unwrap();
        notifier
            .show(Id(3), None, &Notification::new("t", "third"))
            .unwrap();
        notifier.close(Id(3)).unwrap();
        assert!(given.try_recv().is_err(), "the server answered nothing yet");
        assert_eq!(inbox.availability(), Availability::Unknown);
        gate.open();
        wait_until(&wakes, || inbox.availability() == Availability::Available);
        // Sent in order; the body escaped for a server that reads markup; the replacement
        // given the number of the notification it replaces.
        assert_eq!(given.recv_timeout(LIMIT).unwrap(), (100, "a &lt; b".into()));
        assert_eq!(given.recv_timeout(LIMIT).unwrap(), (100, "second".into()));
        assert_eq!(given.recv_timeout(LIMIT).unwrap(), (101, "third".into()));
        // A button pressed on the replacement comes back with the Id show gave it.
        server_bus
            .emit_signal(None::<&str>, PATH, NAME, "ActionInvoked", &(100u32, "next"))
            .unwrap();
        server_bus
            .emit_signal(
                None::<&str>,
                PATH,
                NAME,
                "NotificationClosed",
                &(100u32, DISMISSED),
            )
            .unwrap();
        let mut events = Vec::new();
        wait_until(&wakes, || {
            events.extend(inbox.take());
            events.len() >= 2
        });
        assert_eq!(
            events,
            [Event::Action(Id(2), "next".into()), Event::Dismissed(Id(2))]
        );
    }

    #[test]
    fn an_absent_server_is_told_as_unavailable_and_its_coming_as_available() {
        let Some(bus) = TestBus::start() else { return };
        let (inbox, wakes) = inbox(Availability::Unknown);
        let mut notifier = Server::open(
            &identity(),
            inbox.clone(),
            Bus::Address(bus.address().into()),
            false,
        )
        .unwrap();
        wait_until(&wakes, || inbox.availability() == Availability::Unavailable);
        notifier
            .show(Id(1), None, &Notification::new("t", "lost"))
            .unwrap();
        let gate = Gate::default();
        gate.open();
        let (_server_bus, given) = server(&bus, gate);
        // The next notification asks again, and finds the server.
        notifier
            .show(Id(2), None, &Notification::new("t", "found"))
            .unwrap();
        wait_until(&wakes, || inbox.availability() == Availability::Available);
        let (_, body) = given.recv_timeout(LIMIT).unwrap();
        assert_eq!(body, "found");
    }

    #[test]
    fn waiting_for_an_absent_server_answers_the_error_it_always_did() {
        let Some(bus) = TestBus::start() else { return };
        let (inbox, wakes) = inbox(Availability::Available);
        let e = Server::open(
            &identity(),
            inbox.clone(),
            Bus::Address(bus.address().into()),
            true,
        );
        assert!(e.is_err(), "no server, no notifier");
        assert!(
            wakes.try_recv().is_err(),
            "nobody to wake for a notifier not made"
        );
        let gate = Gate::default();
        gate.open();
        let (_server_bus, _given) = server(&bus, gate);
        let (second, _wakes) = super::tests::inbox(Availability::Available);
        assert!(
            Server::open(
                &identity(),
                second.clone(),
                Bus::Address(bus.address().into()),
                true
            )
            .is_ok()
        );
        assert_eq!(second.availability(), Availability::Available);
    }
}
