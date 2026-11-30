//! Loopback tests exercise the official updater, including its signature verifier.

use std::time::Duration;

use serde_json::json;
use tauri::test::{mock_builder, mock_context, noop_assets};
use tauri_plugin_updater::UpdaterExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const PAYLOAD: &[u8] = b"Synthetic OrbitSwitch updater test payload\n";
const PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEM4NERFQjBBQzUwODVFOTEKUldTUlhnakZDdXROeUs4RDlOcFVodHNvNzJvTi9ONjRsTHZCNVpMdCsrUzBUaXJyVXF2STZSbjUK";
const SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVTUlhnakZDdXROeUJCb0htRzNhTHFyNEl0b2NmazEyTlZZS3h5WkhSenZJZ2FpdTN1eWFNSXlmUkhsWEVJZ1ZXQmJpdHh4U1NQNmxNSm9jUlV3MVlraVpubEc2VHJrZ2cwPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzkyOTI3MjM2CWZpbGU6cGF5bG9hZAl2ZXJzaW9uOjk5LjAuMAovTExwNnBveGRnSllwOCtGRkJzMk1MYjVpL2xLQ2RLajRBdUo5YU44eHRZVVJBdDZwN2R0ZTExWWEvZHFxd3VCSVlqdXJVcW5aWW9wdXNQR3QvdTVDQT09Cg==";

struct Server {
    endpoint: url::Url,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Server {
    async fn with_artifact(version: &str, payload: &[u8], status: &str, signature: &str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint: url::Url = format!("http://{}/latest.json", listener.local_addr().unwrap())
            .parse()
            .unwrap();
        let artifact = json!({ "url": endpoint.join("package").unwrap(), "signature": signature });
        let manifest = json!({
            "version": version,
            "notes": "Synthetic release notes",
            "platforms": {
                "darwin-aarch64": artifact, "darwin-x86_64": artifact,
                "windows-x86_64": artifact,
            },
        })
        .to_string();
        let payload = payload.to_vec();
        let status = status.to_owned();
        let task = tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut request = [0; 4096];
                let read = stream.read(&mut request).await.unwrap();
                let is_manifest =
                    String::from_utf8_lossy(&request[..read]).starts_with("GET /latest.json ");
                let body = if is_manifest {
                    manifest.as_bytes()
                } else {
                    &payload
                };
                let header = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                stream.write_all(header.as_bytes()).await.unwrap();
                stream.write_all(body).await.unwrap();
            }
        });
        Self { endpoint, task }
    }

    async fn new(version: &str, payload: &[u8], status: &str) -> Self {
        Self::with_artifact(version, payload, status, SIGNATURE).await
    }

    async fn check(&self) -> tauri_plugin_updater::Result<Option<tauri_plugin_updater::Update>> {
        self.check_at(PUBLIC_KEY, None, None).await
    }

    async fn check_at(
        &self,
        pubkey: &str,
        target: Option<&str>,
        executable: Option<&std::path::Path>,
    ) -> tauri_plugin_updater::Result<Option<tauri_plugin_updater::Update>> {
        let mut context = mock_context(noop_assets());
        context.config_mut().plugins.0.insert(
            "updater".into(),
            json!({ "pubkey": pubkey, "requireSignedVersion": true }),
        );
        context.package_info_mut().version = env!("CARGO_PKG_VERSION").parse().unwrap();
        let app = mock_builder()
            .plugin(tauri_plugin_updater::Builder::new().build())
            .build(context)
            .unwrap();
        let mut builder = app.updater_builder();
        if let Some(target) = target {
            builder = builder.target(target);
        }
        if let Some(executable) = executable {
            builder = builder.executable_path(executable);
        }
        builder
            .endpoints(vec![self.endpoint.clone()])?
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()?
            .check()
            .await
    }
}

#[tokio::test]
async fn valid_signed_download_reports_notes_and_progress() {
    let server = Server::new("99.0.0", PAYLOAD, "200 OK").await;
    let update = server.check().await.unwrap().unwrap();
    assert_eq!(update.body.as_deref(), Some("Synthetic release notes"));
    let mut downloaded = 0;
    let bytes = update
        .download(|n, _| downloaded += n, || {})
        .await
        .unwrap();
    assert_eq!(bytes, PAYLOAD);
    assert_eq!(downloaded, PAYLOAD.len());
}

#[tokio::test]
async fn tampered_payload_and_mismatched_signed_version_are_rejected() {
    let server = Server::new("99.0.0", b"tampered", "200 OK").await;
    let update = server.check().await.unwrap().unwrap();
    assert!(update.download(|_, _| {}, || {}).await.is_err());

    let server = Server::new("99.0.1", PAYLOAD, "200 OK").await;
    let update = server.check().await.unwrap().unwrap();
    assert!(update.download(|_, _| {}, || {}).await.is_err());
}

#[tokio::test]
async fn current_and_older_releases_are_not_offered_and_http_failure_is_an_error() {
    for version in [env!("CARGO_PKG_VERSION"), "0.0.1"] {
        let server = Server::new(version, PAYLOAD, "200 OK").await;
        assert!(server.check().await.unwrap().is_none());
    }
    let server = Server::new("99.0.0", PAYLOAD, "404 Not Found").await;
    assert!(server.check().await.is_err());
}

#[test]
fn production_configuration_requires_https_and_version_bound_signatures() {
    let config: serde_json::Value =
        serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
    let updater: tauri_plugin_updater::Config =
        serde_json::from_value(config["plugins"]["updater"].clone()).unwrap();
    assert!(updater.require_signed_version);
    assert!(!updater.allow_downgrades);
    assert!(!updater.dangerous_accept_invalid_certs);
    assert!(!updater.dangerous_insecure_transport_protocol);
    assert_eq!(
        updater.endpoints,
        [
            "https://github.com/maycomayko/agyflip/releases/latest/download/latest.json"
                .parse::<url::Url>()
                .unwrap()
        ]
    );
}

#[cfg(target_os = "macos")]
#[test]
fn unbundled_executables_cannot_replace_their_build_directory() {
    assert!(!crate::updater::is_macos_bundle(std::path::Path::new(
        "target/debug/agyflip"
    )));
    assert!(!crate::updater::is_macos_bundle(std::path::Path::new(
        "build/Contents/MacOS/agyflip"
    )));
    assert!(crate::updater::is_macos_bundle(std::path::Path::new(
        "AgyFlip.app/Contents/MacOS/agyflip"
    )));
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn macos_installer_replaces_only_an_isolated_test_bundle() {
    use base64::Engine;
    const ARCHIVE_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEYxQTI5MTk1OEU5NDNERDkKUldUWlBaU09sWkdpOFZWZm02K0NpeGttRnNIYThMMVpaKzJKTnFScDBPNU1hK2FzdlJEZHJFNTcK";
    const ARCHIVE_SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUWlBaU09sWkdpOFFIQ2phZndycmNidlBOSVg1ajQrUC9EQ0FFaTBPeDJZbHd3Z1lCY3piTTA3TFdmMWgrRHhQN3hWc0VyYUZiWGd3bnJhUjFNc09GTktUaG1YVmJpQXdZPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzkyOTI3MjQ5CWZpbGU6dXBkYXRlZC5hcHAudGFyLmd6CXZlcnNpb246OTkuMC4wCnBienVSQUovWnhzOEMyOGFjemxjZTZEdEtBQkVtQ1k5QlZtR1lyVXNTc0pFVCtSM2tqRDZwV2xHNW1Gdmh0M0VUalhNYWtjRFIrZkhvZTBCSlJCaUF3PT0K";
    const ARCHIVE: &str = "H4sICBDm3WoA/3VwZGF0ZWQuYXBwLnRhcgDt0jEOwjAMheEeJScgKVLgAMyoQ0+QppHaJY0aV4jbk3ZBYgF1AIb/W2zZw/PgZu5GaW+j+OHgUtKXKUqIkvXV+abV07rO27razRRna7davFZjjvbZr/P6ZGpTKbM/8nNLFjeX+G9k/aF8jzIEGb1aUu8k9Kp8wa+PAgAAAAAAAAAAAAAAAAC89QDBlMFIACgAAA==";
    let root = tempfile::tempdir().unwrap();
    let executable = root
        .path()
        .join("OrbitSwitch.app/Contents/MacOS/orbitswitch");
    std::fs::create_dir_all(executable.parent().unwrap()).unwrap();
    std::fs::write(&executable, b"synthetic old app").unwrap();
    let account_file = root.path().join("accounts.json");
    std::fs::write(&account_file, b"synthetic account data").unwrap();

    let server = Server::new("99.0.0", PAYLOAD, "200 OK").await;
    let invalid = server
        .check_at(PUBLIC_KEY, None, Some(&executable))
        .await
        .unwrap()
        .unwrap();
    let bytes = invalid.download(|_, _| {}, || {}).await.unwrap();
    assert!(invalid.install(bytes).is_err());
    assert_eq!(std::fs::read(&executable).unwrap(), b"synthetic old app");

    let archive = base64::engine::general_purpose::STANDARD
        .decode(ARCHIVE)
        .unwrap();
    let server = Server::with_artifact("99.0.0", &archive, "200 OK", ARCHIVE_SIGNATURE).await;
    let update = server
        .check_at(ARCHIVE_KEY, None, Some(&executable))
        .await
        .unwrap()
        .unwrap();
    let bytes = update.download(|_, _| {}, || {}).await.unwrap();
    update.install(bytes).unwrap();
    assert_eq!(
        std::fs::read(&executable).unwrap(),
        b"synthetic updated app"
    );
    assert_eq!(
        std::fs::read(&account_file).unwrap(),
        b"synthetic account data"
    );
}
