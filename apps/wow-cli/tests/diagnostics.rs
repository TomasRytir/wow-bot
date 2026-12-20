use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};
use wow_domain::LaneId;
use wow_infra::logging::structured::{
    DiagnosticLogger, DiagnosticStream, MOVEMENT_STEP_REJECTED, diagnostic_path,
};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let parent = fs::canonicalize(std::env::temp_dir()).unwrap();
        let path = parent.join(format!(
            "wowctl-cli-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn cli(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_wowctl"));
        cmd.arg("--home").arg(&self.0);
        cmd
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn success(output: Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn file_count(path: &Path) -> usize {
    fs::read_to_string(path).unwrap_or_default().lines().count()
}

#[test]
fn terminal_rejection_reaches_cli_without_another_record_or_shutdown() {
    let fixture = Fixture::new();
    let lane = LaneId(7);
    let stream = DiagnosticStream::Navigation;
    let log = diagnostic_path(&fixture.0.join("logs"), stream, lane);
    let logger = DiagnosticLogger::new("synthetic-run", [(stream, lane, log.clone())]);
    logger.record(stream, lane, "run_started", json!({}));
    let deadline = Instant::now() + Duration::from_secs(3);
    while file_count(&log) == 0 {
        assert!(Instant::now() < deadline, "first record did not publish");
        std::thread::sleep(Duration::from_millis(10));
    }
    logger.record(stream, lane, "movement_step_selected", json!({}));
    let waiting = fixture
        .cli()
        .args([
            "events",
            "wait",
            "--lane",
            "7",
            "--run",
            "synthetic-run",
            "--type",
            "movement.step_rejected",
            "--timeout",
            "3s",
            "--since",
            "10s",
            "--json",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    logger.record(
        stream,
        lane,
        MOVEMENT_STEP_REJECTED,
        json!({"reason":"NoRoute"}),
    );
    // The logger is still alive and has not processed a flush or any later movement.
    let event = success(waiting.wait_with_output().unwrap());
    assert_eq!(event["record_type"], "movement_step_rejected");
    assert_eq!(event["reason"], "NoRoute");
    assert_eq!(file_count(&log), 3);
    drop(logger);
}

#[test]
fn bundle_does_not_copy_raw_capture_data() {
    let fixture = Fixture::new();
    let lane = LaneId(7);
    let stream = DiagnosticStream::Navigation;
    let logger = DiagnosticLogger::new(
        "synthetic-secret-name",
        [
            (
                stream,
                lane,
                diagnostic_path(&fixture.0.join("logs"), stream, lane),
            ),
            (
                DiagnosticStream::Transition,
                lane,
                diagnostic_path(&fixture.0.join("logs"), DiagnosticStream::Transition, lane),
            ),
        ],
    );
    logger.snapshot(lane, json!({"credential":"synthetic-secret-snapshot"}));
    logger.record(
        stream,
        lane,
        MOVEMENT_STEP_REJECTED,
        json!({"reason":"NoRoute","message":"synthetic-secret-message",
            "chat":"synthetic-secret-chat","packet":[1,2,3],"from":{"x":42}}),
    );
    logger.flush();
    let path = fixture.0.join("bundle");
    let result = success(
        fixture
            .cli()
            .args([
                "debug",
                "bundle",
                "--lane",
                "7",
                "--run",
                "synthetic-secret-name",
                "--output",
            ])
            .arg(&path)
            .output()
            .unwrap(),
    );
    assert_eq!(result["records"], 1);
    assert!(!path.join("snapshot.json").exists());
    for entry in fs::read_dir(&path).unwrap() {
        let body = fs::read_to_string(entry.unwrap().path()).unwrap();
        assert!(!body.contains("synthetic-secret"));
        assert!(!body.contains(r#""packet""#));
        assert!(!body.contains(r#""from""#));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o700
        );
    }
}

#[test]
fn unsupported_offline_commands_fail_before_socket_use() {
    let fixture = Fixture::new();
    for args in [
        &["bot", "pause", "example", "--fields", "missing"][..],
        &["config", "diff", "--offline", "--config", "missing.toml"][..],
    ] {
        let result = fixture.cli().args(args).output().unwrap();
        assert_eq!(result.status.code(), Some(2));
        assert!(result.stdout.is_empty());
        let error: Value = serde_json::from_slice(&result.stderr).unwrap();
        assert_eq!(error["error"]["code"], "invalid_arguments");
    }
}

#[test]
fn requested_schema_is_distinct_and_unknown_topic_errors() {
    let fixture = Fixture::new();
    let result = success(
        fixture
            .cli()
            .args(["schema", "navigation.step_rejected", "--json"])
            .output()
            .unwrap(),
    );
    assert!(
        result["fields"]
            .as_array()
            .unwrap()
            .contains(&json!("reason"))
    );
    assert_eq!(
        fixture
            .cli()
            .args(["schema", "unsupported", "--json"])
            .output()
            .unwrap()
            .status
            .code(),
        Some(2)
    );
}

#[cfg(unix)]
#[test]
fn binary_reads_live_snapshot_from_synthetic_supervisor_socket() {
    use std::{
        io::{Read, Write},
        os::unix::{fs::DirBuilderExt, net::UnixListener},
    };
    use wow_infra::logging::structured::diagnostic_snapshot_path;

    let home = Fixture::new();
    // macOS has a 104-byte sun_path. The dedicated fixture uses a short
    // absolute temporary location even if TMPDIR points inside /var/folders.
    let base = PathBuf::from("/private/tmp");
    let base = if base.exists() {
        base
    } else {
        fs::canonicalize("/tmp").unwrap()
    };
    let short = Fixture(
        base.join(home.0.file_name().unwrap())
            .with_extension("sock"),
    );
    let dir = short.0.join("state/operator");
    fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(&dir)
        .unwrap();
    let listener = UnixListener::bind(dir.join("ctl")).unwrap();
    let lane = LaneId(7);
    let path = diagnostic_snapshot_path(&short.0.join("logs"), lane);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        &path,
        serde_json::to_vec(&json!({
            "format_version":1,"run_id":"synthetic","lane":7,"in_world":true,
            "unix_ms":wow_domain::time::Millis::wall_clock_now().0,
            "navigation":{"route":null},"character":{"level":4}
        }))
        .unwrap(),
    )
    .unwrap();
    let fake = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let mut request = String::new();
        socket.read_to_string(&mut request).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&request).unwrap(),
            json!({"version":1,"operation":"status","selector":"synthetic"})
        );
        socket
            .write_all(br#"{"version":1,"run_id":"synthetic","lane":7,"lanes":[7]}"#)
            .unwrap();
    });
    let selected = success(
        short
            .cli()
            .args([
                "bot",
                "snapshot",
                "synthetic",
                "--include",
                "navigation",
                "--json",
            ])
            .output()
            .unwrap(),
    );
    fake.join().unwrap();
    assert_eq!(selected["lane"], 7);
    assert_eq!(selected["run_id"], "synthetic");
    assert_eq!(selected["offline"], false);
    assert_eq!(selected["navigation"], json!({"route":null}));
    assert!(selected.get("character").is_none());
}
