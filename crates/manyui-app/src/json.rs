//! `manyui-app/1`: the JSON a browser host and a WebAssembly engine
//! exchange (MUI-038, MUI-039).
//!
//! The host sends one call at a time to [`call`]:
//! - `{"call": "open", "route": "nodes"}`;
//! - `{"call": "response", "request": 1, "status": 200, "body": "…"}`;
//! - `{"call": "event", "subscription": 2, "event": "watch", "data": "…",
//!   "id": null}`;
//! - `{"call": "intent", "intent": {…}}`, where the intent is
//!   `manyui-intent/1` or `{"type": "navigate", "route": "…"}`;
//! - `{"call": "view"}`, for the view as it is.
//!
//! The answer is `{"version": "manyui-app/1", "ok": true, "effects": […],
//! "view": …}`. `view` is present when the call ends with a view to draw
//! (always for `view`, else when an effect asks to redraw), with the
//! document as `manyui-document/1`. A refused call answers `"ok": false`
//! with a stable error code and changes nothing. Neither side ever puts a
//! credential in this JSON.

use manyui_core::ItemAction;
use serde_json::{json, Map, Value};

use crate::{
    AppIntent, Effect, Engine, Request, RequestId, Response, Route, StreamEvent, Subscription,
    SubscriptionId, View,
};

/// The version every answer carries.
pub const VERSION: &str = "manyui-app/1";

/// The longest call a WebAssembly engine takes, in bytes: a response body
/// is at most this, less its envelope. Hosts cap bodies below it.
pub const MAX_CALL_BYTES: usize = 16 << 20;

fn query(pairs: &[(String, String)]) -> Value {
    Value::Array(
        pairs
            .iter()
            .map(|(name, value)| json!([name, value]))
            .collect(),
    )
}

fn request(request: &Request) -> Value {
    json!({
        "id": request.id.0,
        "method": request.method.as_str(),
        "path": request.path.as_str(),
        "query": query(&request.query),
        "body": request.body,
    })
}

/// One effect as JSON.
pub fn effect(effect: &Effect) -> Value {
    match effect {
        Effect::Request(r) => {
            let mut value = request(r);
            value["type"] = json!("request");
            value
        }
        Effect::Subscribe(Subscription::Poll {
            id,
            request: r,
            period_ms,
        }) => json!({
            "type": "subscribe",
            "kind": "poll",
            "id": id.0,
            "request": request(r),
            "periodMs": period_ms,
        }),
        Effect::Subscribe(Subscription::Stream {
            id,
            path,
            query: q,
            events,
            resume,
            resume_query,
        }) => json!({
            "type": "subscribe",
            "kind": "stream",
            "id": id.0,
            "path": path.as_str(),
            "query": query(q),
            "events": events,
            "resume": resume,
            "resumeQuery": resume_query,
        }),
        Effect::ResumeAt {
            subscription,
            resume,
        } => json!({"type": "resumeAt", "subscription": subscription.0, "resume": resume}),
        Effect::Unsubscribe(id) => json!({"type": "unsubscribe", "id": id.0}),
        Effect::Redraw => json!({"type": "redraw"}),
        Effect::Navigate(route) => json!({"type": "navigate", "route": route.as_str()}),
        Effect::Replace(route) => json!({"type": "replace", "route": route.as_str()}),
        Effect::SignIn => json!({"type": "signIn"}),
        Effect::HandOff { path, label } => {
            json!({"type": "handOff", "path": path.as_str(), "label": label})
        }
    }
}

/// A view as JSON, its document as `manyui-document/1`.
///
/// # Errors
///
/// The `manyui-json` error code when the document cannot be encoded, such
/// as one holding an on-screen-only slot (MUI-018).
pub fn view(view: &View) -> Result<Value, &'static str> {
    let document = manyui_json::encode(view.document()).map_err(|e| e.code())?;
    let document: Value = serde_json::from_str(&document).map_err(|_| "document")?;
    let navigation: Vec<Value> = view
        .navigation()
        .iter()
        .map(|entry| {
            json!({
                "route": entry.route.as_str(),
                "label": entry.label,
                "current": entry.current,
            })
        })
        .collect();
    Ok(json!({
        "route": view.route().as_str(),
        "navigation": navigation,
        "staleAfterMs": view.stale_after_ms(),
        "document": document,
    }))
}

fn refused(code: &str) -> String {
    json!({"version": VERSION, "ok": false, "error": {"code": code}}).to_string()
}

fn text<'a>(call: &'a Map<String, Value>, key: &str) -> Result<&'a str, &'static str> {
    call.get(key).and_then(Value::as_str).ok_or("shape")
}

fn number(call: &Map<String, Value>, key: &str) -> Result<u64, &'static str> {
    call.get(key).and_then(Value::as_u64).ok_or("shape")
}

fn optional_text(call: &Map<String, Value>, key: &str) -> Result<Option<String>, &'static str> {
    match call.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err("shape"),
    }
}

fn intent(value: &Value) -> Result<AppIntent, &'static str> {
    if value.get("type").and_then(Value::as_str) == Some("navigate") {
        let route = value.get("route").and_then(Value::as_str).ok_or("shape")?;
        return Route::new(route)
            .map(AppIntent::Navigate)
            .map_err(|_| "route");
    }
    match manyui_json::decode_event(&value.to_string()) {
        Ok(manyui_json::Event::Choice(select)) => Ok(AppIntent::Choice(select)),
        Ok(manyui_json::Event::Item(item)) if known_action(&item.action) => {
            Ok(AppIntent::Item(item))
        }
        // An action this version does not know (MUI-069 adds some) is
        // refused, never handed to an engine that cannot expect it.
        Ok(manyui_json::Event::Item(_)) => Err("action"),
        // The engine is the host of its entries (MUI-048): it answers each
        // edit with a new revision of the view.
        Ok(manyui_json::Event::Entry(entry)) => Ok(AppIntent::Entry(entry)),
        // Product consoles declare no item command yet (MUI-061, MUI-068):
        // a command is refused, never dropped silently.
        Ok(manyui_json::Event::Command(_)) => Err("command"),
        // So is an event this version does not know: fail closed.
        Ok(_) => Err("event"),
        Err(error) => Err(error.code()),
    }
}

/// Whether this version passes `action` to an engine: the item actions it
/// knows, listed so that one added to the non-exhaustive [`ItemAction`]
/// is refused until it is listed here.
fn known_action(action: &ItemAction) -> bool {
    matches!(
        action,
        ItemAction::Select(_)
            | ItemAction::Activate(_)
            | ItemAction::Toggle(_)
            | ItemAction::Parent(_)
            | ItemAction::Sort { .. }
            | ItemAction::Need { .. }
            | ItemAction::Back
            | ItemAction::Forward
            | ItemAction::Follow
            | ItemAction::Filter(_)
            | ItemAction::Page(_)
    )
}

fn effects_of(
    engine: &mut dyn Engine,
    call: &Map<String, Value>,
) -> Result<Vec<Effect>, &'static str> {
    match text(call, "call")? {
        "open" => {
            let route = Route::new(text(call, "route")?).map_err(|_| "route")?;
            Ok(engine.open(&route))
        }
        "response" => {
            let status = u16::try_from(number(call, "status")?).map_err(|_| "shape")?;
            Ok(engine.on_response(Response {
                request: RequestId(number(call, "request")?),
                status,
                body: text(call, "body")?.to_owned(),
            }))
        }
        "event" => Ok(engine.on_event(StreamEvent {
            subscription: SubscriptionId(number(call, "subscription")?),
            event: optional_text(call, "event")?.unwrap_or_else(|| "message".to_owned()),
            data: text(call, "data")?.to_owned(),
            id: optional_text(call, "id")?,
        })),
        "intent" => {
            let intent = intent(call.get("intent").ok_or("shape")?)?;
            Ok(engine.on_intent(intent))
        }
        "view" => Ok(vec![Effect::Redraw]),
        _ => Err("call"),
    }
}

/// Apply one `manyui-app/1` call to `engine` and answer it.
pub fn call(engine: &mut dyn Engine, request: &str) -> String {
    let Ok(Value::Object(call)) = serde_json::from_str::<Value>(request) else {
        return refused("json");
    };
    let effects = match effects_of(engine, &call) {
        Ok(effects) => effects,
        Err(code) => return refused(code),
    };
    let mut answer = json!({
        "version": VERSION,
        "ok": true,
        "effects": effects.iter().map(effect).collect::<Vec<_>>(),
    });
    if effects.contains(&Effect::Redraw) {
        if let Some(shown) = engine.view() {
            match view(shown) {
                Ok(value) => answer["view"] = value,
                Err(code) => return refused(code),
            }
        }
    }
    answer.to_string()
}
