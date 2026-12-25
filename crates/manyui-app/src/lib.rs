//! Ports, routes and views of a product console engine (MUI-038 to MUI-041).
//!
//! A console engine, owned by a product, turns the product's public API
//! responses into public documents and the caller's intents into API
//! requests. It is sans-IO: it opens no connection, reads no clock or file
//! and holds no credential. It answers each call with [`Effect`]s, which
//! the host carries out:
//! - a browser with `fetch` on its own origin and the product's session;
//! - a native host (`gui`, `tui`, `cli`) with the product's token.
//!
//! The same engine therefore runs, unchanged, compiled to WebAssembly in a
//! page and natively in a terminal.
//!
//! This crate holds what every engine and host share:
//! - checked [`Route`]s and [`ApiPath`]s;
//! - [`Request`], [`Response`] and [`Subscription`];
//! - the [`View`] an engine shows;
//! - the [`Engine`] trait;
//! - the route [`History`] that a native host keeps for back (MUI-040);
//! - [`resolve`], which builds a request's URL and keeps it to the product's
//!   API base (MUI-039).
//!
//! It is never a dependency of `manyui-core`, `manyui-cli` or `manyui-tui`.
//! Authentication, authorization and every decision stay with the product.
//! Nothing here executes an intent (MUI-004).

#[cfg(feature = "json")]
pub mod json;
mod path;
mod view;
#[cfg(feature = "json")]
mod wasm;

pub use path::{resolve, ApiPath, PathError};
pub use view::{NavEntry, Route, RouteError, View, ViewError};

use manyui_core::{EntryIntent, ItemIntent, Select};

/// An HTTP method an engine may ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

impl Method {
    /// The method's name on the wire.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
        }
    }
}

/// Names a request, so that its [`Response`] finds the engine's state.
/// The engine chooses it; a host never reuses one it was not given.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RequestId(pub u64);

/// Names a [`Subscription`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SubscriptionId(pub u64);

/// A request to the product's public API, which the host performs with the
/// caller's credentials (MUI-039). It holds no credential, cookie or token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub id: RequestId,
    pub method: Method,
    /// Relative to the product's API base, checked.
    pub path: ApiPath,
    /// Name and value pairs, encoded by the host.
    pub query: Vec<(String, String)>,
    /// A JSON body, for methods that carry one. A precondition such as an
    /// object version goes where the product expects it (for ClusterConsole,
    /// `metadata.resourceVersion` in the body).
    pub body: Option<String>,
}

/// The product's answer to a [`Request`], as received.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub request: RequestId,
    pub status: u16,
    pub body: String,
}

/// What keeps a view current (MUI-041). The host runs it until
/// [`Effect::Unsubscribe`] or another route, and hands each answer to
/// [`Engine::on_response`] or [`Engine::on_event`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Subscription {
    /// Perform `request` every `period_ms` milliseconds, within the
    /// product's rate limits; each answer carries the request's ID.
    Poll {
        id: SubscriptionId,
        request: Request,
        period_ms: u32,
    },
    /// Read an event stream (for example server-sent events) at `path`.
    /// `events` names the event types to read (ClusterConsole: `watch` and
    /// `error`); empty reads unnamed events (`message`).
    ///
    /// After a disconnection the host resumes, never by fetching
    /// everything again, from the latest of:
    /// - `resume`, before any event;
    /// - the last event's own ID ([`StreamEvent::id`]), where the product
    ///   sends one;
    /// - the last [`Effect::ResumeAt`] the engine gave, where the resume
    ///   point is inside the data (ClusterConsole: the event's `revision`).
    ///
    /// The point goes in the query parameter `resume_query` (ClusterConsole:
    /// `since`), or else as the stream's own last event ID.
    Stream {
        id: SubscriptionId,
        path: ApiPath,
        query: Vec<(String, String)>,
        events: Vec<String>,
        resume: Option<String>,
        resume_query: Option<String>,
    },
}

impl Subscription {
    pub fn id(&self) -> SubscriptionId {
        match self {
            Self::Poll { id, .. } | Self::Stream { id, .. } => *id,
        }
    }
}

/// One event of a [`Subscription::Stream`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StreamEvent {
    pub subscription: SubscriptionId,
    /// The event's type: one of the subscription's `events`, or `message`.
    pub event: String,
    pub data: String,
    /// The event's own ID, where the product sends one.
    pub id: Option<String>,
}

/// What an engine asks its host to do. No effect executes an intent: the
/// product's API decides each request.
///
/// More variants may come: match with a wildcard arm.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Perform this request and give the answer to
    /// [`Engine::on_response`].
    Request(Request),
    Subscribe(Subscription),
    Unsubscribe(SubscriptionId),
    /// The view changed: draw [`Engine::view`] again.
    Redraw,
    /// Go to this route, adding it to the history (a link followed).
    Navigate(Route),
    /// Go to this route in place of the current one (filters, sort, page).
    Replace(Route),
    /// The caller is not signed in (a 401): use the product's sign-in path.
    SignIn,
    /// Hand this over to the product's web interface, for a ceremony with
    /// no equivalent here, such as a passkey approval (MUI-042): a browser
    /// opens it, a terminal shows the link (and a QR code where it can).
    /// `path` is checked like a request's, against the web interface's base.
    HandOff {
        path: ApiPath,
        label: String,
    },
    /// After a disconnection, resume this stream from `resume`: the point
    /// the engine read in an event's data (ClusterConsole: its `revision`).
    ResumeAt {
        subscription: SubscriptionId,
        resume: String,
    },
}

/// What the person did, as the adapter reported it, for the engine to turn
/// into requests. The engine checks item intents against the view shown
/// (`Document::check_item_intent`) and entry intents with
/// `Document::check_entry_intent` before anything else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppIntent {
    /// A choice of the shown view's document.
    Choice(Select),
    /// An action on a row or a tile of the shown view's document.
    Item(ItemIntent),
    /// A navigation entry or a link inside the product.
    Navigate(Route),
    /// An edit of a text entry of the shown view's document (MUI-048): the
    /// engine is the host, owns the value and answers each edit with one
    /// new revision of the same screen, even when the value is unchanged.
    Entry(EntryIntent),
}

/// A product's console engine. Every method returns at once, with the
/// effects for the host; none blocks or performs I/O.
pub trait Engine {
    /// Show `route`, a deep link, a reload or a step in the history. The
    /// engine forgets the previous route's subscriptions, and asks for them
    /// to end.
    fn open(&mut self, route: &Route) -> Vec<Effect>;

    /// The answer to a request this engine asked for.
    fn on_response(&mut self, response: Response) -> Vec<Effect>;

    /// An event of a stream this engine subscribed to.
    fn on_event(&mut self, event: StreamEvent) -> Vec<Effect>;

    /// Something the person did on the view shown.
    fn on_intent(&mut self, intent: AppIntent) -> Vec<Effect>;

    /// The view to draw, once the engine has one.
    fn view(&self) -> Option<&View>;
}

/// Routes visited, for back outside a browser (MUI-040), where the page's
/// own history does it. It is kept by the host, never by `manyui-tui` or
/// `manyui-slint`, and gives back a meaning only on routed views.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct History {
    routes: Vec<Route>,
}

/// Routes a [`History`] keeps; the oldest are forgotten first.
pub const HISTORY_ROUTES: usize = 256;

impl History {
    pub fn new() -> Self {
        Self::default()
    }

    /// The route shown.
    pub fn current(&self) -> Option<&Route> {
        self.routes.last()
    }

    /// Follow a link: `route` becomes current, after the one shown.
    pub fn push(&mut self, route: Route) {
        if self.current() == Some(&route) {
            return;
        }
        if self.routes.len() == HISTORY_ROUTES {
            self.routes.remove(0);
        }
        self.routes.push(route);
    }

    /// Change the route shown in place (filters, sort, page).
    pub fn replace(&mut self, route: Route) {
        self.routes.pop();
        self.routes.push(route);
    }

    /// Whether [`History::back`] has somewhere to go.
    pub fn can_go_back(&self) -> bool {
        self.routes.len() > 1
    }

    /// Go back: the route to open, or `None` at the first one.
    pub fn back(&mut self) -> Option<&Route> {
        if !self.can_go_back() {
            return None;
        }
        self.routes.pop();
        self.current()
    }

    /// Apply a navigation effect to the history; other effects change
    /// nothing. Returns the route to open, if any.
    pub fn follow(&mut self, effect: &Effect) -> Option<&Route> {
        match effect {
            Effect::Navigate(route) => self.push(route.clone()),
            Effect::Replace(route) => self.replace(route.clone()),
            _ => return None,
        }
        self.current()
    }
}

#[cfg(test)]
mod tests;
