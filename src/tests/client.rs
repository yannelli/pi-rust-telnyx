//! The Telnyx client itself.

use std::time::Duration;

use serde_json::json;
use tokio::net::TcpListener;

use super::support::client;
use super::telnyx::{KEY, MockTelnyx, World, data, fail, ok};
use crate::call::Claims;
use crate::config::{ApiKey, KeySource};
use crate::telnyx::{Conversation, Telnyx};

#[tokio::test]
async fn reads_every_page_of_messages() {
    let world = World {
        first: Some(Box::new(|request| {
            let page: u32 = request.query.get("page[number]")?.parse().ok()?;
            ok(json!({
                "data": [{ "role": "assistant", "text": format!("page {page}"), "sent_at": format!("2026-12-27T10:00:0{page}Z") }],
                "meta": { "total_pages": 2 },
            }))
        })),
        ..World::default()
    };
    let mock = MockTelnyx::start(world).await;
    let messages = mock.client().messages("conv-1").await.unwrap();
    let texts: Vec<&str> = messages.iter().map(|m| m.text.as_str()).collect();
    assert_eq!(texts, ["page 1", "page 2"]);
    assert_eq!(mock.world().requests.len(), 2);
}

#[tokio::test]
async fn a_hangup_on_an_ended_call_is_done() {
    let world = World {
        first: Some(Box::new(|_| fail(422, "Call has already ended"))),
        ..World::default()
    };
    let mock = MockTelnyx::start(world).await;
    mock.client().hang_up("v3:call").await.unwrap();
    assert_eq!(
        mock.world().changes(),
        ["POST /calls/v3:call/actions/hangup"]
    );
}

#[tokio::test]
async fn reports_what_telnyx_says_about_an_error() {
    let bodies = [
        (
            json!({ "errors": [{ "code": "10004", "title": "Missing required parameter", "detail": "Can't be blank: From" }] }),
            "Missing required parameter: Can't be blank: From",
        ),
        (
            json!({ "detail": [{ "loc": ["body", 0, "model"], "msg": "field required" }] }),
            "body.0.model: field required",
        ),
        (json!({ "detail": "Not allowed" }), "Not allowed"),
        (json!("plain words"), "\"plain words\""),
    ];
    for (body, detail) in bodies {
        let world = World {
            first: Some(Box::new(move |_| {
                Some(super::telnyx::Reply {
                    status: 422,
                    body: body.clone(),
                })
            })),
            ..World::default()
        };
        let mock = MockTelnyx::start(world).await;
        let error = mock.client().voices().await.unwrap_err();
        assert_eq!(
            error.to_string(),
            format!("Telnyx 422 on GET /text-to-speech/voices: {detail}")
        );
    }
}

#[tokio::test]
async fn the_key_stays_out_of_errors_and_debug_output() {
    let world = World {
        first: Some(Box::new(|request| {
            let key = request.authorization.clone()?;
            fail(400, &format!("Bad header {key}"))
        })),
        ..World::default()
    };
    let mock = MockTelnyx::start(world).await;
    let telnyx = mock.client();
    let error = telnyx.voices().await.unwrap_err().to_string();
    assert!(error.contains("Bad header Bearer [hidden]"), "{error}");
    assert!(!format!("{telnyx:?}").contains(KEY));

    // A provider's key that Telnyx repeats is hidden too.
    let world = World {
        first: Some(Box::new(|request| {
            fail(422, request.body["token"].as_str()?)
        })),
        ..World::default()
    };
    let mock = MockTelnyx::start(world).await;
    let error = mock.client().store_key("name", "sk-secret").await;
    let error = error.unwrap_err().to_string();
    assert!(!error.contains("sk-secret"), "{error}");
}

#[tokio::test]
async fn a_network_failure_and_a_timeout_can_be_retried() {
    let key = ApiKey::new(KEY, KeySource::File);
    let telnyx = |url: &str| Telnyx::new(client(), &key, url);

    let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", closed.local_addr().unwrap());
    drop(closed);
    let error = telnyx(&url).voices().await.unwrap_err();
    assert!(error.is_transient());
    assert!(
        error
            .to_string()
            .starts_with("Could not reach Telnyx (GET /text-to-speech/voices): "),
        "{error}"
    );

    let silent = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", silent.local_addr().unwrap());
    let telnyx = telnyx(&url).with_timeout(Duration::from_millis(20));
    let error = telnyx.voices().await.unwrap_err();
    assert!(error.is_transient());
    assert!(error.to_string().contains("no answer within"), "{error}");
}

#[tokio::test]
async fn reads_every_page_of_a_list() {
    let world = World {
        first: Some(Box::new(|request| {
            let page: u32 = request.query.get("page[number]")?.parse().ok()?;
            assert_eq!(request.query["page[size]"], "100");
            let item = json!([{ "identifier": format!("key-{page}") }]);
            ok(json!({ "data": item, "meta": { "total_pages": 3 } }))
        })),
        ..World::default()
    };
    let mock = MockTelnyx::start(world).await;
    let keys = mock.client().stored_keys().await.unwrap();
    assert_eq!(keys, ["key-1", "key-2", "key-3"]);
}

#[tokio::test]
async fn a_dial_without_a_call_id_is_an_error() {
    let world = World {
        first: Some(Box::new(|_| data(json!({})))),
        ..World::default()
    };
    let mock = MockTelnyx::start(world).await;
    let error = mock.client().create_assistant(&json!({})).await;
    assert_eq!(
        error.unwrap_err().to_string(),
        "Telnyx created the assistant but returned no id."
    );
}

#[test]
fn a_call_never_takes_the_conversation_of_another_one() {
    let conversation = |id: &str, call_id: Option<&str>| Conversation {
        id: id.into(),
        call_id: call_id.map(str::to_owned),
    };
    let other = || conversation("b", Some("v3:b"));
    let claims = Claims::default();
    assert_eq!(claims.take(vec![other()], "v3:a"), None);
    let own = conversation("a", Some("v3:a"));
    let taken = claims.take(vec![other(), own], "v3:a");
    assert_eq!(taken.as_deref(), Some("a"));

    // A tag that is missing or in another format proves nothing.
    let untagged = || conversation("untagged", None);
    let taken = claims.take(vec![untagged()], "v3:c");
    assert_eq!(taken.as_deref(), Some("untagged"));
    let uuid = conversation("other", Some("5f1c-uuid"));
    let taken = claims.take(vec![uuid], "v3:d");
    assert_eq!(taken.as_deref(), Some("other"));
    // Each conversation goes to one call only.
    assert_eq!(claims.take(vec![untagged()], "v3:e"), None);
}
