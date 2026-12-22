use super::*;
use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::Message as WsMessage;

async fn http_reply(stream: &mut TcpStream, status: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes()).await;
}

async fn read_http(stream: &mut TcpStream) -> (String, String, Vec<u8>) {
    let mut bytes = Vec::new();
    let mut buffer = [0u8; 4096];
    while !bytes.windows(4).any(|window| window == b"\r\n\r\n") {
        let count = stream.read(&mut buffer).await.unwrap_or(0);
        if count == 0 {
            break;
        }
        bytes.extend_from_slice(&buffer[..count]);
    }
    let head = String::from_utf8_lossy(&bytes);
    let mut lines = head.lines();
    let mut first = lines.next().unwrap_or_default().split_ascii_whitespace();
    let method = first.next().unwrap_or_default().to_owned();
    let path = first.next().unwrap_or_default().to_owned();
    let length = lines
        .filter_map(|line| line.split_once(':'))
        .find(|(key, _)| key.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, value)| value.trim().parse::<usize>().ok())
        .unwrap_or(0);
    let header_end = bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map_or(bytes.len(), |pos| pos + 4);
    let mut body = bytes[header_end..].to_vec();
    while body.len() < length {
        let count = stream.read(&mut buffer).await.unwrap_or(0);
        if count == 0 {
            break;
        }
        body.extend_from_slice(&buffer[..count]);
    }
    body.truncate(length);
    (method, path, body)
}

async fn handle_gateway_connection(mut stream: TcpStream) {
    let mut peek = [0u8; 1024];
    let count = stream.peek(&mut peek).await.unwrap_or(0);
    let head = String::from_utf8_lossy(&peek[..count]);
    if head.starts_with("GET /api/v1/hub ") {
        let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
        let hello = ws.next().await.unwrap().unwrap();
        let (hello, _) = hub::decode(&hello.into_data()).unwrap();
        assert_eq!(hello["t"], "hello");
        let welcome = json!({
            "t":"welcome","v":1,"link":"link","resumed":false,"recv":0,
            "resume_token":"resume","node_id":"node_1","grace_seconds":10,
            "ping_seconds":20,"max_payload":1048576,"f":FEATURES
        });
        let frame = hub::encode(&welcome, &[]).unwrap();
        ws.send(WsMessage::Binary(frame.into_data())).await.unwrap();
        let hosts = serde_json::to_vec(&json!({"hosts":[{
            "host_id":"host-1","name":"Workstation","platform":"linux",
            "node_id":"node-1","server_id":"server-1","instance_id":"instance-1",
            "app_version":"0.3.21","state":"online","f":[]
        }]}))
        .unwrap();
        let header = json!({"t":"hosts","seq":1,"ver":1,"full":true});
        let frame = hub::encode(&header, &hosts).unwrap();
        ws.send(WsMessage::Binary(frame.into_data())).await.unwrap();
        while let Some(Ok(message)) = ws.next().await {
            let data = message.into_data();
            let Ok((value, _)) = hub::decode(&data) else {
                continue;
            };
            if value["t"] == "ping" {
                let pong = json!({"t":"pong","n":value["n"]});
                let frame = hub::encode(&pong, &[]).unwrap();
                ws.send(WsMessage::Binary(frame.into_data())).await.unwrap();
            } else if value["t"] == "open" {
                let accept = json!({"t":"accept","seq":2,"s":value["s"].clone()});
                let payload = br#"{"type":"server_info","info":{"version":"0.3.21","server_id":"srv-remote"},"connection_id":"conn-remote","negotiated_capabilities":[]}"#;
                let frame = hub::encode(&accept, payload).unwrap();
                ws.send(WsMessage::Binary(frame.into_data())).await.unwrap();
            } else if value["t"] == "msg" {
                let (_, body) = hub::decode(&data).unwrap();
                let echoed = json!({"t":"msg","seq":3,"s":value["s"].clone(),"pt":"text"});
                let frame = hub::encode(&echoed, body).unwrap();
                ws.send(WsMessage::Binary(frame.into_data())).await.unwrap();
            } else if value["t"] == "close" {
                break;
            }
        }
        return;
    }
    let (method, path, _body) = read_http(&mut stream).await;
    let features = json!(["lease", "hosts", "state", "credit", "download", "bulk"]);
    let ticket = "f".repeat(64);
    match (method.as_str(), path.as_str()) {
        ("GET", "/api/v1/auth/providers") => {
            http_reply(
                &mut stream,
                "200 OK",
                &json!({"authing_enabled":true,"native_login_enabled":true}).to_string(),
            )
            .await;
        }
        ("POST", "/api/v1/auth/client/exchange") => {
            http_reply(
                &mut stream,
                "200 OK",
                &json!({
                    "access_token":"test-token","expires_in":3600,
                    "user":{"display_name":"Test User","email":"test@example.invalid","expires_at":null}
                })
                .to_string(),
            )
            .await;
        }
        ("POST", "/api/v1/nodes/register") => {
            http_reply(
                &mut stream,
                "200 OK",
                &json!({
                    "node_id":"node_1","node_session_id":"lease_1",
                    "hub_features":features,"hub_ticket":ticket,
                    "hub_path":"/v1/hub","hub_ep":"access","hub_expires_in_seconds":30
                })
                .to_string(),
            )
            .await;
        }
        ("POST", "/api/v1/node-sessions/lease_1/hub-tickets") => {
            http_reply(
                &mut stream,
                "200 OK",
                &json!({
                    "protocol":"ait-hub-v1","hub_path":"/v1/hub",
                    "hub_features":features,"hub_ticket":ticket
                })
                .to_string(),
            )
            .await;
        }
        ("DELETE", "/api/v1/node-sessions/lease_1") => {
            http_reply(&mut stream, "204 No Content", "").await;
        }
        _ => {
            http_reply(&mut stream, "404 Not Found", "{}").await;
        }
    }
}

async fn gateway(listener: TcpListener) {
    while let Ok((stream, _)) = listener.accept().await {
        tokio::spawn(handle_gateway_connection(stream));
    }
}

#[tokio::test]
async fn browser_login_registers_node_and_receives_hosts() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(gateway(listener));
    let account = Account::login(
        Entry::Custom(format!("http://{address}/api")),
        "installation".to_owned(),
        LoginMode::Local,
    );
    let browser_url = timeout(Duration::from_secs(5), async {
        loop {
            let snapshot = account.snapshot();
            if let Some(url) = snapshot.browser_url {
                break url;
            }
            if let Phase::Failed(error) = snapshot.phase {
                panic!("login failed: {error}");
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let parsed = url::Url::parse(&browser_url).unwrap();
    let query = |key: &str| {
        parsed
            .query_pairs()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.into_owned())
            .unwrap()
    };
    let redirect = query("redirect_uri");
    let state = query("state");
    let callback = reqwest::get(format!("{redirect}?code={}&state={state}", "a".repeat(64)))
        .await
        .unwrap();
    assert_eq!(callback.status(), 200);
    let snapshot = timeout(Duration::from_secs(5), async {
        loop {
            let snapshot = account.snapshot();
            match &snapshot.phase {
                Phase::Online => break snapshot,
                Phase::Failed(error) => panic!("online service failed: {error}"),
                _ => tokio::time::sleep(Duration::from_millis(10)).await,
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(snapshot.name, "Test User");
    assert_eq!(snapshot.hosts.len(), 1);
    assert_eq!(snapshot.hosts[0].host_id, "host-1");
    assert!(snapshot.hosts[0].online());
    account.logout();
    timeout(Duration::from_secs(3), async {
        loop {
            if matches!(account.snapshot().phase, Phase::SignedOut) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    server.abort();
}

#[tokio::test]
async fn manual_remote_login_accepts_pasted_callback_url() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(gateway(listener));
    let account = Account::login(
        Entry::Custom(format!("http://{address}/api")),
        "installation".to_owned(),
        LoginMode::Manual,
    );
    let browser_url = timeout(Duration::from_secs(5), async {
        loop {
            let snapshot = account.snapshot();
            if let Some(url) = snapshot.browser_url {
                assert!(snapshot.awaiting_callback);
                assert!(snapshot.manual_callback);
                break url;
            }
            if let Phase::Failed(error) = snapshot.phase {
                panic!("login failed: {error}");
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let parsed = url::Url::parse(&browser_url).unwrap();
    let query = |key: &str| {
        parsed
            .query_pairs()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.into_owned())
            .unwrap()
    };
    let redirect = query("redirect_uri");
    let state = query("state");
    assert_eq!(redirect, format!("http://{address}/dash"));
    account.submit_callback("not a callback");
    timeout(Duration::from_secs(3), async {
        loop {
            if account.snapshot().callback_error.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    account.submit_callback(&format!("{redirect}?code={}&state={state}", "a".repeat(64)));
    let snapshot = timeout(Duration::from_secs(5), async {
        loop {
            let snapshot = account.snapshot();
            match &snapshot.phase {
                Phase::Online => break snapshot,
                Phase::Failed(error) => panic!("online service failed: {error}"),
                _ => tokio::time::sleep(Duration::from_millis(10)).await,
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(snapshot.name, "Test User");
    assert_eq!(snapshot.hosts.len(), 1);
    assert!(!snapshot.awaiting_callback);
    account.logout();
    server.abort();
}

#[tokio::test]
async fn bare_custom_origin_resolves_default_api_prefix() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(gateway(listener));
    let center = resolve_center(&Entry::Custom(format!("http://{address}")))
        .await
        .unwrap();
    assert_eq!(center, format!("http://{address}/api"));
    server.abort();
}

#[test]
fn callback_input_accepts_full_url_and_query() {
    let state = "expected";
    let code = "a".repeat(64);
    let full = format!("https://aitapp.cn/dash?code={code}&state={state}");
    assert!(matches!(
        auth::callback_input(&full, state),
        Some(auth::Callback::Code(_))
    ));
    let query = format!("?code={code}&state={state}");
    assert!(matches!(
        auth::callback_input(&query, state),
        Some(auth::Callback::Code(_))
    ));
    assert!(auth::callback_input(&full, "wrong").is_none());
    assert!(auth::callback_input("not a callback", state).is_none());
}

#[test]
fn service_canonicalization() {
    assert_eq!(
        normalize("https://host.invalid/api/").unwrap(),
        "https://host.invalid/api"
    );
    assert_eq!(
        normalize("https://dash.ait-app.com:8443/api").unwrap(),
        DEFAULT_CENTER
    );
    assert_eq!(
        normalize("https://aitapp.cn:8443/api").unwrap(),
        DEFAULT_CENTER
    );
    assert!(normalize("http://localhost:8080/api").is_ok());
    for invalid in [
        "http://10.0.0.1/",
        "https://user:pass@host",
        "file:///tmp",
        "https://host/?token=bad",
    ] {
        assert!(normalize(invalid).is_err(), "{invalid}");
    }
}

#[test]
fn callback_matches_one_sign_in() {
    let path = format!("/auth/callback?code={}&state=expected", "a".repeat(64));
    assert!(matches!(
        auth::callback(&path, "expected"),
        Some(auth::Callback::Code(_))
    ));
    assert!(matches!(
        auth::callback("/auth/callback?state=expected&error=declined", "expected"),
        Some(auth::Callback::Denied(_))
    ));
    for bad in [
        path.replace("expected", "wrong"),
        format!("{path}&state=expected"),
        format!("{path}&error=expired"),
        path.replace("callback", "other"),
        format!("{path}#fragment"),
    ] {
        assert!(auth::callback(&bad, "expected").is_none(), "{bad}");
    }
}

#[test]
fn hub_codec_enforces_bounds() {
    let header = serde_json::json!({"t":"msg","seq":1,"s":"a","pt":"binary"});
    let bytes = hub::encode(&header, &[0, 255, 1]).unwrap().into_data();
    let (decoded, data) = hub::decode(&bytes).unwrap();
    assert_eq!(decoded, header);
    assert_eq!(data, [0, 255, 1]);
    assert!(hub::decode(&[1]).is_err());
    assert!(hub::decode(&[0, 2, 0]).is_err());
    assert!(hub::encode(&header, &vec![0; 1024 * 1024 + 1]).is_err());
}

#[test]
fn stored_session_roundtrip_permissions_and_expiry() {
    let dir = std::env::temp_dir().join(format!("ait-tui-session-test-{}", uuid::Uuid::new_v4()));
    let path = dir.join("online-session.json");
    let session = StoredSession {
        center: "https://aitapp.cn/api".to_owned(),
        token: "test-token".to_owned(),
        expires_at_unix: 2_000_000_000,
        display_name: "Test User".to_owned(),
        account_expires_at: None,
        installation: "installation".to_owned(),
        registration: uuid::Uuid::new_v4().to_string(),
    };
    save_stored_session_at(&path, &session).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "session file must be owner-only");
    }
    assert_eq!(
        load_stored_session_at(&path, 1_700_000_000),
        Some(session.clone())
    );
    // At/after expiry the stored session is dead.
    assert_eq!(load_stored_session_at(&path, 2_000_000_000), None);
    assert!(auth::Access::from_stored(&StoredSession {
        expires_at_unix: 1,
        ..session.clone()
    })
    .is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn stored_session_resumes_without_browser() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(gateway(listener));
    let account = Account::resume(StoredSession {
        center: format!("http://{address}/api"),
        token: "test-token".to_owned(),
        expires_at_unix: now_unix() + 3600,
        display_name: "Test User".to_owned(),
        account_expires_at: None,
        installation: "installation".to_owned(),
        registration: uuid::Uuid::new_v4().to_string(),
    });
    let snapshot = timeout(Duration::from_secs(5), async {
        loop {
            let snapshot = account.snapshot();
            assert!(
                snapshot.browser_url.is_none(),
                "resume must not start a browser sign-in"
            );
            match &snapshot.phase {
                Phase::Online => break snapshot,
                Phase::Failed(error) => panic!("resume failed: {error}"),
                _ => tokio::time::sleep(Duration::from_millis(10)).await,
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(snapshot.name, "Test User");
    assert_eq!(snapshot.hosts.len(), 1);
    assert!(snapshot.hosts[0].online());
    account.logout();
    server.abort();
}

#[tokio::test]
async fn hub_rpc_session_open_accept_and_echo() {
    use crate::online::hub::HubSessionEvent;

    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(gateway(listener));
    let account = Account::login(
        Entry::Custom(format!("http://{address}/api")),
        "installation".to_owned(),
        LoginMode::Local,
    );
    let browser_url = timeout(Duration::from_secs(5), async {
        loop {
            let snapshot = account.snapshot();
            if let Some(url) = snapshot.browser_url {
                break url;
            }
            if let Phase::Failed(error) = snapshot.phase {
                panic!("login failed: {error}");
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let parsed = url::Url::parse(&browser_url).unwrap();
    let query = |key: &str| {
        parsed
            .query_pairs()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.into_owned())
            .unwrap()
    };
    let redirect = query("redirect_uri");
    let state = query("state");
    let callback = reqwest::get(format!("{redirect}?code={}&state={state}", "a".repeat(64)))
        .await
        .unwrap();
    assert_eq!(callback.status(), 200);
    timeout(Duration::from_secs(5), async {
        loop {
            match &account.snapshot().phase {
                Phase::Online => break,
                Phase::Failed(error) => panic!("online service failed: {error}"),
                _ => tokio::time::sleep(Duration::from_millis(10)).await,
            }
        }
    })
    .await
    .unwrap();

    let (handle, mut events) = account
        .open_rpc("node_1", br#"{"type":"hello"}"#.to_vec())
        .await
        .unwrap();
    let first = timeout(Duration::from_secs(5), events.recv())
        .await
        .unwrap()
        .expect("accept event");
    match first {
        HubSessionEvent::Accepted(payload) => {
            let text = String::from_utf8(payload).unwrap();
            assert!(text.contains("srv-remote"), "accept payload: {text}");
        }
        other => panic!("expected Accepted, got {other:?}"),
    }
    let sent = br#"{"type":"request","id":"r1","method":"workspace.list.request","params":{}}"#
        .to_vec();
    handle.send(sent.clone()).await.unwrap();
    let second = timeout(Duration::from_secs(5), events.recv())
        .await
        .unwrap()
        .expect("message event");
    match second {
        HubSessionEvent::Message(payload) => assert_eq!(payload, sent),
        other => panic!("expected Message echo, got {other:?}"),
    }
    handle.close().await;
    account.logout();
    server.abort();
}

#[test]
fn state_secret_is_short_urlsafe_and_login_url_file_roundtrips() {
    let state = auth::state_secret().unwrap();
    assert_eq!(state.len(), 22, "128-bit base64url state must stay short");
    assert!(
        state
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
        "state must be URL-safe: {state}"
    );

    let dir =
        std::env::temp_dir().join(format!("ait-tui-login-url-test-{}", uuid::Uuid::new_v4()));
    let path = dir.join("login-url.txt");
    let url = "https://ait.llj.click/api/v1/auth/authorize?redirect_uri=x&state=Ab3&code_challenge=Zz9";
    save_login_url_at(&path, url).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "login URL file must be owner-only");
    }
    // No trailing newline: piping the file into a clipboard tool must yield
    // exactly the URL.
    assert_eq!(std::fs::read_to_string(&path).unwrap(), url);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn host_online_requires_all_identity_fields() {
    let mut host = Host {
        host_id: "host".into(),
        name: "Workstation".into(),
        platform: Some("linux".into()),
        node_id: Some("node".into()),
        server_id: Some("server".into()),
        instance_id: Some("instance".into()),
        app_version: Some("0.3.21".into()),
        state: "online".into(),
        features: Vec::new(),
    };
    assert!(host.online());
    host.instance_id = None;
    assert!(!host.online());
    host.instance_id = Some("instance".into());
    host.state = "reconnecting".into();
    assert!(!host.online());
}

#[test]
fn expired_node_session_401_is_retryable_not_fatal() {
    assert!(!hub::is_fatal_auth_error(&AccountError::new(
        401,
        "node_session_expired",
        "node session not found or expired",
    )));
    assert!(!hub::is_fatal_auth_error(&AccountError::new(
        401,
        "registration_expired",
        "registration expired",
    )));
    assert!(hub::is_fatal_auth_error(&AccountError::new(
        401,
        "unauthorized",
        "invalid or expired token",
    )));
    assert!(hub::is_fatal_auth_error(&AccountError::new(
        401,
        "request_failed",
        "unauthorized",
    )));
    assert!(!hub::is_fatal_auth_error(&AccountError::new(
        502,
        "hub",
        "Hub link ended.",
    )));
}

#[tokio::test]
async fn subscribe_receives_snapshot_changes() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(gateway(listener));
    let account = Account::login(
        Entry::Custom(format!("http://{address}/api")),
        "installation".to_owned(),
        LoginMode::Local,
    );
    let mut rx = account.subscribe();
    let initial = rx.borrow_and_update().clone();
    assert_eq!(initial.phase, Phase::SigningIn);
    let updated = timeout(Duration::from_secs(5), async {
        loop {
            rx.changed().await.expect("account snapshot change");
            let snapshot = rx.borrow_and_update().clone();
            if snapshot.browser_url.is_some() {
                break snapshot;
            }
            if let Phase::Failed(error) = snapshot.phase {
                panic!("login failed: {error}");
            }
        }
    })
    .await
    .expect("subscribe notification");
    assert_ne!(initial, updated);
    assert!(updated.browser_url.is_some());
    account.logout();
    server.abort();
}
