use regex::Regex;
use std::{
    io::{BufRead, BufReader, Read},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::{Duration, Instant},
};
use thiserror::Error;

/// A running Cloudflare Quick Tunnel.
///
/// The tunnel is deliberately a separate process: LocalWorkspace does not embed
/// cloudflared, manage Cloudflare credentials, or create persistent tunnel
/// configuration. Dropping this handle terminates the child process.
pub struct CloudflareQuickTunnel {
    child: Child,
    public_url: String,
}

#[derive(Debug, Error)]
pub enum TunnelError {
    #[error("invalid tunnel origin: {0}")]
    InvalidOrigin(String),
    #[error("could not start cloudflared: {0}")]
    Spawn(#[source] std::io::Error),
    #[error("cloudflared exited before publishing a tunnel URL (status: {0})")]
    Exited(String),
    #[error("timed out waiting for a trycloudflare.com URL")]
    Timeout,
    #[error("failed while reading cloudflared output: {0}")]
    Output(#[source] std::io::Error),
}

impl CloudflareQuickTunnel {
    /// Starts the cloudflared tunnel command and waits for its ephemeral URL.
    ///
    /// Origin must be an HTTP(S) URL without credentials or whitespace, e.g.
    /// http://127.0.0.1:8765. The cloudflared executable must be on PATH.
    pub fn start(origin: &str, timeout: Duration) -> Result<Self, TunnelError> {
        if !valid_origin(origin) {
            return Err(TunnelError::InvalidOrigin(origin.to_owned()));
        }

        let mut child = Command::new("cloudflared")
            .args(["tunnel", "--no-autoupdate", "--url", origin])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(TunnelError::Spawn)?;

        let stdout = child.stdout.take().expect("piped stdout");
        let stderr = child.stderr.take().expect("piped stderr");
        let (tx, rx) = mpsc::channel::<Result<String, std::io::Error>>();
        spawn_output_reader(stdout, tx.clone());
        spawn_output_reader(stderr, tx.clone());
        drop(tx);

        let deadline = Instant::now() + timeout;
        loop {
            if let Some(status) = child.try_wait().map_err(TunnelError::Output)? {
                return Err(TunnelError::Exited(status.to_string()));
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                let _ = child.kill();
                let _ = child.wait();
                return Err(TunnelError::Timeout);
            }
            match rx.recv_timeout(remaining.min(Duration::from_millis(200))) {
                Ok(Ok(line)) => {
                    if let Some(url) = find_quick_tunnel_url(&line) {
                        return Ok(Self { child, public_url: url });
                    }
                }
                Ok(Err(error)) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(TunnelError::Output(error));
                }
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => {
                    let status = child.try_wait()
                        .map_err(TunnelError::Output)?
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| "still running without a URL".to_owned());
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(TunnelError::Exited(status));
                }
            }
        }
    }

    /// The public HTTPS URL assigned to this Quick Tunnel.
    pub fn public_url(&self) -> &str {
        &self.public_url
    }

    /// Stops cloudflared. Dropping the handle also stops it.
    pub fn stop(&mut self) -> std::io::Result<()> {
        match self.child.try_wait()? {
            Some(_) => Ok(()),
            None => {
                self.child.kill()?;
                let _ = self.child.wait()?;
                Ok(())
            }
        }
    }
}

impl Drop for CloudflareQuickTunnel {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

fn spawn_output_reader<R>(stream: R, tx: mpsc::Sender<Result<String, std::io::Error>>)
where
    R: Read + Send + 'static,
{
    thread::spawn(move || {
        for line in BufReader::new(stream).lines() {
            match line {
                Ok(line) => {
                    if tx.send(Ok(line)).is_err() {
                        break;
                    }
                }
                Err(error) => {
                    let _ = tx.send(Err(error));
                    break;
                }
            }
        }
    });
}

fn valid_origin(origin: &str) -> bool {
    let Some(rest) = origin.strip_prefix("http://").or_else(|| origin.strip_prefix("https://")) else {
        return false;
    };
    !rest.is_empty()
        && !origin.chars().any(char::is_whitespace)
        && !rest.contains('@')
        && !rest.starts_with('/')
}

fn find_quick_tunnel_url(line: &str) -> Option<String> {
    let pattern = Regex::new(r"https://[a-zA-Z0-9-]+\\.trycloudflare\\.com").ok()?;
    pattern.find(line).map(|found| found.as_str().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_local_http_origins() {
        assert!(valid_origin("http://127.0.0.1:8765"));
        assert!(valid_origin("https://localhost:9443/mcp"));
    }

    #[test]
    fn rejects_unsafe_or_malformed_origins() {
        for value in ["", "ftp://localhost", "http://user@localhost", "http://bad host"] {
            assert!(!valid_origin(value), "accepted {value}");
        }
    }

    #[test]
    fn extracts_only_quick_tunnel_urls() {
        assert_eq!(
            find_quick_tunnel_url("Tunnel created: https://abc-123.trycloudflare.com"),
            Some("https://abc-123.trycloudflare.com".to_owned())
        );
        assert_eq!(find_quick_tunnel_url("connected to Cloudflare"), None);
    }
}
