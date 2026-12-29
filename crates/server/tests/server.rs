//! Runs the real server on a random port and talks to it like browsers and watches do.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, Request};
use futures_util::{SinkExt, StreamExt};
use hrm_server::automations::run_automations;
use hrm_server::db::{self, Db};
use hrm_server::integrations::run_integrations;
use hrm_server::{AppState, Options, auth, router, run_watch};
use reqwest::{Client, Method, Response, StatusCode};
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{self, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async, connect_async_with_config};
use tower::ServiceExt;

const PASSWORD: &str = "correct horse battery";

struct Server {
    address: SocketAddr,
    state: AppState,
    client: Client,
    cookie: Option<String>,
    _dir: tempfile::TempDir,
}

struct Socket(WebSocketStream<MaybeTlsStream<TcpStream>>);

impl Socket {
    async fn send(&mut self, message: Value) {
        self.0.send(Message::text(message.to_string())).await.unwrap();
    }

    /// Next JSON message, or `None` once the server hangs up.
    async fn next(&mut self) -> Option<Value> {
        loop {
            let message = tokio::time::timeout(Duration::from_secs(5), self.0.next()).await.expect("no answer");
            match message?.ok()? {
                Message::Text(text) if text.contains(r#""type":"alive""#) => {}
                Message::Text(text) => return Some(serde_json::from_str(&text).unwrap()),
                Message::Close(_) => return None,
                _ => {}
            }
        }
    }

    async fn next_of(&mut self, kind: &str) -> Value {
        loop {
            let message = self.next().await.unwrap_or_else(|| panic!("closed before {kind}"));
            if message["type"] == kind {
                return message;
            }
        }
    }
}

impl Server {
    /// A fresh server without an account.
    async fn blank() -> Self {
        Self::blank_with(Options::default()).await
    }

    async fn blank_with(options: Options) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::new(Db::open(&dir.path().join("test.db")).unwrap(), options).await.unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let service = router(state.clone()).into_make_service_with_connect_info::<SocketAddr>();
        tokio::spawn(async move { axum::serve(listener, service).await.unwrap() });
        tokio::spawn(run_automations(state.clone()));
        tokio::spawn(run_integrations(state.clone()));
        tokio::spawn(run_watch(state.clone()));
        Self { address, state, client: Client::new(), cookie: None, _dir: dir }
    }

    /// A server with an account, signed in.
    async fn ready() -> Self {
        Self::ready_with(Options::default()).await
    }

    async fn ready_with(options: Options) -> Self {
        let mut server = Self::blank_with(options).await;
        let token = server.state.setup_token().unwrap();
        let body = json!({ "token": token, "username": "yuki", "password": PASSWORD });
        let response = server.call(Method::POST, "/api/setup", body).await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        server.cookie = Some(session_cookie(&response));
        server
    }

    fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.address)
    }

    async fn call(&self, method: Method, path: &str, body: Value) -> Response {
        let mut request = self.client.request(method, self.url(path));
        if !body.is_null() {
            request = request.json(&body);
        }
        if let Some(cookie) = &self.cookie {
            request = request.header("cookie", cookie);
        }
        request.send().await.unwrap()
    }

    async fn get(&self, path: &str) -> Value {
        self.call(Method::GET, path, Value::Null).await.json().await.unwrap()
    }

    async fn connect(&self, path: &str) -> Socket {
        // Without delay, or quick readings arrive glued together with the same time and count as one.
        Socket(connect_async_with_config(format!("ws://{}{path}", self.address), None, true).await.unwrap().0)
    }

    async fn dashboard(&self, cookie: Option<&str>, origin: Option<String>) -> Result<Socket, StatusCode> {
        let mut request = format!("ws://{}/ws/live", self.address).into_client_request().unwrap();
        if let Some(cookie) = cookie {
            request.headers_mut().insert("cookie", cookie.parse().unwrap());
        }
        if let Some(origin) = origin {
            request.headers_mut().insert("origin", origin.parse().unwrap());
        }
        match connect_async(request).await {
            Ok((socket, _)) => Ok(Socket(socket)),
            Err(tungstenite::Error::Http(response)) => Err(response.status()),
            Err(error) => panic!("{error}"),
        }
    }

    /// Pair a device and return its open connection, ID and token.
    async fn pair(&self) -> (Socket, i64, String) {
        let pairing: Value = self.call(Method::POST, "/api/pairing", Value::Null).await.json().await.unwrap();
        let mut socket = self.connect("/ws/device").await;
        socket.send(json!({ "type": "pair", "code": pairing["code"], "name": "Watch", "kind": "wear_os" })).await;
        let paired = socket.next_of("paired").await;
        (socket, paired["device_id"].as_i64().unwrap(), paired["token"].as_str().unwrap().into())
    }

    async fn create_widget(&self, body: Value) -> Value {
        let response = self.call(Method::POST, "/api/widgets", body).await;
        assert_eq!(response.status(), StatusCode::CREATED);
        response.json().await.unwrap()
    }

    async fn open_widget(&self, widget: &Value) -> Socket {
        let mut socket = self.connect("/ws/widget").await;
        socket.send(json!({ "type": "auth", "token": widget["token"] })).await;
        socket
    }
}

fn session_cookie(response: &Response) -> String {
    let header = response.headers()["set-cookie"].to_str().unwrap();
    assert!(header.contains("HttpOnly") && header.contains("SameSite=Strict"), "{header}");
    header.split(';').next().unwrap().to_owned()
}

#[tokio::test]
async fn setup_needs_the_console_token_and_works_once() {
    let server = Server::blank().await;
    assert_eq!(server.get("/api/status").await["setup_required"], true);

    let body = |token: &str| json!({ "token": token, "username": "yuki", "password": PASSWORD });
    let guess = server.call(Method::POST, "/api/setup", body("guess")).await;
    assert_eq!(guess.status(), StatusCode::FORBIDDEN);

    let token = server.state.setup_token().unwrap();
    assert_eq!(server.call(Method::POST, "/api/setup", body(&token)).await.status(), StatusCode::NO_CONTENT);
    assert_eq!(server.call(Method::POST, "/api/setup", body(&token)).await.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn private_endpoints_refuse_strangers() {
    let mut server = Server::ready().await;
    let endpoints = [
        (Method::GET, "/api/settings"),
        (Method::GET, "/api/devices"),
        (Method::GET, "/api/widgets"),
        (Method::GET, "/api/history"),
        (Method::GET, "/api/export.csv"),
        (Method::POST, "/api/pairing"),
        (Method::DELETE, "/api/history"),
        (Method::DELETE, "/api/devices/1"),
        (Method::POST, "/api/widgets/1/rotate"),
        (Method::POST, "/api/logout"),
        (Method::POST, "/api/sessions/end-others"),
        (Method::GET, "/api/network"),
        (Method::GET, "/api/automations"),
        (Method::DELETE, "/api/automations/1"),
        (Method::GET, "/api/integrations"),
        (Method::DELETE, "/api/integrations/1"),
        (Method::POST, "/api/integrations/1/rotate"),
        (Method::GET, "/api/obs"),
        (Method::GET, "/api/obs/scenes"),
    ];
    let cookie = server.cookie.take();
    for (method, path) in endpoints.clone() {
        let status = server.call(method, path, Value::Null).await.status();
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}");
    }
    server.cookie = Some("hrm_session=0000".into());
    assert_eq!(server.call(Method::GET, "/api/devices", Value::Null).await.status(), StatusCode::UNAUTHORIZED);
    server.cookie = cookie;
    assert_eq!(server.call(Method::GET, "/api/devices", Value::Null).await.status(), StatusCode::OK);
}

#[tokio::test]
async fn login_checks_the_password_and_limits_attempts() {
    let mut server = Server::ready().await;
    server.cookie = None;
    let login = |password: &str| json!({ "username": "yuki", "password": password });

    let good = server.call(Method::POST, "/api/login", login(PASSWORD)).await;
    assert_eq!(good.status(), StatusCode::NO_CONTENT);

    for _ in 0..10 {
        let bad = server.call(Method::POST, "/api/login", login("wrong")).await;
        assert_eq!(bad.status(), StatusCode::UNAUTHORIZED);
    }
    let blocked = server.call(Method::POST, "/api/login", login(PASSWORD)).await;
    assert_eq!(blocked.status(), StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn other_websites_cannot_use_the_session() {
    let server = Server::ready().await;
    let cookie = server.cookie.as_deref();

    let forged = server
        .client
        .delete(server.url("/api/history"))
        .header("cookie", cookie.unwrap())
        .header("origin", "http://127.0.0.1:1")
        .send()
        .await
        .unwrap();
    assert_eq!(forged.status(), StatusCode::FORBIDDEN);

    let ours = Some(format!("http://{}", server.address));
    let evil = Some("https://evil.example".to_owned());
    assert_eq!(server.dashboard(cookie, evil).await.err(), Some(StatusCode::FORBIDDEN));
    assert_eq!(server.dashboard(cookie, None).await.err(), Some(StatusCode::FORBIDDEN));
    assert_eq!(server.dashboard(None, ours.clone()).await.err(), Some(StatusCode::UNAUTHORIZED));
    assert!(server.dashboard(cookie, ours).await.is_ok());
}

#[tokio::test]
async fn signing_out_closes_open_dashboards() {
    let server = Server::ready().await;
    let origin = Some(format!("http://{}", server.address));
    let mut dashboard = server.dashboard(server.cookie.as_deref(), origin).await.unwrap();
    dashboard.next_of("idle").await;

    server.call(Method::POST, "/api/logout", Value::Null).await;
    assert_eq!(dashboard.next_of("error").await["code"], "unauthorized");
    assert!(dashboard.next().await.is_none());
}

#[tokio::test]
async fn changing_the_password_signs_out_other_browsers_only() {
    let mut server = Server::ready().await;
    let login = json!({ "username": "yuki", "password": PASSWORD });
    let other = session_cookie(&server.call(Method::POST, "/api/login", login).await);

    let wrong = json!({ "current": "wrong", "new": "another long one" });
    assert_eq!(server.call(Method::POST, "/api/password", wrong).await.status(), StatusCode::BAD_REQUEST);
    let right = json!({ "current": PASSWORD, "new": "another long one" });
    assert_eq!(server.call(Method::POST, "/api/password", right).await.status(), StatusCode::NO_CONTENT);

    assert_eq!(server.call(Method::GET, "/api/devices", Value::Null).await.status(), StatusCode::OK);
    server.cookie = Some(other);
    assert_eq!(server.call(Method::GET, "/api/devices", Value::Null).await.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_reading_travels_from_the_watch_to_the_widget() {
    let server = Server::ready().await;
    let (mut watch, device_id, _) = server.pair().await;
    let widget = server.create_widget(json!({ "name": "Stream" })).await;
    let mut viewer = server.open_widget(&widget).await;
    assert!(!viewer.next_of("config").await["widget"]["layout"]["elements"].as_array().unwrap().is_empty());
    viewer.next_of("idle").await;

    watch.send(json!({ "type": "hr", "bpm": 0 })).await; // Still looking for a pulse.
    watch.send(json!({ "type": "hr", "bpm": 142 })).await;
    let reading = viewer.next_of("hr").await;
    assert_eq!((&reading["bpm"], &reading["zone"]), (&json!(142), &json!(3)));
    assert_eq!(reading["device_id"], device_id);

    let token = widget["token"].as_str().unwrap();
    let text = server.call(Method::GET, &format!("/w/{token}/bpm.txt"), Value::Null).await;
    assert_eq!(text.text().await.unwrap(), "142");
    assert_eq!(server.get("/api/history").await["max"], 142);

    watch.send(json!({ "type": "idle" })).await;
    viewer.next_of("idle").await;
    assert_eq!(server.get(&format!("/w/{token}/bpm.json")).await["bpm"], Value::Null);
}

#[tokio::test]
async fn history_can_be_resent_without_duplicates() {
    let server = Server::ready().await;
    let (mut phone, ..) = server.pair().await;
    let now = hrm_server::now_ms();
    let samples = json!([
        { "ts": now - 60_000, "bpm": 80 },
        { "ts": now - 30_000, "bpm": 90 },
        { "ts": now + 3_600_000, "bpm": 100 },
    ]);
    for _ in 0..2 {
        phone.send(json!({ "type": "history", "samples": samples })).await;
        assert_eq!(phone.next_of("ack").await["accepted"], 2, "the future does not count");
    }
    let history = server.get("/api/history").await;
    assert_eq!(history["zones"].as_array().unwrap().iter().map(|n| n.as_i64().unwrap()).sum::<i64>(), 2);

    let csv = server.call(Method::GET, "/api/export.csv", Value::Null).await.text().await.unwrap();
    assert_eq!(csv.lines().count(), 3, "{csv}");
}

#[tokio::test]
async fn pairing_codes_are_single_use_and_tokens_can_be_revoked() {
    let server = Server::ready().await;
    let mut stranger = server.connect("/ws/device").await;
    stranger.send(json!({ "type": "pair", "code": "000000", "name": "x", "kind": "other" })).await;
    assert_eq!(stranger.next().await.unwrap()["code"], "bad_code");

    let (mut watch, id, token) = server.pair().await;
    let mut again = server.connect("/ws/device").await;
    again.send(json!({ "type": "auth", "token": token })).await;
    assert_eq!(again.next().await.unwrap()["type"], "ready");

    server.call(Method::DELETE, &format!("/api/devices/{id}"), Value::Null).await;
    assert_eq!(watch.next_of("error").await["code"], "unauthorized");
    assert!(watch.next().await.is_none());

    let mut late = server.connect("/ws/device").await;
    late.send(json!({ "type": "auth", "token": token })).await;
    assert_eq!(late.next().await.unwrap()["code"], "unauthorized");
}

#[tokio::test]
async fn unauthenticated_devices_cannot_push_readings() {
    let server = Server::ready().await;
    let mut socket = server.connect("/ws/device").await;
    socket.send(json!({ "type": "hr", "bpm": 90 })).await;
    assert_eq!(socket.next().await.unwrap()["type"], "error");
    assert!(socket.next().await.is_none());
    assert!(server.state.hub.current(None).is_none());
}

#[tokio::test]
async fn widget_links_cannot_do_more_than_watch() {
    let mut server = Server::ready().await;
    let widget = server.create_widget(json!({ "name": "Stream" })).await;
    let token = widget["token"].as_str().unwrap();

    let mut device = server.connect("/ws/device").await;
    device.send(json!({ "type": "auth", "token": token })).await;
    assert_eq!(device.next().await.unwrap()["code"], "unauthorized");

    server.cookie = Some(format!("hrm_session={token}"));
    assert_eq!(server.call(Method::GET, "/api/history", Value::Null).await.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn editing_updates_open_widgets_and_a_new_link_kills_the_old_one() {
    let server = Server::ready().await;
    let widget = server.create_widget(json!({ "name": "Stream" })).await;
    let id = widget["id"].as_i64().unwrap();
    let mut viewer = server.open_widget(&widget).await;
    viewer.next_of("idle").await;

    let edit = json!({ "name": "Stream", "config": { "mode": "code", "code": { "html": "<b>hi</b>" } } });
    assert!(server.call(Method::PUT, &format!("/api/widgets/{id}"), edit).await.status().is_success());
    assert_eq!(viewer.next_of("config").await["widget"]["code"]["html"], "<b>hi</b>");

    server.call(Method::POST, &format!("/api/widgets/{id}/rotate"), Value::Null).await;
    assert_eq!(viewer.next_of("error").await["code"], "unauthorized");
    let old_link = format!("/w/{}/bpm.txt", widget["token"].as_str().unwrap());
    assert_eq!(server.call(Method::GET, &old_link, Value::Null).await.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn settings_apply_to_open_widgets_right_away() {
    let server = Server::ready().await;
    let (mut watch, device_id, _) = server.pair().await;
    let widget = server.create_widget(json!({ "name": "Stream", "device_id": device_id })).await;
    let mut viewer = server.open_widget(&widget).await;
    viewer.next_of("idle").await;
    watch.send(json!({ "type": "hr", "bpm": 150 })).await;
    assert_eq!(viewer.next_of("hr").await["alert"], Value::Null);

    let mut settings = server.get("/api/settings").await;
    settings["alert_high"] = json!(140);
    settings["zones"]["max_hr"] = json!(150);
    settings["preferred_device"] = json!(device_id);
    assert!(server.call(Method::PUT, "/api/settings", settings.clone()).await.status().is_success());
    let reading = viewer.next_of("hr").await;
    assert_eq!((&reading["alert"], &reading["zone"]), (&json!("high"), &json!(5)));

    settings["zones"]["colors"][0] = json!("red\"/><script>");
    assert_eq!(server.call(Method::PUT, "/api/settings", settings).await.status(), StatusCode::BAD_REQUEST);

    server.call(Method::DELETE, &format!("/api/devices/{device_id}"), Value::Null).await;
    assert_eq!(server.get("/api/settings").await["preferred_device"], Value::Null);
    assert_eq!(server.get("/api/widgets").await[0]["device_id"], Value::Null);
}

#[tokio::test]
async fn hand_written_widgets_are_sandboxed() {
    let server = Server::blank().await;
    let frame = server.call(Method::GET, "/frame", Value::Null).await;
    let policy = frame.headers()["content-security-policy"].to_str().unwrap();
    assert!(policy.starts_with("sandbox allow-scripts;"), "{policy}");
    assert!(!policy.contains("allow-same-origin"));

    let dashboard = server.call(Method::GET, "/", Value::Null).await;
    let policy = dashboard.headers()["content-security-policy"].to_str().unwrap();
    assert!(policy.contains("frame-ancestors 'none'") && !policy.contains("unsafe-inline"), "{policy}");
}

impl Server {
    async fn send_bytes(&self, method: Method, path: &str, bytes: &'static [u8]) -> Response {
        let request = self.client.request(method, self.url(path)).body(bytes);
        request.header("cookie", self.cookie.as_deref().unwrap_or_default()).send().await.unwrap()
    }
}

#[tokio::test]
async fn uploaded_pictures_show_up_in_widgets_and_on_keys() {
    let mut server = Server::ready().await;
    // JPEG XL comes out as PNG, because browsers in the wild cannot draw it.
    let response = server.send_bytes(Method::POST, "/api/pictures", include_bytes!("data/heart.jxl")).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let url = response.json::<Value>().await.unwrap()["url"].as_str().unwrap().to_owned();
    let shown = server.call(Method::GET, &url, Value::Null).await;
    assert_eq!(shown.headers()["content-type"], "image/png");
    let png = shown.bytes().await.unwrap();
    assert!(png.starts_with(b"\x89PNG"));

    let config = json!({ "preset": { "heart_image": url } });
    let widget = server.create_widget(json!({ "name": "Stream", "config": config })).await;
    let heart = |config: &Value| config["widget"]["layout"]["elements"][0]["url"].as_str().unwrap().to_owned();
    let hello = json!({ "type": "auth", "token": widget["token"], "inline_pictures": true });

    // Browsers get the link. Stream Deck keys get the still, once there is one.
    assert_eq!(heart(&server.open_widget(&widget).await.next_of("config").await), url);
    let mut key = server.connect("/ws/widget").await;
    key.send(hello.clone()).await;
    assert_eq!(heart(&key.next_of("config").await), "");
    let still_path = format!("/api/pictures/{}/still", url.rsplit('/').next().unwrap());
    let refused = server.send_bytes(Method::PUT, &still_path, b"<svg/>").await;
    assert_eq!(refused.status(), StatusCode::BAD_REQUEST);
    let still = server.send_bytes(Method::PUT, &still_path, b"\x89PNG\r\n\x1a\nstill").await;
    assert_eq!(still.status(), StatusCode::NO_CONTENT);
    let mut key = server.connect("/ws/widget").await;
    key.send(hello).await;
    assert!(heart(&key.next_of("config").await).starts_with("data:image/png;base64,"));

    server.cookie = None;
    let stranger = server.send_bytes(Method::POST, "/api/pictures", b"GIF89a").await;
    assert_eq!(stranger.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn an_uploaded_svg_cannot_act_as_a_page() {
    let server = Server::ready().await;
    let svg = b"<svg xmlns='http://www.w3.org/2000/svg'><script>fetch('/api/devices')</script></svg>";
    let url = server.send_bytes(Method::POST, "/api/pictures", svg).await.json::<Value>().await.unwrap();
    let shown = server.call(Method::GET, url["url"].as_str().unwrap(), Value::Null).await;
    let policy = shown.headers()["content-security-policy"].to_str().unwrap();
    assert!(policy.starts_with("sandbox; default-src 'none'") && !policy.contains("allow-"), "{policy}");
    assert_eq!(shown.headers()["x-content-type-options"], "nosniff");

    let page = server.send_bytes(Method::POST, "/api/pictures", b"<!doctype html><script>1</script>").await;
    assert_eq!(page.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn pictures_nobody_uses_are_cleaned_up() {
    let server = Server::ready().await;
    let mut urls = Vec::new();
    for bytes in [&b"GIF89a one"[..], b"GIF89a two"] {
        let answer = server.send_bytes(Method::POST, "/api/pictures", bytes).await.json::<Value>().await.unwrap();
        urls.push(answer["url"].as_str().unwrap().to_owned());
    }
    let config = json!({ "layout": { "elements": [{ "kind": "heart", "url": urls[0] }] } });
    server.create_widget(json!({ "name": "Stream", "config": config })).await;

    let clean = async |later: i64| {
        let now = hrm_server::now_ms() + later;
        server.state.db.call(move |db| hrm_server::pictures::drop_unused(db, now)).await.unwrap()
    };
    assert_eq!(clean(0).await, 0, "fresh uploads may still be on their way into a widget");
    assert_eq!(clean(25 * 3_600_000).await, 1);
    assert_eq!(server.call(Method::GET, &urls[0], Value::Null).await.status(), StatusCode::OK);
    assert_eq!(server.call(Method::GET, &urls[1], Value::Null).await.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn other_apps_can_trigger_animations_of_one_widget() {
    let server = Server::ready().await;
    let widget = server.create_widget(json!({ "name": "Stream" })).await;
    let other = server.create_widget(json!({ "name": "Other" })).await;
    let (mut viewer, mut bystander) = (server.open_widget(&widget).await, server.open_widget(&other).await);
    viewer.next_of("idle").await;
    bystander.next_of("idle").await;

    let hook = widget["hook_token"].as_str().unwrap();
    for method in [Method::GET, Method::POST] {
        let answer = server.client.request(method, server.url(&format!("/hook/{hook}/New-Sub"))).send().await.unwrap();
        assert_eq!(answer.status(), StatusCode::NO_CONTENT);
        assert_eq!(viewer.next_of("event").await["name"], "new-sub");
    }
    let status = async |path: String| server.call(Method::GET, &path, Value::Null).await.status();
    assert_eq!(status(format!("/hook/{hook}/no%20spaces")).await, StatusCode::BAD_REQUEST);
    // The link shown in OBS must not be enough.
    assert_eq!(status(format!("/hook/{}/x", widget["token"].as_str().unwrap())).await, StatusCode::NOT_FOUND);

    server.call(Method::PUT, &format!("/api/widgets/{}", other["id"]), json!({ "name": "Other" })).await;
    assert_eq!(bystander.next().await.unwrap()["type"], "config", "events of one widget reached another");
}

#[tokio::test]
async fn other_browsers_can_be_signed_out() {
    let server = Server::ready().await;
    let body = json!({ "username": "yuki", "password": PASSWORD });
    let other = session_cookie(&server.call(Method::POST, "/api/login", body).await);
    let origin = Some(server.url(""));
    let mut open = server.dashboard(Some(&other), origin.clone()).await.unwrap();
    open.next_of("idle").await;

    let response = server.call(Method::POST, "/api/sessions/end-others", Value::Null).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(open.next_of("error").await["code"], "unauthorized");
    assert!(server.dashboard(Some(&other), origin).await.is_err());
    assert!(server.get("/api/settings").await["zones"].is_object(), "we stay signed in");
}

#[tokio::test]
async fn backups_are_complete_private_and_never_overwrite() {
    let server = Server::ready().await;
    let widget = server.call(Method::POST, "/api/widgets", json!({ "name": "w", "device_id": null })).await;
    let token = widget.json::<Value>().await.unwrap()["token"].as_str().unwrap().to_owned();

    let from = server._dir.path().join("test.db");
    let to = server._dir.path().join("copy.db");
    db::backup(&from, &to).unwrap();
    assert!(db::backup(&from, &to).is_err());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&to).unwrap().permissions().mode() & 0o777, 0o600);
    }
    let copy = Db::open(&to).unwrap();
    assert!(copy.call(move |db| db::widget_by_token(db, &token)).await.unwrap().is_some());
}

async fn owner_of(db: &Db) -> String {
    db.call(|db| Ok(db::owner(db)?.expect("nobody").0)).await.unwrap()
}

#[tokio::test]
async fn restoring_replaces_everything_even_after_a_crash() {
    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str| dir.path().join(name);

    let db = Db::open(&path("live.db")).unwrap();
    db.call(|db| db::create_owner(db, "before", "x")).await.unwrap();
    db::backup(&path("live.db"), &path("copy.db")).unwrap();
    db.call(|db| db.execute("UPDATE owner SET username = 'after'", [])).await.unwrap();

    let refusal = db::restore(&path("copy.db"), &path("live.db")).unwrap_err();
    assert!(refusal.to_string().contains("still running"), "{refusal}");

    // What a crash leaves behind: the changes sit in the -wal file.
    for suffix in ["", "-wal"] {
        std::fs::copy(path(&format!("live.db{suffix}")), path(&format!("crashed.db{suffix}"))).unwrap();
    }
    let previous = db::restore(&path("copy.db"), &path("crashed.db")).unwrap().unwrap();
    assert_eq!(owner_of(&Db::open(&path("crashed.db")).unwrap()).await, "before");
    assert_eq!(owner_of(&Db::open(&previous).unwrap()).await, "after", "nothing is lost");

    // A broken database must not be in the way, and neither must none at all.
    std::fs::write(path("broken.db"), "garbage").unwrap();
    assert!(db::restore(&path("copy.db"), &path("broken.db")).unwrap().is_some());
    assert!(db::restore(&path("copy.db"), &path("new.db")).unwrap().is_none());
    assert!(Db::open(&path("new.db")).is_ok());

    std::fs::write(path("notes.txt"), "not a backup").unwrap();
    assert!(db::restore(&path("notes.txt"), &path("new.db")).is_err());
    assert!(db::restore(&path("new.db"), &path("new.db")).is_err());
    assert_eq!(owner_of(&Db::open(&path("new.db")).unwrap()).await, "before", "left alone");
}

/// Send a request as if it came from `peer`, which no real socket in a test could.
async fn from(
    server: &Server,
    peer: &str,
    headers: &[(&str, &str)],
    method: Method,
    path: &str,
    body: Value,
) -> (StatusCode, HeaderMap, Value) {
    let mut request = Request::builder().method(method).uri(path).header("content-type", "application/json");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    if let Some(cookie) = &server.cookie {
        request = request.header("cookie", cookie);
    }
    let mut request = request.body(Body::from(body.to_string())).unwrap();
    request.extensions_mut().insert(ConnectInfo(SocketAddr::new(peer.parse().unwrap(), 50_000)));
    let response = router(server.state.clone()).oneshot(request).await.unwrap();
    let (status, headers) = (response.status(), response.headers().clone());
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (status, headers, serde_json::from_slice(&bytes).unwrap_or_default())
}

#[tokio::test]
async fn a_forwarded_port_does_not_expose_the_server() {
    let server = Server::ready().await;
    let widget: Value = server
        .call(Method::POST, "/api/widgets", json!({ "name": "w", "device_id": null }))
        .await
        .json()
        .await
        .unwrap();
    let link = format!("/w/{}/bpm.json", widget["token"].as_str().unwrap());
    let fake = [("x-forwarded-for", "192.168.1.4"), ("x-forwarded-proto", "https")];
    for path in ["/", "/api/status", "/api/settings", "/ws/live", "/ws/device", link.as_str()] {
        for headers in [&[][..], &fake] {
            let (status, _, body) = from(&server, "203.0.113.7", headers, Method::GET, path, Value::Null).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{path}");
            assert!(body["error"].as_str().unwrap().contains("own network"), "{path}");
        }
    }
    for near in ["127.0.0.1", "192.168.1.4", "100.101.102.103", "::ffff:10.0.0.2"] {
        assert_eq!(from(&server, near, &[], Method::GET, &link, Value::Null).await.0, StatusCode::OK, "{near}");
    }
}

#[tokio::test]
async fn cookies_and_warnings_follow_the_way_a_visitor_came() {
    let server = Server::ready().await;
    let login = json!({ "username": "yuki", "password": PASSWORD });
    let secure = async |peer: &str, headers: &[(&str, &str)]| {
        let (status, answer, _) = from(&server, peer, headers, Method::POST, "/api/login", login.clone()).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        answer["set-cookie"].to_str().unwrap().contains("; Secure")
    };
    let https = [("x-forwarded-for", "203.0.113.7"), ("x-forwarded-proto", "https")];
    let http = [("x-forwarded-for", "203.0.113.7"), ("x-forwarded-proto", "http")];
    assert!(secure("127.0.0.1", &https).await);
    assert!(!secure("127.0.0.1", &http).await, "the browser would throw the cookie away");
    assert!(!secure("192.168.1.4", &https).await, "anyone on the network can claim that");

    let problems = async |peer: &str, headers: &[(&str, &str)]| {
        let (_, _, body) = from(&server, peer, headers, Method::GET, "/api/network", Value::Null).await;
        body["problems"].as_array().unwrap().iter().map(|problem| problem.to_string()).collect::<String>()
    };
    assert_eq!(problems("192.168.1.4", &[]).await, "");
    assert_eq!(problems("127.0.0.1", &https).await, "");
    assert!(problems("127.0.0.1", &http).await.contains("without HTTPS"));
    assert!(problems("172.17.0.2", &https).await.contains("--behind-proxy"));
}

#[tokio::test]
async fn trigger_links_cannot_flood_a_widget() {
    let server = Server::ready().await;
    let widget: Value = server
        .call(Method::POST, "/api/widgets", json!({ "name": "w", "device_id": null }))
        .await
        .json()
        .await
        .unwrap();
    let path = format!("/hook/{}/cheer", widget["hook_token"].as_str().unwrap());
    let mut refused = 0;
    for _ in 0..60 {
        refused +=
            u32::from(server.call(Method::GET, &path, Value::Null).await.status() == StatusCode::TOO_MANY_REQUESTS);
    }
    assert!(refused >= 20, "{refused}");
}

#[cfg(unix)]
#[test]
fn a_database_in_an_open_folder_is_still_private() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = dir.path().join("hrmonitor.db");
    let modes = || {
        let files = std::fs::read_dir(dir.path()).unwrap();
        files.map(|file| file.unwrap().metadata().unwrap().permissions().mode() & 0o777).collect::<Vec<_>>()
    };
    let db = Db::open(&path).unwrap();
    assert!(modes().len() >= 2 && modes().iter().all(|mode| *mode == 0o600), "{:?}", modes());
    drop(db);
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    let _db = Db::open(&path).unwrap();
    assert!(modes().iter().all(|mode| *mode == 0o600), "an older database is fixed as well");
}

// Automations

/// A website that reports what it is asked for, as "METHOD /path type body".
async fn website() -> (String, mpsc::UnboundedReceiver<String>) {
    let (sender, receiver) = mpsc::unbounded_channel();
    let app = axum::Router::new().fallback(async move |request: Request<Body>| {
        let (parts, body) = request.into_parts();
        let body = axum::body::to_bytes(body, 10_000).await.unwrap();
        let kind = parts.headers.get("content-type").map_or("-", |kind| kind.to_str().unwrap());
        sender.send(format!("{} {} {kind} {}", parts.method, parts.uri, String::from_utf8_lossy(&body))).unwrap();
        if parts.uri.path() == "/broken" { StatusCode::INTERNAL_SERVER_ERROR } else { StatusCode::OK }
    });
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (address, receiver)
}

async fn soon<T>(receiver: &mut mpsc::UnboundedReceiver<T>) -> T {
    tokio::time::timeout(Duration::from_secs(5), receiver.recv()).await.expect("nothing happened").unwrap()
}

fn above_100(then: Value, afterwards: Value) -> Value {
    let rule = json!({ "trigger": { "type": "above", "bpm": 100 }, "then": then, "afterwards": afterwards });
    json!({ "name": "Test", "enabled": true, "device_id": null, "rule": rule })
}

impl Server {
    async fn automate(&self, automation: &Value) -> String {
        let response = self.call(Method::POST, "/api/automations", automation.clone()).await;
        assert_eq!(response.status(), StatusCode::CREATED);
        let created: Value = response.json().await.unwrap();
        // Runs only once the watcher took it in.
        tokio::time::sleep(Duration::from_millis(100)).await;
        format!("/api/automations/{}", created["id"])
    }
}

#[tokio::test]
async fn a_fast_heart_calls_a_website_and_a_calm_one_calls_again() {
    let server = Server::ready().await;
    let (site, mut visits) = website().await;
    let then = json!([{ "type": "web", "method": "post", "url": format!("{site}/on?bpm={{bpm}}"),
        "body": "{\"content\": \"{zone_name}: {bpm} of {max}\"}" }]);
    let afterwards = json!([{ "type": "web", "url": format!("{site}/off") }]);
    let path = server.automate(&above_100(then, afterwards)).await;

    let (mut watch, ..) = server.pair().await;
    for bpm in [90, 120, 130, 99, 90] {
        watch.send(json!({ "type": "hr", "bpm": bpm })).await;
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let body = r#"{"content": "Light: 120 of 120"}"#;
    // 120 of 190 is 63 percent, the second zone.
    assert_eq!(soon(&mut visits).await, format!("POST /on?bpm=120 application/json {body}"));
    assert_eq!(soon(&mut visits).await, "GET /off - ");

    // Switching it off, changing it or deleting it while it is on puts things back in order.
    let status = async || server.get("/api/automations").await[0].clone();
    for change in ["disable", "delete"] {
        watch.send(json!({ "type": "hr", "bpm": 150 })).await;
        assert!(soon(&mut visits).await.starts_with("POST /on"));
        assert_eq!(status().await["active"], true);
        if change == "disable" {
            let mut off = status().await;
            off["enabled"] = false.into();
            assert_eq!(server.call(Method::PUT, &path, off.clone()).await.status(), StatusCode::NO_CONTENT);
            assert_eq!(soon(&mut visits).await, "GET /off - ");
            assert_eq!(status().await["active"], false);
            watch.send(json!({ "type": "hr", "bpm": 80 })).await;
            off["enabled"] = true.into();
            server.call(Method::PUT, &path, off).await;
            tokio::time::sleep(Duration::from_millis(100)).await;
        } else {
            assert_eq!(server.call(Method::DELETE, &path, Value::Null).await.status(), StatusCode::NO_CONTENT);
            assert_eq!(soon(&mut visits).await, "GET /off - ");
        }
    }
    watch.send(json!({ "type": "hr", "bpm": 180 })).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(visits.try_recv().is_err(), "a deleted automation still ran");
}

#[tokio::test]
async fn an_automation_plays_a_widget_and_tells_the_dashboard_what_failed() {
    let server = Server::ready().await;
    let (site, _visits) = website().await;
    let widget = server.create_widget(json!({ "name": "Stream" })).await;
    let mut viewer = server.open_widget(&widget).await;
    let secret = format!("{site}/broken?secret=hunter2");
    let then = json!([
        { "type": "web", "url": secret },
        { "type": "widget", "widget_id": widget["id"], "event": "panic" },
    ]);
    server.automate(&above_100(then.clone(), json!([]))).await;
    let mut dashboard =
        server.dashboard(server.cookie.as_deref(), Some(format!("http://{}", server.address))).await.unwrap();

    let (mut watch, ..) = server.pair().await;
    watch.send(json!({ "type": "hr", "bpm": 120 })).await;
    assert_eq!(viewer.next_of("event").await["name"], "panic", "one failure must not stop the rest");
    let last_run = loop {
        dashboard.next_of("automations_changed").await;
        let last_run = server.get("/api/automations").await[0]["last_run"].clone();
        if !last_run.is_null() {
            break last_run;
        }
    };
    assert_eq!(last_run["error"], "127.0.0.1 answered with an error (500).");

    let tried = server.call(Method::POST, "/api/automations/try", json!({ "actions": then })).await;
    let results: Value = tried.json().await.unwrap();
    assert!(results[0].is_string() && !results.to_string().contains("hunter2") && results[1].is_null(), "{results}");
    assert_eq!(viewer.next_of("event").await["name"], "panic");
}

#[tokio::test]
async fn bad_automations_are_refused() {
    let server = Server::ready().await;
    let web = |url: &str| json!([{ "type": "web", "url": url }]);
    let mut missing_device = above_100(web("http://example.com"), json!([]));
    missing_device["device_id"] = 99.into();
    let cases = [
        (above_100(json!([]), json!([])), StatusCode::BAD_REQUEST),
        (above_100(web("file:///etc/passwd"), json!([])), StatusCode::BAD_REQUEST),
        (above_100(json!([{ "type": "shell", "command": "rm" }]), json!([])), StatusCode::UNPROCESSABLE_ENTITY),
        (missing_device, StatusCode::NOT_FOUND),
    ];
    for (automation, expected) in cases {
        assert_eq!(server.call(Method::POST, "/api/automations", automation).await.status(), expected);
    }
}

/// Plays the part of OBS, with the password "secret". Reports every request.
async fn fake_obs() -> (String, mpsc::UnboundedReceiver<Value>) {
    use base64::Engine;
    use sha2::{Digest, Sha256};
    use tokio_tungstenite::tungstenite::protocol::CloseFrame;

    let hash = |text: String| base64::prelude::BASE64_STANDARD.encode(Sha256::digest(text));
    let expected = hash(format!("{}CHALLENGE", hash("secretSALT".into())));
    let (sender, receiver) = mpsc::unbounded_channel();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
            let hello = json!({ "op": 0, "d": { "obsWebSocketVersion": "5.6.0", "rpcVersion": 1,
                "authentication": { "challenge": "CHALLENGE", "salt": "SALT" } } });
            socket.send(Message::text(hello.to_string())).await.unwrap();
            while let Some(Ok(Message::Text(text))) = socket.next().await {
                let message: Value = serde_json::from_str(&text).unwrap();
                let data = &message["d"];
                if message["op"] == 1 {
                    if data["authentication"] != expected.as_str() {
                        let frame = CloseFrame { code: 4009.into(), reason: "Authentication failed.".into() };
                        let _ = socket.close(Some(frame)).await;
                        break;
                    }
                    let identified = json!({ "op": 2, "d": { "negotiatedRpcVersion": 1 } });
                    socket.send(Message::text(identified.to_string())).await.unwrap();
                    continue;
                }
                sender.send(json!([data["requestType"], data["requestData"]])).unwrap();
                let (known, answer) = match data["requestType"].as_str().unwrap() {
                    "GetSceneList" => (true, json!({ "scenes": [{ "sceneName": "Game" }, { "sceneName": "Chat" }] })),
                    "GetSceneItemList" => (true, json!({ "sceneItems": [{ "sourceName": "Cam", "sceneItemId": 7 }] })),
                    "GetSceneItemId" => (true, json!({ "sceneItemId": 7 })),
                    _ => (data["requestData"]["sceneName"] == "Game", Value::Null),
                };
                let status = json!({ "result": known, "code": if known { 100 } else { 600 }, "comment": "No source." });
                let response = json!({ "op": 7, "d": { "requestType": data["requestType"],
                    "requestId": data["requestId"], "requestStatus": status, "responseData": answer } });
                socket.send(Message::text(response.to_string())).await.unwrap();
            }
        }
    });
    (address, receiver)
}

#[tokio::test]
async fn obs_switches_scenes_and_keeps_its_password_secret() {
    let server = Server::ready().await;
    let (address, mut requests) = fake_obs().await;
    let scenes = async || {
        let response = server.call(Method::GET, "/api/obs/scenes", Value::Null).await;
        (response.status(), response.json::<Value>().await.unwrap())
    };
    let save = async |body: Value| server.call(Method::PUT, "/api/obs", body).await.status();

    assert_eq!(save(json!({ "address": "http://evil/x" })).await, StatusCode::BAD_REQUEST);
    assert_eq!(save(json!({ "address": address })).await, StatusCode::NO_CONTENT);
    assert!(scenes().await.1["error"].as_str().unwrap().contains("asks for a password"));
    save(json!({ "address": address, "password": "wrong" })).await;
    assert_eq!(scenes().await, (StatusCode::BAD_GATEWAY, json!({ "error": "OBS refused the password." })));
    save(json!({ "address": address, "password": "secret" })).await;
    // Saving again without a password keeps it, and it never comes back out.
    save(json!({ "address": address })).await;
    assert_eq!(server.get("/api/obs").await, json!({ "address": address, "has_password": true }));
    let (status, list) = scenes().await;
    assert_eq!((status, &list[0]), (StatusCode::OK, &json!({ "name": "Chat", "sources": ["Cam"] })));
    while requests.try_recv().is_ok() {}

    let actions = json!([
        { "type": "obs_scene", "scene": "Game" },
        { "type": "obs_source", "scene": "Game", "source": "Cam", "show": false },
        { "type": "obs_scene", "scene": "Missing" },
    ]);
    let tried = server.call(Method::POST, "/api/automations/try", json!({ "actions": actions })).await;
    assert_eq!(tried.json::<Value>().await.unwrap(), json!([null, null, "OBS refused: No source."]));
    assert_eq!(soon(&mut requests).await, json!(["SetCurrentProgramScene", { "sceneName": "Game" }]));
    assert_eq!(soon(&mut requests).await, json!(["GetSceneItemId", { "sceneName": "Game", "sourceName": "Cam" }]));
    let hide = json!({ "sceneName": "Game", "sceneItemId": 7, "sceneItemEnabled": false });
    assert_eq!(soon(&mut requests).await, json!(["SetSceneItemEnabled", hide]));
}

#[tokio::test]
async fn a_device_that_stays_connected_but_stops_measuring_shows_it() {
    let server = Server::ready().await;
    let (mut watch, ..) = server.pair().await;
    let device = async || server.get("/api/devices").await[0].clone();
    assert_eq!((&device().await["online"], &device().await["measuring"]), (&json!(true), &json!(false)));

    let mut live = server.dashboard(server.cookie.as_deref(), Some(server.url(""))).await.unwrap();
    watch.send(json!({ "type": "status", "battery": 73, "charging": true })).await;
    live.next_of("devices_changed").await;
    watch.send(json!({ "type": "hr", "bpm": 70, "rr": [850, 860] })).await;
    assert_eq!(live.next_of("hr").await["battery"], 73);
    let measuring = device().await;
    assert_eq!((&measuring["measuring"], &measuring["battery"]), (&json!(true), &json!(73)));
    assert_eq!(measuring["charging"], true);

    watch.send(json!({ "type": "idle" })).await;
    live.next_of("devices_changed").await;
    assert_eq!((&device().await["online"], &device().await["measuring"]), (&json!(true), &json!(false)));
}

#[tokio::test]
async fn a_server_can_prove_itself_to_its_own_devices() {
    let server = Server::ready().await;
    let (_, id, token) = server.pair().await;
    let nonce = "0123456789abcdef0123456789abcdef";
    let ask = async |id: i64, nonce: &str| server.get(&format!("/api/prove?device={id}&nonce={nonce}")).await;
    let expected = auth::proof(&auth::hash_token(&token), nonce);
    assert_eq!(ask(id, nonce).await["proof"], expected);
    assert_ne!(ask(id + 1, nonce).await["proof"], expected);
    assert!(ask(id, "short").await["proof"].is_null());
}

// Integrations

impl Server {
    /// Add an integration and return it with its token.
    async fn integrate(&self, config: Value) -> Value {
        let body = json!({ "name": "App", "enabled": true, "device_id": null, "config": config });
        let response = self.call(Method::POST, "/api/integrations", body).await;
        assert_eq!(response.status(), StatusCode::CREATED);
        let id = response.json::<Value>().await.unwrap()["id"].clone();
        let all = self.get("/api/integrations").await;
        all.as_array().unwrap().iter().find(|one| one["id"] == id).unwrap().clone()
    }

    async fn app(&self, integration: &Value) -> Socket {
        self.connect(&format!("/ws/integration/{}", integration["token"].as_str().unwrap())).await
    }
}

fn on_signal(integration: &Value, then: Value) -> Value {
    let trigger = json!({ "type": "signal", "integration_id": integration["id"], "name": "go" });
    json!({ "name": "Signal", "enabled": true, "device_id": null, "rule": { "trigger": trigger, "then": then } })
}

#[tokio::test]
async fn an_app_follows_the_heart_and_starts_automations() {
    let server = Server::ready().await;
    let (site, mut visits) = website().await;
    let integration = server.integrate(json!({ "kind": "custom", "protocol": "json", "signals": true })).await;
    let mut app = server.app(&integration).await;
    let hello = app.next_of("hello").await;
    assert_eq!((hello["name"].as_str(), hello["version"].as_i64()), (Some("App"), Some(1)));
    assert_eq!(app.next().await.unwrap()["type"], "idle");

    let (mut watch, ..) = server.pair().await;
    watch.send(json!({ "type": "hr", "bpm": 120 })).await;
    let reading = app.next_of("reading").await;
    assert_eq!((&reading["bpm"], &reading["percent"], &reading["zone"]), (&json!(120), &json!(63), &json!(2)));
    assert!(reading["zone_color"].as_str().unwrap().starts_with('#'), "{reading}");

    // A signal sets off an automation, which answers the app.
    let then = json!([
        { "type": "web", "method": "put", "url": format!("{site}/put"), "body": "{bpm} {hrv}",
          "headers": [{ "name": "Content-Type", "value": "x/{zone}" }] },
        { "type": "integration", "integration_id": integration["id"], "name": "done", "text": "at {bpm}" },
    ]);
    server.automate(&on_signal(&integration, then)).await;
    app.send(json!({ "type": "signal", "name": "go" })).await;
    assert_eq!(app.next_of("event").await, json!({ "type": "event", "name": "done", "text": "at 120" }));
    assert_eq!(soon(&mut visits).await, "PUT /put x/2 120 0");
    let link = format!("/hook/{}/go", integration["token"].as_str().unwrap());
    assert_eq!(server.call(Method::GET, &link, Value::Null).await.status(), StatusCode::NO_CONTENT);
    assert_eq!(app.next_of("event").await["name"], "done");
    for nonsense in [json!({ "type": "signal", "name": "No spaces" }), json!([1]), json!({ "type": "hr", "bpm": 1 })] {
        app.send(nonsense).await;
        assert_eq!(app.next_of("error").await["type"], "error");
    }
    assert_eq!(server.get("/api/integrations").await[0]["connected"], 1);

    // A new link locks everybody out who has the old one.
    let rotate = format!("/api/integrations/{}/rotate", integration["id"]);
    assert_eq!(server.call(Method::POST, &rotate, Value::Null).await.status(), StatusCode::NO_CONTENT);
    assert_eq!(app.next().await, None);
    assert_eq!(server.call(Method::GET, &link, Value::Null).await.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn apps_without_permission_send_no_signals() {
    let server = Server::ready().await;
    let integration = server.integrate(json!({ "kind": "custom", "protocol": "json", "signals": false })).await;
    let mut app = server.app(&integration).await;
    app.send(json!({ "type": "signal", "name": "go" })).await;
    assert!(app.next_of("error").await["message"].as_str().unwrap().contains("may not"));
    let link = format!("/hook/{}/go", integration["token"].as_str().unwrap());
    assert_eq!(server.call(Method::GET, &link, Value::Null).await.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn compressed_and_binary_protocols_say_the_same() {
    let server = Server::ready().await;
    let (mut watch, ..) = server.pair().await;
    watch.send(json!({ "type": "hr", "bpm": 88 })).await;
    let mut stream = flate2::Decompress::new(true);
    for protocol in ["msgpack", "zlib_stream"] {
        let integration = server.integrate(json!({ "kind": "custom", "protocol": protocol, "signals": true })).await;
        let mut app = server.app(&integration).await;
        let mut kinds = Vec::new();
        while kinds.len() < 2 {
            let Message::Binary(bytes) = app.0.next().await.unwrap().unwrap() else { continue };
            let message: Value = if protocol == "msgpack" {
                rmp_serde::from_slice(&bytes).unwrap()
            } else {
                let mut text = Vec::with_capacity(4000);
                stream.decompress_vec(&bytes, &mut text, flate2::FlushDecompress::Sync).unwrap();
                serde_json::from_slice(&text).unwrap()
            };
            kinds.push(format!("{} {}", message["type"], message["bpm"]));
        }
        assert_eq!(kinds, ["\"hello\" null", "\"reading\" 88"], "{protocol}");
    }
}

#[tokio::test]
async fn the_sdk_protocol_is_binary_or_text_that_means_the_same() {
    use hrm_server::packed::{from_base91, to_base91};
    let server = Server::ready().await;
    let (mut watch, ..) = server.pair().await;
    watch.send(json!({ "type": "hr", "bpm": 88 })).await;
    let integration = server.integrate(json!({ "kind": "custom", "protocol": "sdk", "signals": true })).await;
    let path = format!("/ws/integration/{}", integration["token"].as_str().unwrap());
    let then = json!([{ "type": "integration", "integration_id": integration["id"], "name": "ok", "text": "{bpm}" }]);
    server.automate(&on_signal(&integration, then)).await;

    for as_text in [false, true] {
        let mut app = server.connect(&format!("{path}{}", if as_text { "?text" } else { "" })).await;
        let next = async |app: &mut Socket| loop {
            match app.0.next().await.unwrap().unwrap() {
                Message::Binary(frame) if !as_text => return frame.to_vec(),
                Message::Text(text) if as_text => return from_base91(&text).unwrap(),
                Message::Ping(_) => {}
                other => panic!("unexpected {other:?}"),
            }
        };
        let message =
            |frame: &[u8]| if as_text { Message::text(to_base91(frame)) } else { Message::binary(frame.to_vec()) };
        assert_eq!(next(&mut app).await[..6], *b"\x01\x01\x03App");
        let reading = next(&mut app).await;
        assert_eq!((reading[0], reading[3], reading.len() < 14), (2, 88, true), "{reading:?}");
        app.0.send(message(b"\x12")).await.unwrap();
        assert_eq!(next(&mut app).await, [6]);
        app.0.send(message(b"\x11\x02go")).await.unwrap();
        assert_eq!(next(&mut app).await, b"\x04\x02ok\x0288");
        app.0.send(message(b"\xffnonsense")).await.unwrap();
        assert_eq!(next(&mut app).await[0], 5);
    }
}

#[tokio::test]
async fn a_stream_deck_has_a_link_of_its_own() {
    let server = Server::ready().await;
    let mut widget = server.create_widget(json!({ "name": "Stream" })).await;
    widget["config"]["stale_after_s"] = 77.into();
    let path = format!("/api/widgets/{}", widget["id"]);
    assert_eq!(server.call(Method::PUT, &path, widget.clone()).await.status(), StatusCode::NO_CONTENT);
    let deck = server.integrate(json!({ "kind": "deck", "widget_id": widget["id"] })).await;
    let mut keys = server.open_widget(&deck).await;
    assert_eq!(keys.next_of("config").await["widget"]["stale_after_s"], 77);

    let then = json!([{ "type": "integration", "integration_id": deck["id"], "name": "flash" }]);
    server.automate(&on_signal(&deck, then)).await;
    keys.send(json!({ "type": "signal", "name": "go" })).await;
    assert_eq!(keys.next_of("event").await["name"], "flash");

    let path = format!("/api/integrations/{}", deck["id"]);
    assert_eq!(server.call(Method::DELETE, &path, Value::Null).await.status(), StatusCode::NO_CONTENT);
    assert_eq!(keys.next_of("error").await["code"], "unauthorized");
}

#[tokio::test]
async fn devices_that_come_and_go_and_messages_on_the_dashboard() {
    let server = Server::ready().await;
    let origin = Some(server.url(""));
    let mut dashboard = server.dashboard(server.cookie.as_deref(), origin).await.unwrap();
    let say = |text: &str| json!([{ "type": "wait", "ms": 100 }, { "type": "notice", "text": text }]);
    let rule = json!({ "trigger": { "type": "connected" }, "then": say("hi"), "afterwards": say("bye") });
    let mut automation = json!({ "name": "Test", "enabled": true, "device_id": null, "rule": rule });
    server.automate(&automation).await;
    let (watch, ..) = server.pair().await;
    assert_eq!(dashboard.next_of("notice").await["text"], "hi");
    drop(watch);
    assert_eq!(dashboard.next_of("notice").await["text"], "bye");

    // Chance decides, and one automation switches another.
    automation["rule"] = json!({ "trigger": { "type": "every", "seconds": 1 }, "then": say("tick") });
    automation["enabled"] = false.into();
    let path = server.automate(&automation).await;
    let id: i64 = path.rsplit('/').next().unwrap().parse().unwrap();
    let actions = json!([{ "type": "automation", "automation_id": id, "enabled": true }]);
    let tried = server.call(Method::POST, "/api/automations/try", json!({ "actions": actions })).await;
    assert_eq!(tried.json::<Value>().await.unwrap(), json!([null]));
    assert_eq!(server.get("/api/automations").await[1]["enabled"], true);
}

#[tokio::test]
async fn bad_integrations_are_refused() {
    let server = Server::ready().await;
    let bad = [
        json!({ "kind": "custom", "protocol": "telepathy", "signals": true }),
        json!({ "kind": "discord", "application_id": "1", "details": "x", "state": "", "elapsed": true }),
    ];
    for config in bad {
        let body = json!({ "name": "App", "enabled": true, "device_id": null, "config": config });
        assert!(server.call(Method::POST, "/api/integrations", body).await.status().is_client_error());
    }
    let webrtc = server.integrate(json!({ "kind": "custom", "protocol": "webrtc", "signals": true })).await;
    let link = format!("/rtc/{}", webrtc["token"].as_str().unwrap());
    let offer = server.client.post(server.url(&link)).body("v=0 nonsense").send().await.unwrap();
    assert_eq!(offer.status(), StatusCode::BAD_REQUEST);
    assert_eq!(offer.headers()["access-control-allow-origin"], "*", "a web page has to see the reason");
}

// Data

#[tokio::test]
async fn sessions_can_be_found_looked_at_and_deleted() {
    let server = Server::ready().await;
    let (mut watch, id, _) = server.pair().await;
    let now = hrm_server::now_ms();
    let start = now - 3_600_000;
    let samples = |from: i64, bpm: u16| -> Vec<Value> {
        (0..60).map(|second| json!({ "ts": from + second * 1000, "bpm": bpm })).collect()
    };
    watch.send(json!({ "type": "history", "samples": samples(start, 100) })).await;
    watch.next_of("ack").await;
    watch.send(json!({ "type": "history", "samples": samples(start + 600_000, 150) })).await;
    watch.next_of("ack").await;

    let all = format!("/api/measurements?from={}&to={now}", start - 1);
    let found = server.get(&all).await;
    assert_eq!((found[0]["avg"].as_f64(), found[1]["avg"].as_f64()), (Some(100.0), Some(150.0)), "{found}");
    assert_eq!(found[1]["zones_ms"], json!([0, 0, 59_000, 0, 0]));

    let days = server.get(&format!("/api/days?starts={},{},{now}", start - 1, start + 300_000)).await;
    assert_eq!((&days[0]["max"], &days[1]["max"]), (&json!(100), &json!(150)));
    let (from, to) = (&found[0]["from"], &found[0]["to"]);
    assert_eq!(server.get(&format!("/api/history?from={from}&to={to}")).await["max"], 100);
    let csv = server.call(Method::GET, &format!("/api/export.csv?from={from}&to={to}"), Value::Null).await;
    assert_eq!(csv.text().await.unwrap().lines().count(), 61);

    // When longer breaks are fine, both are one session.
    let mut settings = server.get("/api/settings").await;
    settings["session_break_minutes"] = 30.into();
    assert_eq!(server.call(Method::PUT, "/api/settings", settings).await.status(), StatusCode::NO_CONTENT);
    assert_eq!(server.get(&all).await.as_array().unwrap().len(), 1);

    let one = format!("/api/measurements?device_id={id}&from={from}&to={to}");
    assert_eq!(server.call(Method::DELETE, &one, Value::Null).await.status(), StatusCode::NO_CONTENT);
    assert_eq!(server.get(&all).await[0]["avg"], 150.0);

    for bad in [
        "/api/days?starts=5,4",
        "/api/days?starts=x",
        "/api/measurements?from=9&to=1",
        "/api/history?from=-9223372036854775808&to=9223372036854775807",
    ] {
        assert_eq!(server.call(Method::GET, bad, Value::Null).await.status(), StatusCode::BAD_REQUEST, "{bad}");
    }
}

// Galleries

fn catalog(name: &str, widgets: &Value) -> Value {
    json!({ "format": "open-hrmonitor-gallery", "name": name, "submissions": true, "accounts": true, "widgets": widgets })
}

/// A website with galleries at `/good`, `/bad` and `/evil`, and the list that says so.
async fn galleries() -> (String, mpsc::UnboundedReceiver<Value>) {
    let (sender, receiver) = mpsc::unbounded_channel();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let base = address.clone();
    let confirmed = Arc::new(AtomicBool::new(false));
    let app = axum::Router::new().fallback(async move |request: Request<Body>| {
        let (parts, body) = request.into_parts();
        let widget = json!({ "format": "open-hrmonitor-widget", "version": 1, "name": "Glow", "config": {} });
        let entry = |id: &str| json!({ "id": id, "name": "Glow", "author": "yuki", "tags": ["calm"] });
        let answer = match parts.uri.path() {
            "/sources.jsonl" => {
                let known = |path: &str, level: &str| json!([{ "url": format!("{base}/{path}"), "trust_level": level, "confidence": 90 }]);
                format!("{} // TRUSTWORTHY\n{} // UNTRUSTWORTHY\n", known("good", "high"), known("evil", "none"))
            }
            "/other.jsonl" => {
                json!([{ "url": format!("{base}/evil"), "trust_level": "high", "confidence": 99 }]).to_string()
            }
            "/empty.jsonl" => String::new(),
            "/good/gallery.json" | "/evil/gallery.json" => {
                catalog("Good ones", &json!([entry("glow"), entry("broken"), entry("../../api")])).to_string()
            }
            "/good/widgets/glow.json" => widget.to_string(),
            "/good/widgets/broken.json" => "<html>".into(),
            "/good/api/connect" => json!({ "code": "ABCD-2345", "secret": "s3cret" }).to_string(),
            "/good/api/connect/finish" => {
                let body = axum::body::to_bytes(body, 10_000).await.unwrap();
                assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), json!({ "secret": "s3cret" }));
                if !confirmed.swap(true, Ordering::Relaxed) {
                    return (StatusCode::ACCEPTED, "{}".to_string());
                }
                json!({ "name": "yuki", "token": "t0ken" }).to_string()
            }
            "/good/api/session" => {
                sender.send(json!([parts.method.as_str(), parts.headers["authorization"].to_str().unwrap()])).unwrap();
                "{}".into()
            }
            "/good/widgets" if parts.headers.get("authorization").is_none_or(|token| token != "Bearer t0ken") => {
                return (StatusCode::UNAUTHORIZED, json!({ "error": "Sign in first." }).to_string());
            }
            "/good/widgets" => {
                let body = axum::body::to_bytes(body, 10_000).await.unwrap();
                sender.send(serde_json::from_slice(&body).unwrap()).unwrap();
                return (StatusCode::CREATED, "{}".to_string());
            }
            "/moved/gallery.json" => json!({ "name": "no gallery" }).to_string(),
            _ => return (StatusCode::NOT_FOUND, String::new()),
        };
        (StatusCode::OK, answer)
    });
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (address, receiver)
}

#[tokio::test]
async fn widgets_come_from_galleries_that_the_owner_added() {
    let (web, mut submitted) = galleries().await;
    let server =
        Server::ready_with(Options { sources_url: format!("{web}/sources.jsonl"), ..Options::default() }).await;
    let mut dashboard = server.dashboard(server.cookie.as_deref(), Some(server.url(""))).await.unwrap();
    let source = |path: &str| json!({ "url": format!("{web}/{path}") });

    // Nothing is loaded before someone asks.
    let before = server.get("/api/online").await;
    assert!(before["known_synced_at"].is_null() && before["sources"] == json!([]));
    let synced: Value = server.call(Method::POST, "/api/online/sync", Value::Null).await.json().await.unwrap();
    assert!(synced["known_synced_at"].is_i64() && synced["known_error"].is_null(), "{synced}");
    assert_eq!(synced["suggestions"][0]["url"], format!("{web}/good"), "only the good one is suggested");
    assert_eq!(synced["suggestions"].as_array().unwrap().len(), 1);
    dashboard.next_of("online_changed").await;

    let check: Value = server.call(Method::POST, "/api/online/check", source("evil")).await.json().await.unwrap();
    assert_eq!(check["trust"]["trust_level"], "none");
    for bad in ["evil", "moved", "nowhere"] {
        let response = server.call(Method::POST, "/api/online/sources", source(bad)).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{bad}");
    }
    let added = server.call(Method::POST, "/api/online/sources", source("good/gallery.json")).await;
    assert_eq!(added.status(), StatusCode::CREATED);
    let added: Value = added.json().await.unwrap();
    assert_eq!(added["sources"][0]["name"], "Good ones");
    assert_eq!(added["sources"][0]["trust"]["trust_level"], "high");
    assert_eq!(added["suggestions"], json!([]));
    let id = added["sources"][0]["id"].as_i64().unwrap();

    let offers = server.get("/api/gallery").await;
    let ids: Vec<_> = offers.as_array().unwrap().iter().map(|offer| offer["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["glow", "broken"], "an ID that is a path is dropped");
    assert_eq!(server.get(&format!("/api/gallery/{id}/glow")).await["name"], "Glow");
    for (path, status) in [
        ("broken", StatusCode::BAD_GATEWAY),
        ("missing", StatusCode::BAD_GATEWAY),
        ("..%2Fgallery", StatusCode::NOT_FOUND),
    ] {
        let response = server.call(Method::GET, &format!("/api/gallery/{id}/{path}"), Value::Null).await;
        assert_eq!(response.status(), status, "{path}");
    }

    // Sending something in takes an account, which the owner connects with a code.
    assert_eq!((&added["sources"][0]["accounts"], &added["sources"][0]["account"]), (&json!(true), &Value::Null));
    let send = async || server.call(Method::POST, &format!("/api/gallery/{id}"), json!({ "name": "Mine" })).await;
    assert_eq!(send().await.status(), StatusCode::BAD_REQUEST, "a 401 would sign out the dashboard");
    let account = format!("/api/online/sources/{id}/account");
    let connecting: Value = server.call(Method::POST, &account, Value::Null).await.json().await.unwrap();
    assert_eq!(
        (&connecting["code"], &connecting["url"]),
        (&json!("ABCD-2345"), &json!(format!("{web}/good/account#connect")))
    );
    for wanted in [Value::Null, json!("yuki")] {
        let answer = server.call(Method::PUT, &account, json!({ "secret": connecting["secret"] })).await;
        assert_eq!(answer.json::<Value>().await.unwrap()["account"], wanted);
    }
    let overview = server.get("/api/online").await;
    assert_eq!(overview["sources"][0]["account"], "yuki");
    assert!(!overview.to_string().contains("t0ken"), "the token stays on the server");
    assert_eq!(send().await.status(), StatusCode::NO_CONTENT);
    assert_eq!(soon(&mut submitted).await["name"], "Mine");

    let removed = server.call(Method::DELETE, &format!("/api/online/sources/{id}"), Value::Null).await;
    assert_eq!(removed.status(), StatusCode::NO_CONTENT);
    assert_eq!(soon(&mut submitted).await, json!(["DELETE", "Bearer t0ken"]), "the gallery ends the session");
    assert_eq!(server.get("/api/gallery").await, json!([]));
}

#[tokio::test]
async fn the_owner_may_believe_another_list() {
    let (web, _submitted) = galleries().await;
    let ours = format!("{web}/sources.jsonl");
    let server = Server::ready_with(Options { sources_url: ours.clone(), ..Options::default() }).await;
    let choose = async |url: Value| server.call(Method::PUT, "/api/online/list", json!({ "url": url })).await;
    let evil = json!({ "url": format!("{web}/evil") });
    let check =
        async || -> Value { server.call(Method::POST, "/api/online/check", evil.clone()).await.json().await.unwrap() };

    server.call(Method::POST, "/api/online/sync", Value::Null).await;
    for bad in ["good/gallery.json", "nowhere", "empty.jsonl"] {
        assert_eq!(choose(json!(format!("{web}/{bad}"))).await.status(), StatusCode::BAD_REQUEST, "{bad}");
    }
    assert_eq!(choose(json!("http://a.example/list")).await.status(), StatusCode::BAD_REQUEST);
    assert!(server.get("/api/online").await["other_list"].is_null(), "a bad list changes nothing");
    assert_eq!(check().await["trust"]["trust_level"], "none");

    let other = format!("{web}/other.jsonl");
    let changed: Value = choose(json!(other)).await.json().await.unwrap();
    assert_eq!((&changed["other_list"], &changed["known"]), (&json!(other), &json!(1)));
    let synced: Value = server.call(Method::POST, "/api/online/sync", Value::Null).await.json().await.unwrap();
    assert_eq!(synced["other_list"], other, "it stays after a sync");
    let checked = check().await;
    assert_eq!((&checked["trust"]["trust_level"], &checked["other_list"]), (&json!("high"), &json!(other)));
    let added = server.call(Method::POST, "/api/online/sources", evil.clone()).await;
    assert_eq!(added.status(), StatusCode::CREATED);
    assert_eq!(server.get("/api/gallery").await.as_array().unwrap().len(), 2);

    let back: Value = choose(Value::Null).await.json().await.unwrap();
    assert!(back["other_list"].is_null() && back["known"] == 2, "{back}");
    assert_eq!(server.get("/api/gallery").await, json!([]), "our list blocks it again");
    choose(json!(other)).await;
    let same: Value = choose(json!(ours)).await.json().await.unwrap();
    assert!(same["other_list"].is_null(), "our address is not another list");
}

#[tokio::test]
async fn galleries_belong_to_the_owner() {
    let server = Server::ready().await;
    for (method, path) in [
        (Method::GET, "/api/online"),
        (Method::POST, "/api/online/sync"),
        (Method::PUT, "/api/online/list"),
        (Method::POST, "/api/online/check"),
        (Method::POST, "/api/online/sources"),
        (Method::DELETE, "/api/online/sources/1"),
        (Method::GET, "/api/gallery"),
        (Method::GET, "/api/gallery/1/glow"),
        (Method::POST, "/api/gallery/1"),
    ] {
        let request = server.client.request(method, server.url(path)).json(&json!({ "url": "https://a.example" }));
        assert_eq!(request.send().await.unwrap().status(), StatusCode::UNAUTHORIZED, "{path}");
    }
}
