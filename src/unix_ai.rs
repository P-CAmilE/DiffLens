//! Send requests through curl on Unix. Ignore curlrc and disable URL expansion.
use std::io::{Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use difflens_ui::ai_api::{
    ANSWER_LIMIT, ANSWER_SECONDS, CONNECT_SECONDS, HttpPost, PostError, PostRequest,
};
use difflens_ui::core::diff::{scratch_directory, unique_name};
use difflens_ui::core::git::CancelToken;

// MARK: - The request

/// Sends requests with curl; None when the system has none.
pub fn http_post() -> Option<HttpPost> {
    let curl = std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join("curl"))
        .find(|p| {
            std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })?;
    Some(Arc::new(move |request, cancel| {
        post(&curl, request, cancel)
    }))
}

/// Only these words are on curl's command line, which every user of the computer can read: everything else, the key
/// among it, goes to its standard input.
const ARGUMENTS: [&str; 6] = [
    "--disable",
    "--globoff",
    "--silent",
    "--show-error",
    "--config",
    "-",
];

/// What curl reads: where to, the headers, and the file with the body. With no `location`, it follows no redirect.
fn config(request: &PostRequest, body: &Path) -> String {
    let quoted = |text: &str| format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""));
    let mut lines = vec![
        format!("url = {}", quoted(&request.url.text())),
        "header = \"Content-Type: application/json\"".into(),
        "header = \"Accept: application/json\"".into(),
        // Without this, older versions wait a second for a go-ahead that many services never send.
        "header = \"Expect:\"".into(),
        format!("user-agent = \"DiffLens/{}\"", env!("CARGO_PKG_VERSION")),
        format!("data-binary = {}", quoted(&format!("@{}", body.display()))),
        format!("connect-timeout = {CONNECT_SECONDS}"),
        format!("max-time = {ANSWER_SECONDS}"),
        format!("max-filesize = {ANSWER_LIMIT}"),
        // Whatever the user's own .curlrc says.
        "no-location".into(),
        "no-include".into(),
        "no-fail".into(),
        "write-out = \"\\n%{http_code}\"".into(),
    ];
    if let Some(key) = &request.key {
        lines.push(format!(
            "header = {}",
            quoted(&format!("Authorization: Bearer {}", key.expose()))
        ));
    }
    if request.url.is_loopback() {
        lines.push("noproxy = \"*\"".into());
    }
    lines.join("\n") + "\n"
}

/// A file that goes when this does.
struct Temporary(PathBuf);

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Creates a file only the user can read.
pub(crate) fn private_file(path: &Path) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}

fn post(
    curl: &Path,
    request: &PostRequest,
    cancel: &CancelToken,
) -> Result<(u16, Vec<u8>), PostError> {
    let other = |e: std::io::Error| PostError::Other(e.to_string());
    let folder = scratch_directory();
    std::fs::create_dir_all(folder).map_err(other)?;
    let body = Temporary(folder.join(format!("ai-{}", unique_name())));
    private_file(&body.0)
        .and_then(|mut f| f.write_all(&request.body))
        .map_err(other)?;
    let mut command = Command::new(curl);
    command.args(ARGUMENTS);
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(other)?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(config(request, &body.0).as_bytes());
    }
    let reader = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(p) = pipe {
                let _ = p.take(ANSWER_LIMIT as u64 + 1024).read_to_end(&mut buf);
            }
            buf
        })
    };
    let out = reader(
        child
            .stdout
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
    );
    let err = reader(
        child
            .stderr
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
    );
    let status = loop {
        if cancel.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(PostError::Cancelled);
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(e) => return Err(other(e)),
        }
    };
    let mut answer = out.join().unwrap_or_default();
    let said = String::from_utf8_lossy(&err.join().unwrap_or_default()).into_owned();
    if !status.success() {
        return Err(match status.code() {
            Some(6) => PostError::Host,
            Some(7) => PostError::Connect,
            Some(28) => PostError::Timeout,
            Some(35 | 51 | 58 | 59 | 60 | 77 | 80 | 83 | 90 | 91) => PostError::Secure,
            code => {
                // Its own line only: a .curlrc that asks for more may have it print the request too.
                let line = said
                    .lines()
                    .find(|line| line.starts_with("curl: "))
                    .map(str::to_string);
                PostError::Other(line.unwrap_or_else(|| format!("curl: {}", code.unwrap_or(-1))))
            }
        });
    }
    // The status code follows the body, on a line of its own.
    let line = answer.iter().rposition(|b| *b == b'\n').unwrap_or(0);
    let code = std::str::from_utf8(&answer[line..])
        .ok()
        .and_then(|t| t.trim().parse::<u16>().ok());
    answer.truncate(line);
    code.map(|code| (code, answer))
        .ok_or_else(|| PostError::Other("curl gave no status".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock_service;
    use difflens_ui::ai_api::{ApiKey, chat_url};

    #[test]
    fn curl_asks_a_service_and_reads_every_answer() {
        mock_service::check(&http_post().expect("curl"));
    }

    #[test]
    fn the_key_is_not_on_the_command_line_and_the_body_does_not_stay() {
        // A stand-in for curl that writes down what it was given, and whether the body was there for others to read.
        let dir = tempfile::tempdir().unwrap();
        let curl = dir.path().join("curl");
        let script = format!(
            "#!/bin/sh\necho \"$@\" > '{0}/args'\ncat > '{0}/config'\nbody=$(sed -n 's/^data-binary = \"@\\(.*\\)\"$/\\1/p' '{0}/config')\n\
             ls -l \"$body\" > '{0}/mode'\ncp \"$body\" '{0}/body'\nprintf '{{}}\\n200'\n",
            dir.path().display()
        );
        std::fs::write(&curl, script).unwrap();
        std::fs::set_permissions(&curl, std::fs::Permissions::from_mode(0o755)).unwrap();
        let request = PostRequest {
            url: chat_url("https://api.example.com/v1").unwrap(),
            key: ApiKey::new(r#"sk-"te\st"#),
            body: b"{\"a\":\"\\n\"}".to_vec(),
        };
        assert_eq!(
            post(&curl, &request, &CancelToken::new()),
            Ok((200, b"{}".to_vec()))
        );
        let read = |name: &str| std::fs::read_to_string(dir.path().join(name)).unwrap();
        assert_eq!(
            read("args").trim(),
            "--disable --globoff --silent --show-error --config -"
        );
        let config = read("config");
        assert!(
            config.contains(r#"header = "Authorization: Bearer sk-\"te\\st""#),
            "{config}"
        );
        assert!(
            config.contains("url = \"https://api.example.com/v1/chat/completions\"")
                && !config.contains("noproxy")
        );
        assert_eq!(read("body"), "{\"a\":\"\\n\"}");
        assert!(read("mode").starts_with("-rw-------"), "{}", read("mode"));
        let body = config
            .lines()
            .find_map(|l| l.strip_prefix("data-binary = \"@"))
            .unwrap()
            .trim_end_matches('"')
            .to_string();
        assert!(!Path::new(&body).exists());
    }
}
