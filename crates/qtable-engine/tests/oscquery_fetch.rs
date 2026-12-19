//! `oscquery::fetch` against a stub server on 127.0.0.1 port 0 that serves the fixture trees and
//! breaks the protocol on request. No real receiver is involved and nothing sends OSC.

#[path = "support/oscquery_stub.rs"]
mod stub;

use std::fs;
use std::net::TcpListener;
use std::path::Path;
use std::time::{Duration, Instant};

use qtable_engine::oscquery::json::{self, Json, JsonErrorKind};
use qtable_engine::oscquery::{
    FetchError, HostInfo, HttpError, Limits, SourceError, SourceTree, TreeErrorKind, fetch,
};
use stub::{Reply, Stub};

fn fixture(name: &str) -> (String, String) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/oscquery")
        .join(format!("{name}.json"));
    let case = json::parse(&fs::read_to_string(path).unwrap(), 64).unwrap();
    (
        case.get("tree").unwrap().to_json_string(),
        case.get("host_info").unwrap().to_json_string(),
    )
}

/// The same value with every object's members sorted by key.
fn canonical(value: &Json) -> Json {
    match value {
        Json::Array(items) => Json::Array(items.iter().map(canonical).collect()),
        Json::Object(members) => {
            let mut sorted: Vec<_> = members
                .iter()
                .map(|(k, v)| (k.clone(), canonical(v)))
                .collect();
            sorted.sort_by(|a, b| a.0.cmp(&b.0));
            Json::Object(sorted)
        }
        other => other.clone(),
    }
}

fn limits() -> Limits {
    Limits::default()
}

fn expect_err(url: &str, limits: &Limits) -> FetchError {
    fetch(url, limits).expect_err("the fetch should fail")
}

#[test]
fn fetches_every_fixture_tree_and_host_info() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/oscquery");
    let mut served = 0;
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "json") || path.ends_with("spec-examples.json") {
            continue;
        }
        let name = path.file_stem().unwrap().to_str().unwrap().to_string();
        let (tree, host_info) = fixture(&name);
        let stub = Stub::start();
        stub.serve_server(&tree, &host_info);

        let got = fetch(&stub.url(), &limits()).unwrap_or_else(|e| panic!("{name}: {e}"));

        assert_eq!(got.tree, SourceTree::parse(&tree, 64).unwrap(), "{name}");
        assert_eq!(
            canonical(&got.tree.to_json()),
            canonical(&json::parse(&tree, 64).unwrap()),
            "{name}: what came over the wire is what the server sent, attribute for attribute"
        );
        assert_eq!(
            got.tree_text, tree,
            "{name}: the reply text is kept as received"
        );
        assert_eq!(
            got.host_info.unwrap(),
            HostInfo::parse(&host_info, 64).unwrap(),
            "{name}"
        );
        assert_eq!(got.server, stub.addr, "{name}");
        assert_eq!(got.url.port, stub.addr.port());
        served += 1;
    }
    assert_eq!(served, 22);
}

#[test]
fn asks_for_the_tree_then_host_info_with_an_ordinary_get() {
    let (tree, host_info) = fixture("spec-tree");
    let stub = Stub::start();
    stub.serve_server(&tree, &host_info);
    fetch(&stub.url(), &limits()).unwrap();

    assert_eq!(
        stub.request_lines(),
        ["GET / HTTP/1.1", "GET /?HOST_INFO HTTP/1.1"]
    );
    let first = &stub.seen()[0];
    assert_eq!(first.header("Host"), Some(stub.addr.to_string().as_str()));
    assert_eq!(first.header("Connection"), Some("close"));
    assert_eq!(first.header("Accept"), Some("application/json"));
}

#[test]
fn a_path_selects_a_subtree_but_host_info_stays_at_the_root() {
    let (_, host_info) = fixture("spec-container");
    let subtree = r#"{"FULL_PATH":"/baz","CONTENTS":{"qux":{"FULL_PATH":"/baz/qux","TYPE":"s"}}}"#;
    let stub = Stub::start();
    stub.reply("/baz", Reply::Json(subtree.into()))
        .reply("/?HOST_INFO", Reply::Json(host_info));

    let got = fetch(&stub.url_at("/baz"), &limits()).unwrap();

    assert_eq!(
        stub.request_lines(),
        ["GET /baz HTTP/1.1", "GET /?HOST_INFO HTTP/1.1"]
    );
    let paths: Vec<_> = got
        .tree
        .root
        .walk()
        .map(|n| n.full_path().unwrap())
        .collect();
    assert_eq!(
        paths,
        ["/baz", "/baz/qux"],
        "subtree nodes keep their absolute addresses"
    );
}

#[test]
fn reads_a_chunked_reply_and_one_that_ends_at_close() {
    let (tree, host_info) = fixture("spec-tree");
    let stub = Stub::start();
    stub.reply("/", Reply::Chunked(tree.clone(), 7))
        .reply("/?HOST_INFO", Reply::UntilClose(host_info.clone()));

    let got = fetch(&stub.url(), &limits()).unwrap();

    assert_eq!(got.tree_text, tree);
    assert_eq!(
        got.host_info.unwrap(),
        HostInfo::parse(&host_info, 64).unwrap()
    );
}

#[test]
fn keeps_integers_wider_than_f64_and_i64() {
    let tree = r#"{"FULL_PATH":"/t","TYPE":"h","VALUE":[9007199254740993],"RANGE":[{"MAX":18446744073709551615}]}"#;
    let stub = Stub::start();
    stub.serve_server(tree, "{}");

    let got = fetch(&stub.url(), &limits()).unwrap();

    let value = got.tree.root.value().unwrap().as_array().unwrap()[0].clone();
    assert_eq!(
        value.as_i64(),
        Some(9_007_199_254_740_993),
        "2^53 + 1 survives"
    );
    assert_eq!(
        value.as_f64(),
        Some(9_007_199_254_740_992.0),
        "an f64 would have rounded it"
    );
    let max = got.tree.root.range().unwrap().as_array().unwrap()[0]
        .get("MAX")
        .unwrap()
        .clone();
    assert_eq!(max.as_u64(), Some(u64::MAX));
}

#[test]
fn an_empty_host_info_is_valid_but_a_missing_one_is_not_an_empty_one() {
    let stub = Stub::start();
    stub.reply("/", Reply::Json("{}".into()))
        .reply("/?HOST_INFO", Reply::Json("{}".into()));
    assert!(
        fetch(&stub.url(), &limits())
            .unwrap()
            .host_info
            .unwrap()
            .attributes()
            .is_empty()
    );

    let missing = Stub::start();
    missing.reply("/", Reply::Json("{}".into())); // HOST_INFO gets a 404
    let got = fetch(&missing.url(), &limits()).expect("the tree is still readable");
    match got.host_info {
        Err(FetchError::Http {
            request: "HOST_INFO",
            error: HttpError::Status(404, _),
        }) => {}
        other => panic!("{other:?}"),
    }
    assert_eq!(got.tree.root.walk().count(), 1);

    let wrong = Stub::start();
    wrong
        .reply("/", Reply::Json("{}".into()))
        .reply("/?HOST_INFO", Reply::Json("[]".into()));
    match fetch(&wrong.url(), &limits()).unwrap().host_info {
        Err(FetchError::Reply {
            request: "HOST_INFO",
            error: SourceError::Tree(e),
        }) => {
            assert_eq!(e.kind, TreeErrorKind::NotAnObject("the HOST_INFO reply"));
        }
        other => panic!("{other:?}"),
    }

    let garbled = Stub::start();
    garbled.reply("/", Reply::Json("{}".into())).reply(
        "/?HOST_INFO",
        Reply::Json(r#"{"NAME":"a","NAME":"b"}"#.into()),
    );
    match fetch(&garbled.url(), &limits()).unwrap().host_info {
        Err(FetchError::Reply {
            error: SourceError::Json(e),
            ..
        }) => {
            assert_eq!(e.kind, JsonErrorKind::DuplicateKey("NAME".into()));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn refuses_trees_that_are_not_json_with_the_reason() {
    let cases: [(&str, &str, JsonErrorKind); 5] = [
        (
            "trailing comma",
            r#"{"CONTENTS":{"a":{},}}"#,
            JsonErrorKind::TrailingComma,
        ),
        (
            "duplicate key",
            r#"{"FULL_PATH":"/","FULL_PATH":"/"}"#,
            JsonErrorKind::DuplicateKey("FULL_PATH".into()),
        ),
        (
            "not JSON",
            "<html>hello</html>",
            JsonErrorKind::Unexpected('<'),
        ),
        (
            "cut short",
            r#"{"FULL_PATH":"/","CONTENTS":{"#,
            JsonErrorKind::UnexpectedEnd,
        ),
        ("empty", "", JsonErrorKind::Empty),
    ];
    for (name, body, kind) in cases {
        let stub = Stub::start();
        stub.serve_server(body, "{}");
        match expect_err(&stub.url(), &limits()) {
            FetchError::Reply {
                request: "the tree",
                error: SourceError::Json(e),
            } => {
                assert_eq!(e.kind, kind, "{name}");
            }
            other => panic!("{name}: {other}"),
        }
    }
}

#[test]
fn refuses_json_that_is_not_a_tree() {
    for body in [
        "[]",
        "3",
        "null",
        r#"{"CONTENTS":[]}"#,
        r#"{"OVERLOADS":{}}"#,
    ] {
        let stub = Stub::start();
        stub.serve_server(body, "{}");
        assert!(
            matches!(
                expect_err(&stub.url(), &limits()),
                FetchError::Reply {
                    request: "the tree",
                    error: SourceError::Tree(_)
                }
            ),
            "{body}"
        );
    }
}

#[test]
fn bounds_the_depth_of_the_tree() {
    let nested = |levels: usize| {
        let mut text = String::from(r#"{"FULL_PATH":"/""#);
        for _ in 0..levels {
            text.push_str(r#","CONTENTS":{"n":{"FULL_PATH":"/n""#);
        }
        text.push_str(&"}}".repeat(levels));
        text.push('}');
        text
    };
    let small = Limits {
        max_depth: 9,
        ..limits()
    };
    let stub = Stub::start();
    stub.serve_server(&nested(4), "{}"); // 1 + 2 * 4 = 9 levels
    assert_eq!(
        fetch(&stub.url(), &small).unwrap().tree.root.walk().count(),
        5
    );

    let deeper = Stub::start();
    deeper.serve_server(&nested(5), "{}");
    match expect_err(&deeper.url(), &small) {
        FetchError::Reply {
            error: SourceError::Json(e),
            ..
        } => {
            assert_eq!(e.kind, JsonErrorKind::TooDeep(9));
        }
        other => panic!("{other}"),
    }
    // A hostile depth does not overflow the stack under the default limit either.
    let bomb = Stub::start();
    bomb.serve_server(&"[".repeat(200_000), "{}");
    assert!(matches!(
        expect_err(&bomb.url(), &limits()),
        FetchError::Reply { error: SourceError::Json(e), .. } if e.kind == JsonErrorKind::TooDeep(64)
    ));
}

#[test]
fn bounds_the_size_of_the_reply() {
    let small = Limits {
        max_body: 1000,
        ..limits()
    };
    let fits = format!(r#"{{"DESCRIPTION":"{}"}}"#, "x".repeat(900));
    let stub = Stub::start();
    stub.serve_server(&fits, "{}");
    assert!(fetch(&stub.url(), &small).is_ok());

    let big = format!(r#"{{"DESCRIPTION":"{}"}}"#, "x".repeat(2000));
    for reply in [
        Reply::Json(big.clone()),
        Reply::Chunked(big.clone(), 300),
        Reply::UntilClose(big.clone()),
    ] {
        let stub = Stub::start();
        stub.reply("/", reply);
        assert!(
            matches!(
                expect_err(&stub.url(), &small),
                FetchError::Http {
                    request: "the tree",
                    error: HttpError::TooLarge(1000)
                }
            ),
            "a body past the limit is refused however it is framed"
        );
    }
    // HOST_INFO has the same bound, and its failure leaves the tree alone.
    let host = Stub::start();
    host.reply("/", Reply::Json("{}".into()))
        .reply("/?HOST_INFO", Reply::Json(big));
    assert!(matches!(
        fetch(&host.url(), &small).unwrap().host_info,
        Err(FetchError::Http {
            error: HttpError::TooLarge(1000),
            ..
        })
    ));
}

// A bopOS set with an EQ answered 2,457,231 bytes on 2026-12-17, which the old 2 MiB default
// refused. The default takes a reply that size and still refuses one past 8 MiB.
#[test]
fn the_default_limit_takes_a_receiver_tree_of_a_few_megabytes_and_refuses_one_past_8_mib() {
    assert_eq!(Limits::default().max_body, 8 * 1024 * 1024);
    let sized = |bytes: usize| {
        let frame = r#"{"DESCRIPTION":""}"#.len();
        format!(r#"{{"DESCRIPTION":"{}"}}"#, "x".repeat(bytes - frame))
    };
    let tree = sized(2_457_231);
    assert_eq!(tree.len(), 2_457_231);
    let stub = Stub::start();
    stub.serve_server(&tree, "{}");
    assert!(
        fetch(&stub.url(), &limits()).is_ok(),
        "the tree that was 17% over the old limit imports"
    );

    let stub = Stub::start();
    stub.serve_server(&sized(8 * 1024 * 1024 + 1), "{}");
    assert!(matches!(
        expect_err(&stub.url(), &limits()),
        FetchError::Http {
            request: "the tree",
            error: HttpError::TooLarge(n)
        } if n == 8 * 1024 * 1024
    ));
}

#[test]
fn refuses_a_status_that_is_not_200() {
    for (code, reason) in [
        (404, "Not Found"),
        (500, "Internal Server Error"),
        (301, "Moved Permanently"),
    ] {
        let stub = Stub::start();
        stub.reply("/", Reply::Status(code, reason));
        match expect_err(&stub.url(), &limits()) {
            FetchError::Http {
                request: "the tree",
                error: HttpError::Status(got, why),
            } => {
                assert_eq!((got, why.as_str()), (code, reason));
            }
            other => panic!("{other}"),
        }
    }
    // No request for HOST_INFO follows a failed tree request.
    let stub = Stub::start();
    stub.reply("/", Reply::Status(404, "Not Found"));
    let _ = fetch(&stub.url(), &limits());
    assert_eq!(stub.request_lines(), ["GET / HTTP/1.1"]);
}

#[test]
fn refuses_malformed_http() {
    let malformed: [(&str, &[u8]); 5] = [
        ("not HTTP", b"OSC? no thanks\r\n\r\n"),
        ("no status", b"\r\n\r\n"),
        ("headerless colon", b"HTTP/1.1 200 OK\r\nBroken\r\n\r\n{}"),
        ("chunk size", b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nxyz\r\n"),
        ("both framings", b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Length: 2\r\n\r\n2\r\n{}\r\n0\r\n\r\n"),
    ];
    for (name, bytes) in malformed {
        let stub = Stub::start();
        stub.reply("/", Reply::Raw(bytes.to_vec()));
        assert!(
            matches!(
                expect_err(&stub.url(), &limits()),
                FetchError::Http {
                    error: HttpError::Malformed(_),
                    ..
                }
            ),
            "{name}"
        );
    }
}

#[test]
fn refuses_a_reply_that_stops_short_or_is_not_text() {
    let stub = Stub::start();
    stub.reply(
        "/",
        Reply::Raw(b"HTTP/1.1 200 OK\r\nContent-Length: 50\r\n\r\n{\"FULL".to_vec()),
    );
    assert!(matches!(
        expect_err(&stub.url(), &limits()),
        FetchError::Http {
            error: HttpError::Truncated,
            ..
        }
    ));

    let closed = Stub::start();
    closed.reply("/", Reply::Raw(Vec::new()));
    assert!(matches!(
        expect_err(&closed.url(), &limits()),
        FetchError::Http {
            error: HttpError::Malformed(_),
            ..
        }
    ));

    let binary = Stub::start();
    binary.reply(
        "/",
        Reply::Raw(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\n{\xff}".to_vec()),
    );
    assert!(matches!(
        expect_err(&binary.url(), &limits()),
        FetchError::Http {
            error: HttpError::NotUtf8,
            ..
        }
    ));
}

#[test]
fn gives_up_on_a_server_that_goes_quiet() {
    let quick = Limits {
        timeout: Duration::from_millis(300),
        ..limits()
    };
    for reply in [
        Reply::Silent(Duration::from_secs(5)),
        Reply::Stall(r#"{"FULL_PATH":"/""#.into(), Duration::from_secs(5)),
    ] {
        let stub = Stub::start();
        stub.reply("/", reply);
        let started = Instant::now();
        let error = expect_err(&stub.url(), &quick);
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "gave up in {:?}",
            started.elapsed()
        );
        assert!(
            matches!(
                error,
                FetchError::Http {
                    error: HttpError::TimedOut(_),
                    ..
                }
            ),
            "{error}"
        );
    }
}

#[test]
fn says_when_nothing_is_listening() {
    // Bind to learn a free port, then close it. Another test's stub can be handed that port in
    // the moment between (ephemeral ports are random on Linux), so ask again if anything answered.
    for _ in 0..20 {
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let error = match fetch(&format!("http://127.0.0.1:{port}/"), &limits()) {
            Err(error) => error,
            Ok(_) => continue,
        };
        if !matches!(
            error,
            FetchError::Http {
                error: HttpError::Connect(..),
                ..
            }
        ) {
            continue;
        }
        assert!(
            error.to_string().contains(&format!("127.0.0.1:{port}")),
            "{error}"
        );
        return;
    }
    panic!("no free port refused a connection in 20 tries");
}

#[test]
fn refuses_urls_before_connecting() {
    for url in [
        "https://127.0.0.1/",
        "127.0.0.1:9000",
        "http://127.0.0.1:0/",
        "http://h/?HOST_INFO",
    ] {
        assert!(
            matches!(expect_err(url, &limits()), FetchError::Url(_)),
            "{url}"
        );
    }
}

#[test]
fn the_error_text_names_the_request_and_the_cause() {
    let stub = Stub::start();
    stub.serve_server(r#"{"a":1,}"#, "{}");
    assert_eq!(
        expect_err(&stub.url(), &limits()).to_string(),
        "the tree: not valid JSON: a trailing comma is not JSON at line 1, column 8"
    );
    let none = Stub::start();
    assert_eq!(
        expect_err(&none.url(), &limits()).to_string(),
        "the tree: the server answered HTTP 404 Not Found"
    );
}

#[test]
fn a_server_that_drips_is_cut_off_by_the_whole_exchange_deadline() {
    // 40 bytes, one every 50 ms: two seconds in all, though no single wait is long.
    let body = format!(r#"{{"DESCRIPTION":"{}"}}"#, "x".repeat(21));
    let stub = Stub::start();
    stub.reply("/", Reply::Drip(body, Duration::from_millis(50)));
    let quick = Limits {
        timeout: Duration::from_millis(400),
        ..limits()
    };
    let started = Instant::now();
    let error = expect_err(&stub.url(), &quick);
    assert!(
        matches!(
            error,
            FetchError::Http {
                error: HttpError::TimedOut(_),
                ..
            }
        ),
        "{error}"
    );
    assert!(
        started.elapsed() < Duration::from_millis(1500),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn skips_an_interim_reply_and_a_byte_order_mark() {
    let (tree, host_info) = fixture("spec-tree");
    let stub = Stub::start();
    stub.reply("/", Reply::Interim(tree.clone()))
        .reply("/?HOST_INFO", Reply::Interim(host_info.clone()));

    let got = fetch(&stub.url(), &limits()).unwrap();

    assert_eq!(got.tree, SourceTree::parse(&tree, 64).unwrap());
    assert!(
        got.tree_text.starts_with('\u{feff}'),
        "the text is kept as received"
    );
    assert_eq!(
        got.host_info.unwrap(),
        HostInfo::parse(&host_info, 64).unwrap()
    );
}

#[test]
fn extreme_limits_do_not_panic() {
    let huge = Limits {
        max_body: usize::MAX,
        max_head: usize::MAX,
        max_depth: usize::MAX,
        timeout: Duration::MAX,
    };
    let (tree, host_info) = fixture("spec-tree");
    let stub = Stub::start();
    stub.reply("/", Reply::UntilClose(tree))
        .reply("/?HOST_INFO", Reply::Chunked(host_info, 5));
    let got = fetch(&stub.url(), &huge).unwrap();
    assert!(got.host_info.is_ok());

    // A depth limit of "everything" is still bounded.
    let bomb = Stub::start();
    bomb.serve_server(&"[".repeat(100_000), "{}");
    assert!(matches!(
        expect_err(&bomb.url(), &huge),
        FetchError::Reply {
            error: SourceError::Json(e),
            ..
        } if e.kind == JsonErrorKind::TooDeep(json::MAX_DEPTH)
    ));
}

#[test]
fn reaches_a_server_through_a_host_name() {
    // `localhost` may resolve to ::1 first; the stub listens on 127.0.0.1 only, so this reaches
    // it only if the next address is tried after the first is refused.
    let (tree, host_info) = fixture("spec-tree");
    let stub = Stub::start();
    stub.serve_server(&tree, &host_info);
    let url = format!("http://localhost:{}/", stub.addr.port());
    let got = fetch(&url, &limits()).unwrap();
    assert_eq!(got.server, stub.addr);
}

#[test]
fn name_lookup_counts_against_the_time_limit() {
    // A name that cannot resolve at once must not outlive a short limit by much. (Resolution can
    // fail fast on a machine without a network, so only the ceiling is asserted.)
    let quick = Limits {
        timeout: Duration::from_millis(500),
        ..limits()
    };
    let started = Instant::now();
    let error = fetch("http://qtable-no-such-host.invalid/", &quick).unwrap_err();
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
    assert!(matches!(error, FetchError::Http { .. }), "{error}");
}
