use super::*;
use manyui_core::{Document, Widget};

fn path(text: &str) -> Result<ApiPath, PathError> {
    ApiPath::new(text)
}

#[test]
fn paths_stay_relative_to_the_api_base() {
    for good in [
        "/",
        "/api/v1/nodes",
        "/api/v1/nodes/n%201",
        "/a/b.c/..d/.e",
        "/api/%C3%A9t%C3%A9",
    ] {
        assert!(path(good).is_ok(), "{good}");
    }
    let refused = [
        ("", PathError::Shape),
        ("api/v1", PathError::Shape),
        ("//evil.example/x", PathError::NotRelative),
        ("/a b", PathError::Character),
        ("/a\\b", PathError::Character),
        ("/a?b=1", PathError::Character),
        ("/a#b", PathError::Character),
        ("/a\u{7}", PathError::Character),
        ("/a\u{85}", PathError::Character),
        ("/api/../admin", PathError::DotSegment),
        ("/api/./x", PathError::DotSegment),
        ("/api/..", PathError::DotSegment),
        ("/api/%2e%2e/admin", PathError::DotSegment),
        ("/api/%2E./admin", PathError::DotSegment),
        ("/api/.%2e", PathError::DotSegment),
        ("/api/%2e", PathError::DotSegment),
        ("/api/a%2fb", PathError::Encoding),
        ("/api/a%2Fb", PathError::Encoding),
        ("/api/a%5cb", PathError::Encoding),
        ("/api/a%00", PathError::Encoding),
        ("/api/a%7F", PathError::Encoding),
        ("/api/a%", PathError::Encoding),
        ("/api/a%g1", PathError::Encoding),
        // Path parameters, which some servers strip before dot segments.
        ("/api/..;x/admin", PathError::Character),
        ("/api/.;/admin", PathError::Character),
        ("/api/a;b", PathError::Character),
        // Double encoding: a server decoding twice would see `..`.
        ("/api/%252e%252e/admin", PathError::Encoding),
        ("/api/a%25", PathError::Encoding),
        // Controls encoded in UTF-8 (C1), and other encoded controls.
        ("/api/a%C2%80", PathError::Encoding),
        ("/api/a%c2%9f", PathError::Encoding),
        ("/api/a%E2%80%AE", PathError::Encoding),
        ("/api/a%FF", PathError::Encoding),
    ];
    for (bad, error) in refused {
        assert_eq!(path(bad), Err(error), "{bad:?}");
    }
    let long = format!("/{}", "a".repeat(path::PATH_BYTES));
    assert_eq!(path(&long), Err(PathError::Shape));
}

#[test]
fn a_url_keeps_the_base_origin_and_prefix() {
    let nodes = path("/api/v1/nodes").unwrap();
    let query = vec![
        ("label".to_owned(), "gpu=yes & fast".to_owned()),
        ("é".to_owned(), "/x".to_owned()),
    ];
    assert_eq!(
        resolve("https://cluster.example.org", &nodes, &[]),
        Ok("https://cluster.example.org/api/v1/nodes".to_owned())
    );
    assert_eq!(
        resolve("https://host:8443/agentconsole/", &nodes, &query),
        Ok(
            "https://host:8443/agentconsole/api/v1/nodes?label=gpu%3Dyes%20%26%20fast&%C3%A9=%2Fx"
                .to_owned()
        )
    );
    for base in [
        "http://localhost:8080",
        "http://127.0.0.1",
        "http://[::1]:3000",
    ] {
        assert!(resolve(base, &nodes, &[]).is_ok(), "{base}");
    }
    for base in [
        "http://localhost.",
        "http://cluster.example.org",
        "http://127.0.0.1.evil.example",
        "ftp://host",
        "https://",
        "https://user@host",
        "https://host/?x",
        "https://host/#x",
        "https://host\\x",
        "cluster.example.org",
    ] {
        assert_eq!(resolve(base, &nodes, &[]), Err(PathError::Base), "{base}");
    }
    let control = vec![("a".to_owned(), "\u{1b}".to_owned())];
    assert_eq!(
        resolve("https://host", &nodes, &control),
        Err(PathError::Character)
    );
}

fn route(text: &str) -> Route {
    Route::new(text).unwrap()
}

#[test]
fn routes_and_labels_are_plain_text() {
    assert!(Route::new("nodes?label=gpu").is_ok());
    assert_eq!(Route::new(""), Err(RouteError::Length));
    assert_eq!(Route::new("nodes\n"), Err(RouteError::Character));
    assert_eq!(Route::new("nodes\u{202E}"), Err(RouteError::Character));
    assert!(Route::new("nodes/n%201?label=a/b&x=..").is_ok());
    for bad in ["nodes x", "a\\b", "a#b"] {
        assert_eq!(Route::new(bad), Err(RouteError::Character), "{bad}");
    }
    for bad in [
        "/evil.example/x",
        "//evil.example/x",
        "../admin",
        "a/./b",
        "a/%2e%2E/b",
        "..%2f",
        "a%2fb",
        "a%5Cb",
        "a%25b",
    ] {
        assert_eq!(Route::new(bad), Err(RouteError::Shape), "{bad}");
    }
    let doc = Document::new(
        "s".into(),
        "Nodes".into(),
        Widget::Group {
            id: "g".into(),
            label: "Nodes".into(),
            children: vec![Widget::Text {
                id: "t".into(),
                text: "none".into(),
            }],
        },
    )
    .unwrap();
    let entry = |label: &str, current: bool| NavEntry {
        route: route("nodes"),
        label: label.into(),
        current,
    };
    assert!(View::new(
        route("nodes"),
        doc.clone(),
        vec![entry("Nodes", true), entry("Events", false)]
    )
    .is_ok());
    assert_eq!(
        View::new(
            route("nodes"),
            doc.clone(),
            vec![entry("Nodes", true), entry("Events", true)]
        ),
        Err(ViewError::Navigation)
    );
    assert_eq!(
        View::new(route("nodes"), doc.clone(), vec![entry(" ", false)]),
        Err(ViewError::Label)
    );
    assert_eq!(
        View::new(route("nodes"), doc, vec![entry("No\u{1b}des", false)]),
        Err(ViewError::Label)
    );
}

#[test]
fn history_goes_back_only_through_routes_visited() {
    let mut history = History::new();
    assert_eq!(history.back(), None);
    assert_eq!(
        history.follow(&Effect::Navigate(route("nodes"))),
        Some(&route("nodes"))
    );
    history.push(route("nodes"));
    assert!(!history.can_go_back(), "the same route twice is one step");
    history.follow(&Effect::Navigate(route("nodes/n1")));
    history.follow(&Effect::Replace(route("nodes/n1?tab=events")));
    assert_eq!(history.follow(&Effect::Redraw), None);
    assert_eq!(history.back(), Some(&route("nodes")));
    assert_eq!(history.back(), None);
    assert_eq!(history.current(), Some(&route("nodes")));
    for index in 0..(HISTORY_ROUTES + 10) {
        history.push(route(&format!("r{index}")));
    }
    let mut steps = 0;
    while history.back().is_some() {
        steps += 1;
    }
    assert_eq!(steps, HISTORY_ROUTES - 1);
}

#[test]
fn methods_have_their_wire_names() {
    let names: Vec<&str> = [
        Method::Get,
        Method::Post,
        Method::Put,
        Method::Patch,
        Method::Delete,
    ]
    .iter()
    .map(|m| m.as_str())
    .collect();
    assert_eq!(names, ["GET", "POST", "PUT", "PATCH", "DELETE"]);
}
