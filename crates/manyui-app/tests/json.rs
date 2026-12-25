//! `manyui-app/1` with a small engine: what a browser host sends and gets.
#![cfg(feature = "json")]

use manyui_app::{
    json, ApiPath, AppIntent, Effect, Engine, Method, NavEntry, Request, RequestId, Response,
    Route, StreamEvent, Subscription, SubscriptionId, View,
};
use manyui_core::{Document, EntryIntent, TextEdit, Widget};
use serde_json::{json, Value};

/// Lists node names from `GET /api/v1/nodes`, a JSON array of strings.
#[derive(Default)]
struct Nodes {
    view: Option<View>,
    edits: Vec<EntryIntent>,
}

fn route(text: &str) -> Route {
    Route::new(text).unwrap()
}

impl Nodes {
    fn show(&mut self, names: &[String]) {
        let children = names
            .iter()
            .enumerate()
            .map(|(index, name)| Widget::Text {
                id: format!("n{index}"),
                text: name.clone(),
            })
            .collect();
        let document = Document::new(
            "nodes".into(),
            "Nodes".into(),
            Widget::Group {
                id: "list".into(),
                label: "Nodes".into(),
                children,
            },
        )
        .unwrap();
        let navigation = vec![
            NavEntry {
                route: route("nodes"),
                label: "Nodes".into(),
                current: true,
            },
            NavEntry {
                route: route("events"),
                label: "Events".into(),
                current: false,
            },
        ];
        self.view = Some(
            View::new(route("nodes"), document, navigation)
                .unwrap()
                .with_stale_after(30_000),
        );
    }
}

impl Engine for Nodes {
    fn open(&mut self, _route: &Route) -> Vec<Effect> {
        vec![
            Effect::Request(Request {
                id: RequestId(1),
                method: Method::Get,
                path: ApiPath::new("/api/v1/nodes").unwrap(),
                query: vec![("limit".into(), "50".into())],
                body: None,
            }),
            Effect::Subscribe(Subscription::Stream {
                id: SubscriptionId(2),
                path: ApiPath::new("/api/v1/watch").unwrap(),
                query: Vec::new(),
                events: vec!["watch".into(), "error".into()],
                resume: Some("12".into()),
                resume_query: Some("since".into()),
            }),
        ]
    }

    fn on_response(&mut self, response: Response) -> Vec<Effect> {
        if response.status == 401 {
            return vec![Effect::SignIn];
        }
        let names: Vec<String> = serde_json::from_str(&response.body).unwrap_or_default();
        self.show(&names);
        vec![Effect::Redraw]
    }

    fn on_event(&mut self, event: StreamEvent) -> Vec<Effect> {
        self.show(&[event.data]);
        vec![
            Effect::ResumeAt {
                subscription: event.subscription,
                resume: "13".into(),
            },
            Effect::Redraw,
        ]
    }

    fn on_intent(&mut self, intent: AppIntent) -> Vec<Effect> {
        match intent {
            AppIntent::Navigate(route) => vec![Effect::Navigate(route)],
            AppIntent::Entry(entry) => {
                self.edits.push(entry);
                vec![Effect::Redraw]
            }
            _ => Vec::new(),
        }
    }

    fn view(&self) -> Option<&View> {
        self.view.as_ref()
    }
}

fn call(engine: &mut Nodes, request: &Value) -> Value {
    serde_json::from_str(&json::call(engine, &request.to_string())).unwrap()
}

#[test]
fn a_host_opens_a_route_performs_requests_and_draws_the_view() {
    let mut engine = Nodes::default();
    let opened = call(&mut engine, &json!({"call": "open", "route": "nodes"}));
    assert_eq!(
        opened,
        json!({
            "version": "manyui-app/1",
            "ok": true,
            "effects": [
                {"type": "request", "id": 1, "method": "GET", "path": "/api/v1/nodes",
                 "query": [["limit", "50"]], "body": null},
                {"type": "subscribe", "kind": "stream", "id": 2, "path": "/api/v1/watch",
                 "query": [], "events": ["watch", "error"], "resume": "12", "resumeQuery": "since"},
            ],
        })
    );
    let answered = call(
        &mut engine,
        &json!({"call": "response", "request": 1, "status": 200, "body": "[\"n1\",\"n2\"]"}),
    );
    assert_eq!(answered["effects"], json!([{"type": "redraw"}]));
    let view = &answered["view"];
    assert_eq!(view["route"], "nodes");
    assert_eq!(view["staleAfterMs"], 30_000);
    assert_eq!(
        view["navigation"],
        json!([
            {"route": "nodes", "label": "Nodes", "current": true},
            {"route": "events", "label": "Events", "current": false},
        ])
    );
    assert_eq!(view["document"]["version"], "manyui-document/1");
    // The document crosses as manyui-document/1, readable back.
    let document = manyui_json::decode(&view["document"].to_string()).unwrap();
    assert_eq!(document.screen_id(), "nodes");
    let streamed = call(
        &mut engine,
        &json!({"call": "event", "subscription": 2, "event": "watch", "data": "n3"}),
    );
    assert_eq!(streamed["ok"], true);
    assert_eq!(
        streamed["effects"],
        json!([{"type": "resumeAt", "subscription": 2, "resume": "13"}, {"type": "redraw"}])
    );
    assert!(streamed["view"].is_object());
    let again = call(&mut engine, &json!({"call": "view"}));
    assert_eq!(again["view"], streamed["view"]);
}

#[test]
fn an_entry_edit_reaches_the_engine() {
    // The engine is the host of its entries (MUI-048): a filter typed in
    // a console reaches it, never the page.
    let mut engine = Nodes::default();
    let edited = call(
        &mut engine,
        &json!({"call": "intent", "intent": {
            "type": "entry", "version": "manyui-intent/1", "screen_id": "nodes",
            "revision": 3, "widget": "filter", "edit": {"insert": "n1"},
        }}),
    );
    assert_eq!(edited["ok"], json!(true));
    assert_eq!(edited["effects"], json!([{"type": "redraw"}]));
    assert_eq!(
        engine.edits,
        vec![EntryIntent {
            screen_id: "nodes".into(),
            revision: Some(3),
            widget: "filter".into(),
            edit: TextEdit::Insert("n1".into()),
        }]
    );
    // An edit the protocol refuses never reaches it.
    let refused = call(
        &mut engine,
        &json!({"call": "intent", "intent": {
            "type": "entry", "version": "manyui-intent/1", "screen_id": "nodes",
            "widget": "filter", "edit": "paste",
        }}),
    );
    assert_eq!(refused["ok"], json!(false));
    assert_eq!(engine.edits.len(), 1);
}

#[test]
fn sign_in_navigation_and_refusals() {
    let mut engine = Nodes::default();
    let denied = call(
        &mut engine,
        &json!({"call": "response", "request": 1, "status": 401, "body": ""}),
    );
    assert_eq!(denied["effects"], json!([{"type": "signIn"}]));
    assert!(denied.get("view").is_none());
    let navigated = call(
        &mut engine,
        &json!({"call": "intent", "intent": {"type": "navigate", "route": "events"}}),
    );
    assert_eq!(
        navigated["effects"],
        json!([{"type": "navigate", "route": "events"}])
    );
    let refusals = [
        ("not json", "json"),
        ("[]", "json"),
        ("{\"call\":\"teleport\"}", "call"),
        ("{\"call\":\"open\"}", "shape"),
        ("{\"call\":\"open\",\"route\":\"a\\u001b\"}", "route"),
        (
            "{\"call\":\"response\",\"request\":1,\"status\":70000,\"body\":\"\"}",
            "shape",
        ),
        (
            "{\"call\":\"intent\",\"intent\":{\"type\":\"navigate\",\"route\":\"\"}}",
            "route",
        ),
    ];
    for (request, code) in refusals {
        let answer: Value = serde_json::from_str(&json::call(&mut engine, request)).unwrap();
        assert_eq!(
            answer,
            json!({"version": "manyui-app/1", "ok": false, "error": {"code": code}}),
            "{request}"
        );
    }
    let bad_intent: Value = serde_json::from_str(&json::call(
        &mut engine,
        "{\"call\":\"intent\",\"intent\":{\"type\":\"select\"}}",
    ))
    .unwrap();
    assert_eq!(bad_intent["ok"], false);
}
