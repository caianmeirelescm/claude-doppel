//! Running system tools with a timeout and captured output.
//!
//! Every tool is started by absolute path, so a hostile `PATH` cannot substitute it.

use std::ffi::OsStr;
use std::io::Read;
use std::process::{Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use doppel_core::{Error, Result};

pub(crate) const CODESIGN: &str = "/usr/bin/codesign";
pub(crate) const SECURITY: &str = "/usr/bin/security";
pub(crate) const OPENSSL: &str = "/usr/bin/openssl";
pub(crate) const MDFIND: &str = "/usr/bin/mdfind";
pub(crate) const XATTR: &str = "/usr/bin/xattr";
pub(crate) const CP: &str = "/bin/cp";
pub(crate) const OSASCRIPT: &str = "/usr/bin/osascript";
pub(crate) const OPEN: &str = "/usr/bin/open";
pub(crate) const KILLALL: &str = "/usr/bin/killall";
pub(crate) const LSREGISTER: &str = "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";

/// Timeout of quick system tools.
pub(crate) const SHORT: Duration = Duration::from_secs(30);
/// Timeout of tools that walk a whole app bundle (copying, signing, verifying).
pub(crate) const LONG: Duration = Duration::from_secs(600);

/// What a finished tool printed.
#[derive(Debug)]
pub(crate) struct Captured {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl Captured {
    pub fn stdout_text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    pub fn stderr_text(&self) -> String {
        String::from_utf8_lossy(&self.stderr).into_owned()
    }

    /// Both streams, for tools such as `codesign` that report on stderr.
    pub fn combined_text(&self) -> String {
        format!("{}{}", self.stdout_text(), self.stderr_text())
    }
}

/// Runs `program` and waits at most `timeout`; the process is killed when the time is up.
pub(crate) fn run<I, S>(program: &str, args: I, timeout: Duration) -> Result<Captured>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    run_with_input(program, args, None, timeout)
}

/// Like [`run`], feeding `input` to the standard input of the tool (which is closed afterwards).
pub(crate) fn run_with_input<I, S>(
    program: &str,
    args: I,
    input: Option<&[u8]>,
    timeout: Duration,
) -> Result<Captured>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let mut child = Command::new(program)
        .args(args)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| Error::Platform(format!("cannot start {program}: {e}")))?;

    // Feed the input from its own thread too, so a tool that answers before it has read everything cannot block us.
    let feeder = match (input, child.stdin.take()) {
        (Some(bytes), Some(mut stdin)) => {
            let bytes = bytes.to_vec();
            Some(thread::spawn(move || {
                use std::io::Write;
                let _ = stdin.write_all(&bytes);
            }))
        }
        _ => None,
    };

    // Drain both pipes on their own threads so a chatty tool never blocks on a full pipe.
    let stdout = child.stdout.take().map(drain);
    let stderr = child.stderr.take().map(drain);

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Error::Platform(format!(
                    "{program} did not finish within {} seconds",
                    timeout.as_secs()
                )));
            }
            Ok(None) => thread::sleep(Duration::from_millis(15)),
            Err(e) => return Err(Error::Platform(format!("waiting for {program}: {e}"))),
        }
    };
    if let Some(feeder) = feeder {
        let _ = feeder.join();
    }
    Ok(Captured {
        status,
        stdout: stdout.map(join_bytes).unwrap_or_default(),
        stderr: stderr.map(join_bytes).unwrap_or_default(),
    })
}

/// Like [`run`], but a non-zero exit becomes an error that quotes what the tool said.
pub(crate) fn run_ok<I, S>(
    what: &str,
    program: &str,
    args: I,
    timeout: Duration,
) -> Result<Captured>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let out = run(program, args, timeout)?;
    if out.status.success() {
        Ok(out)
    } else {
        Err(Error::Platform(format!(
            "{what} failed ({}): {}",
            out.status,
            tail(&out.combined_text())
        )))
    }
}

fn drain<R: Read + Send + 'static>(mut reader: R) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = reader.read_to_end(&mut buf);
        buf
    })
}

fn join_bytes(handle: thread::JoinHandle<Vec<u8>>) -> Vec<u8> {
    handle.join().unwrap_or_default()
}

/// The last lines of a tool's output, enough for an error message.
fn tail(text: &str) -> String {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let start = lines.len().saturating_sub(6);
    lines[start..].join(" | ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captures_output_and_status() {
        let out = run("/bin/echo", ["hello"], SHORT).unwrap();
        assert!(out.status.success());
        assert_eq!(out.stdout_text().trim(), "hello");
    }

    #[test]
    fn input_reaches_the_tool() {
        let out = run_with_input("/bin/cat", ["-"], Some(b"abc"), SHORT).unwrap();
        assert_eq!(out.stdout_text(), "abc");
    }

    #[test]
    fn non_zero_exit_is_an_error_with_the_tool_message() {
        let err = run_ok("listing", "/bin/ls", ["/definitely/not/here"], SHORT).unwrap_err();
        let text = err.to_string();
        assert!(text.contains("listing failed"), "{text}");
        assert!(text.contains("No such file"), "{text}");
    }

    #[test]
    fn a_slow_tool_is_killed_at_the_deadline() {
        let err = run("/bin/sleep", ["5"], Duration::from_millis(200)).unwrap_err();
        assert!(err.to_string().contains("did not finish"), "{err}");
    }

    #[test]
    fn a_missing_tool_is_reported() {
        assert!(run("/nonexistent/tool", ["x"], SHORT).is_err());
    }
}
