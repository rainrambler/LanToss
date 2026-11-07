//! End-to-end test: two real servers, mutual TLS, local UI APIs and a file.

use std::net::SocketAddr;
use std::path::Path;
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use lantoss::config::{AppPaths, Settings};
use lantoss::http::{self, ServerHandle, ServerOptions};
use lantoss::tls::CertMaterial;

struct Instance {
    handle: ServerHandle,
    #[allow(dead_code)]
    temp: tempfile::TempDir,
}

impl Instance {
    async fn start(alias: &str) -> Self {
        let temp = tempfile::tempdir().expect("tempdir");
        let config = temp.path().join("config");
        let downloads = temp.path().join("downloads");
        let paths = AppPaths::discover(Some(config)).expect("paths");
        let cert = CertMaterial::load_or_create(&paths, "127.0.0.1".parse().unwrap())
            .expect("certificate");
        let settings = Settings {
            alias: alias.to_string(),
            port: 0,
            ui_port: 0,
            download_dir: downloads,
            auto_accept_trusted: false,
            open_folder_on_complete: false,
            discovery: false,
            ..Settings::default()
        };
        let handle = http::start(ServerOptions {
            paths,
            settings,
            cert,
            device_id: uuid::Uuid::new_v4().to_string(),
            local_ip: "127.0.0.1".parse().unwrap(),
            discovery: false,
        })
        .await
        .expect("server starts");
        Self { handle, temp }
    }

    async fn state(&self) -> Value {
        let (status, body) = local_request(
            self.handle.ui_addr,
            "GET",
            "/api/state",
            &self.handle.ui_token,
            &[],
            None,
        )
        .await;
        assert_eq!(status, 200, "state: {}", String::from_utf8_lossy(&body));
        serde_json::from_slice(&body).expect("state json")
    }

    async fn post(&self, path: &str, body: Value) -> Value {
        let data = serde_json::to_vec(&body).unwrap();
        let (status, response) = local_request(
            self.handle.ui_addr,
            "POST",
            path,
            &self.handle.ui_token,
            &data,
            Some("application/json"),
        )
        .await;
        assert!(
            (200..300).contains(&status),
            "POST {path}: {} {}",
            status,
            String::from_utf8_lossy(&response)
        );
        if response.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&response).expect("json response")
        }
    }

    async fn put_file(&self, path: &str, data: &[u8]) {
        let (status, response) = local_request(
            self.handle.ui_addr,
            "PUT",
            path,
            &self.handle.ui_token,
            data,
            Some("application/octet-stream"),
        )
        .await;
        assert_eq!(
            status,
            200,
            "PUT {path}: {}",
            String::from_utf8_lossy(&response)
        );
    }

    async fn wait_for(&self, id: &str, statuses: &[&str]) -> Value {
        for _ in 0..120 {
            let snapshot = self.state().await;
            if let Some(transfer) = snapshot["transfers"]
                .as_array()
                .and_then(|list| list.iter().find(|t| t["id"] == id))
            {
                let status = transfer["status"].as_str().unwrap_or("");
                if statuses.contains(&status) {
                    return transfer.clone();
                }
            }
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
        panic!("transfer {id} did not reach {statuses:?}");
    }

    async fn get_json(&self, path: &str) -> Value {
        let (status, body) = local_request(
            self.handle.ui_addr,
            "GET",
            path,
            &self.handle.ui_token,
            &[],
            None,
        )
        .await;
        assert_eq!(
            status,
            200,
            "GET {path}: {}",
            String::from_utf8_lossy(&body)
        );
        serde_json::from_slice(&body).expect("json response")
    }
}

async fn local_request(
    addr: SocketAddr,
    method: &str,
    path: &str,
    token: &str,
    body: &[u8],
    content_type: Option<&str>,
) -> (u16, Vec<u8>) {
    let mut stream = TcpStream::connect(addr).await.expect("connect local API");
    let content_type = content_type.unwrap_or("application/octet-stream");
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\nX-LanToss-Token: {token}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    stream.write_all(body).await.unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).await.unwrap();

    let split = response
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .expect("HTTP header terminator");
    let headers = String::from_utf8_lossy(&response[..split]);
    let status = headers
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse::<u16>().ok())
        .expect("status code");
    (status, response[split + 4..].to_vec())
}

fn find_file(root: &Path, name: &str) -> std::path::PathBuf {
    walkdir::WalkDir::new(root)
        .into_iter()
        .filter_map(Result::ok)
        .find(|entry| entry.file_type().is_file() && entry.file_name() == name)
        .map(|entry| entry.into_path())
        .unwrap_or_else(|| panic!("saved file {name} not found under {}", root.display()))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_instances_transfer_a_file_over_mutual_tls() {
    let a = Instance::start("Test-A").await;
    let b = Instance::start("Test-B").await;

    let b_device = b.state().await["device"].clone();
    let b_id = b_device["id"].as_str().unwrap().to_string();
    let b_port = b.handle.api_addr.port();

    let added = a
        .post(
            "/api/peers",
            json!({ "address": format!("127.0.0.1:{b_port}") }),
        )
        .await;
    assert_eq!(added["peer"]["id"], b_id);
    assert_eq!(added["peer"]["online"], true);

    let contents = b"hello over mutual TLS\nsecond line\n";
    let created = a
        .post(
            "/api/outgoing",
            json!({
                "peerId": b_id,
                "files": [{
                    "name": "hello.txt",
                    "relativePath": "folder/hello.txt",
                    "size": contents.len(),
                    "mime": "text/plain"
                }],
                "message": "integration test"
            }),
        )
        .await;
    let transfer_id = created["transfer"]["id"].as_str().unwrap().to_string();

    let incoming = b.wait_for(&transfer_id, &["pending"]).await;
    assert_eq!(incoming["peerAlias"], "Test-A");
    b.post(
        &format!("/api/incoming/{transfer_id}/accept"),
        json!({ "trust": true }),
    )
    .await;

    a.wait_for(&transfer_id, &["accepted"]).await;
    a.put_file(&format!("/api/outgoing/{transfer_id}/files/0"), contents)
        .await;
    let complete = a
        .post(&format!("/api/outgoing/{transfer_id}/complete"), json!({}))
        .await;
    assert_eq!(complete["transfer"]["status"], "completed");

    let completed = b.wait_for(&transfer_id, &["completed"]).await;
    let save_dir = completed["saveDir"].as_str().expect("save dir");
    let saved = find_file(Path::new(save_dir), "hello.txt");
    assert_eq!(std::fs::read(&saved).unwrap(), contents);
    assert_eq!(saved.parent().unwrap().file_name().unwrap(), "folder");

    let snapshot = a.state().await;
    let peer = snapshot["peers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|peer| peer["id"] == b_id)
        .unwrap();
    assert_eq!(peer["trusted"], false);
    let b_snapshot = b.state().await;
    let trusted = b_snapshot["peers"]
        .as_array()
        .unwrap()
        .iter()
        .any(|peer| peer["alias"] == "Test-A" && peer["trusted"] == true);
    assert!(trusted, "receiving side should remember the trust checkbox");

    // Second transfer from the now-trusted peer should be accepted without a
    // pending confirmation: trusting a device also turns on auto-accept, so no
    // explicit settings change is needed here.
    let b_settings = b.state().await["settings"].clone();
    assert_eq!(
        b_settings["autoAcceptTrusted"], true,
        "勾选信任后应同时打开自动接收开关"
    );
    let contents2 = b"auto accepted\n";
    let created = a
        .post(
            "/api/outgoing",
            json!({
                "peerId": b_id,
                "files": [
                    {
                        "name": "auto.txt",
                        "relativePath": "auto.txt",
                        "size": contents2.len()
                    },
                    {
                        "name": "empty.bin",
                        "relativePath": "empty.bin",
                        "size": 0
                    }
                ]
            }),
        )
        .await;
    let second_id = created["transfer"]["id"].as_str().unwrap().to_string();
    b.wait_for(&second_id, &["accepted"]).await;
    a.wait_for(&second_id, &["accepted"]).await;
    a.put_file(&format!("/api/outgoing/{second_id}/files/0"), contents2)
        .await;
    a.put_file(&format!("/api/outgoing/{second_id}/files/1"), b"")
        .await;
    a.post(&format!("/api/outgoing/{second_id}/complete"), json!({}))
        .await;
    let completed = b.wait_for(&second_id, &["completed"]).await;
    let save_dir = Path::new(completed["saveDir"].as_str().unwrap());
    let saved = find_file(save_dir, "auto.txt");
    assert_eq!(std::fs::read(saved).unwrap(), contents2);
    let empty = find_file(save_dir, "empty.bin");
    assert_eq!(std::fs::metadata(empty).unwrap().len(), 0);

    a.handle.shutdown().await;
    b.handle.shutdown().await;
}

/// A text message is a one-file transfer carrying `kind: "text"`; the receiver
/// saves the `.txt` and can read the content back through the local API.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn text_message_is_saved_as_txt_and_readable_on_the_receiver() {
    let a = Instance::start("Text-A").await;
    let b = Instance::start("Text-B").await;

    let b_device = b.state().await["device"].clone();
    let b_id = b_device["id"].as_str().unwrap().to_string();
    let b_port = b.handle.api_addr.port();
    a.post(
        "/api/peers",
        json!({ "address": format!("127.0.0.1:{b_port}") }),
    )
    .await;

    let text = "第一行\n第二行 with <b>tags</b> & emoji 🎉";
    let bytes = text.as_bytes();
    let name = "text-20260101-000000.txt";
    let created = a
        .post(
            "/api/outgoing",
            json!({
                "peerId": b_id,
                "files": [{
                    "name": name,
                    "relativePath": name,
                    "size": bytes.len(),
                    "mime": "text/plain",
                    "kind": "text"
                }]
            }),
        )
        .await;
    let id = created["transfer"]["id"].as_str().unwrap().to_string();
    assert_eq!(created["transfer"]["files"][0]["kind"], "text");

    let pending = b.wait_for(&id, &["pending"]).await;
    assert_eq!(pending["files"][0]["kind"], "text");
    assert_eq!(pending["files"][0]["name"], name);

    b.post(
        &format!("/api/incoming/{id}/accept"),
        json!({ "trust": false }),
    )
    .await;
    a.wait_for(&id, &["accepted"]).await;
    a.put_file(&format!("/api/outgoing/{id}/files/0"), bytes)
        .await;
    a.post(&format!("/api/outgoing/{id}/complete"), json!({}))
        .await;

    let completed = b.wait_for(&id, &["completed"]).await;
    assert_eq!(completed["files"][0]["kind"], "text");
    let save_dir = Path::new(completed["saveDir"].as_str().unwrap());
    let saved = find_file(save_dir, name);
    assert_eq!(std::fs::read(&saved).unwrap(), bytes);

    let fetched = b.get_json(&format!("/api/incoming/{id}/text")).await;
    assert_eq!(fetched["text"], text);

    a.handle.shutdown().await;
    b.handle.shutdown().await;
}
