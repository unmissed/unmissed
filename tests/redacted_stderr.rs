use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;

use app::redacted_stderr::{forward, redirect};

#[test]
fn log_lines_lose_source_tokens_and_url_paths() {
    let lines = "ERROR request{method=\"POST\" path=\"/in/src_abc123\"}: boom\n\
                 WARN Alert couldn't be sent error=error sending request for url (https://hooks.slack.com/services/T0/B0/secret)\n\
                 INFO Listening on http://0.0.0.0:8000\n";
    let mut out = Vec::new();
    forward(lines.as_bytes(), &mut out);

    let out = String::from_utf8(out).unwrap();
    assert!(!out.contains("src_abc123") && !out.contains("secret"), "{out}");
    assert!(out.contains(r#"path="/in/REDACTED"}: boom"#), "{out}");
    assert!(out.contains("https://hooks.slack.com/REDACTED"), "{out}");
    assert!(out.contains("Listening on http://0.0.0.0:8000\n"), "{out}");
}

#[test]
fn a_redirected_descriptor_writes_redacted_lines_where_it_used_to() {
    let (mut reader, mut writer) = io::pipe().unwrap();
    // SAFETY: `writer` outlives the guard.
    let guard = unsafe { redirect(writer.as_raw_fd()) }.unwrap();

    writer.write_all(b"POST /in/src_abc123 500\n").unwrap();
    writer.write_all(b"no newline at the end").unwrap();
    drop(guard);
    writer.write_all(b"\nafter /in/src_abc123\n").unwrap();
    drop(writer);

    let mut out = String::new();
    reader.read_to_string(&mut out).unwrap();
    assert_eq!(
        out,
        "POST /in/REDACTED 500\nno newline at the end\nafter /in/src_abc123\n"
    );
}

#[test]
fn json_log_lines_still_parse_after_redaction() {
    let record = serde_json::json!({
        "message": "Alert couldn't be sent to \"https://hooks.slack.com/services/T0/B0/secret\"",
        "path": "/in/src_abc123",
    });
    let mut out = Vec::new();
    forward(format!("{record}\n").as_bytes(), &mut out);

    let redacted: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(
        redacted["message"],
        "Alert couldn't be sent to \"https://hooks.slack.com/REDACTED\""
    );
    assert_eq!(redacted["path"], "/in/REDACTED");
}
