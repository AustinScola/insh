//! Runs a command with bash.

use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use super::tool::Tool;
use super::tool_context::ToolContext;
use super::tool_input::ToolInput;

use ai_client::ToolDefinition;

use crossbeam::channel::{self, Receiver, Sender};
use nix::sys::signal::{killpg, Signal};
use nix::unistd::Pid;
use os_pipe::{PipeReader, PipeWriter};
use serde::Deserialize;
use serde_json::{json, Value};

/// The name which the inference engine asks for the tool by.
const NAME: &str = "run-bash";

/// What the inference engine is told about the tool.
const DESCRIPTION: &str = "Run a command with bash, without a terminal, and return its exit \
     code and everything it wrote to stdout and stderr together. It runs in the working \
     directory unless another is given. Nothing can be typed into it, so do not run anything \
     which waits for input. The command is stopped after the timeout.";

/// How long a command runs for when no timeout is given.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(120);

/// The longest a command is allowed to run for.
const MAX_TIMEOUT: Duration = Duration::from_secs(600);

/// How often a command is checked on to see whether it has finished.
const POLL_INTERVAL: Duration = Duration::from_millis(10);

/// The most characters of what a command wrote kept from each of its start and its end.
const OUTPUT_LENGTH: usize = 15_000;

/// How long what a command wrote is waited for once it has finished, since something it started
/// in the background can go on writing to it for as long as that runs.
const DRAIN_TIMEOUT: Duration = Duration::from_millis(100);

/// Runs a command with bash.
pub struct RunBash;

/// How a command went.
struct Ran {
    /// How it exited, which is nothing when it ran out of time.
    status: Option<ExitStatus>,
    /// What it wrote.
    output: String,
    /// Whether something it started in the background is still running.
    lingering: bool,
}

/// What a command writes, read on a thread of its own while it runs.
struct Output {
    /// What has been read so far.
    read: Arc<Mutex<Vec<u8>>>,
    /// Whether what is read is still wanted.
    wanted: Arc<AtomicBool>,
    /// A receiver of whether everything has been read, once it has.
    done_rx: Receiver<()>,
}

impl Output {
    /// Start reading.
    ///
    /// NOTE: What is written after it is no longer wanted is still read, so that something left
    /// running in the background is never stuck writing to a pipe which nobody empties.
    fn read(mut reader: PipeReader) -> Self {
        let read: Arc<Mutex<Vec<u8>>> = Arc::new(Mutex::new(Vec::new()));
        let wanted: Arc<AtomicBool> = Arc::new(AtomicBool::new(true));
        let (done_tx, done_rx): (Sender<()>, Receiver<()>) = channel::bounded(1);

        let reading: Arc<Mutex<Vec<u8>>> = read.clone();
        let still_wanted: Arc<AtomicBool> = wanted.clone();
        thread::spawn(move || {
            let mut chunk: [u8; 8192] = [0; 8192];
            loop {
                match reader.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(count) if still_wanted.load(Ordering::Relaxed) => {
                        if let Ok(mut read) = reading.lock() {
                            read.extend_from_slice(&chunk[..count]);
                        }
                    }
                    Ok(_) => {}
                }
            }
            let _ = done_tx.send(());
        });

        return Self {
            read,
            wanted,
            done_rx,
        };
    }

    /// Wait for a while for everything to be read, and return what was, along with whether
    /// anything could still be written.
    fn take(self, timeout: Duration) -> (String, bool) {
        let lingering: bool = self.done_rx.recv_timeout(timeout).is_err();
        self.wanted.store(false, Ordering::Relaxed);
        let read: Vec<u8> = self
            .read
            .lock()
            .map(|mut read| std::mem::take(&mut *read))
            .unwrap_or_default();
        return (String::from_utf8_lossy(&read).to_string(), lingering);
    }
}

/// What the tool is given.
#[derive(Deserialize)]
struct Input {
    /// The command.
    command: String,
    /// The directory to run it in.
    dir: Option<PathBuf>,
    /// How many seconds to let it run for.
    timeout: Option<u64>,
}

impl ToolInput for Input {}

impl RunBash {
    /// Return what the command wrote, with the middle cut out of it when it is long.
    fn shortened(output: &str) -> String {
        let length: usize = output.chars().count();
        if length <= 2 * OUTPUT_LENGTH {
            return output.to_string();
        }

        let start: String = output.chars().take(OUTPUT_LENGTH).collect();
        let end: String = output.chars().skip(length - OUTPUT_LENGTH).collect();
        return format!(
            "{}\n(... {} characters cut ...)\n{}",
            start,
            length - 2 * OUTPUT_LENGTH,
            end
        );
    }

    /// Run the command, and return how it went.
    fn run(command: &str, dir: &PathBuf, timeout: Duration) -> Result<Ran, String> {
        let (reader, writer): (PipeReader, PipeWriter) =
            os_pipe::pipe().map_err(|error| format!("Failed to make a pipe: {}", error))?;
        let error_writer: PipeWriter = writer
            .try_clone()
            .map_err(|error| format!("Failed to make a pipe: {}", error))?;

        // NOTE: The command is put in a process group of its own, so that whatever it starts is
        // stopped along with it when it runs out of time.
        let mut child: Child = Command::new("bash")
            .arg("-c")
            .arg(command)
            .current_dir(dir)
            .stdin(Stdio::null())
            .stdout(writer)
            .stderr(error_writer)
            .process_group(0)
            .spawn()
            .map_err(|error| format!("Failed to run the command: {}", error))?;

        // NOTE: What the command writes is read while it runs, since a command which writes more
        // than the pipe holds would otherwise never finish.
        let output: Output = Output::read(reader);

        let started: Instant = Instant::now();
        let status: Option<ExitStatus> = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) if started.elapsed() >= timeout => {
                    let _ = killpg(Pid::from_raw(child.id() as i32), Signal::SIGKILL);
                    let _ = child.wait();
                    break None;
                }
                Ok(None) => thread::sleep(POLL_INTERVAL),
                Err(error) => return Err(format!("Failed to wait for the command: {}", error)),
            }
        };

        let (output, lingering): (String, bool) = output.take(DRAIN_TIMEOUT);
        return Ok(Ran {
            status,
            output,
            lingering,
        });
    }
}

impl Tool for RunBash {
    fn name(&self) -> &'static str {
        NAME
    }

    fn definition(&self) -> ToolDefinition {
        ToolDefinition::builder()
            .name(NAME)
            .description(DESCRIPTION)
            .input_schema(json!({
                "type": "object",
                "properties": {
                    "command": {
                        "type": "string",
                        "description": "The command to run.",
                    },
                    "dir": {
                        "type": "string",
                        "description": "The directory to run it in.",
                    },
                    "timeout": {
                        "type": "integer",
                        "description": "How many seconds to let it run for, at most 600. Defaults to 120.",
                    },
                },
                "required": ["command"],
            }))
            .build()
    }

    fn activity(&self, input: &Value) -> String {
        match input.get("command").and_then(Value::as_str) {
            Some(command) => format!("Running `{}`", command.lines().next().unwrap_or_default()),
            None => "Running a command".to_string(),
        }
    }

    fn call(&self, input: &Value, context: &ToolContext) -> Result<String, String> {
        let input: Input = Input::of(input)?;
        let dir: PathBuf = match input.dir {
            Some(dir) => context.resolve(&dir),
            None => context.dir().to_path_buf(),
        };
        let timeout: Duration = input
            .timeout
            .map_or(DEFAULT_TIMEOUT, Duration::from_secs)
            .min(MAX_TIMEOUT);

        let ran: Ran = Self::run(&input.command, &dir, timeout)?;

        let mut exited: String = match ran.status.map(|status| status.code()) {
            Some(Some(code)) => format!("Exit code {}.", code),
            Some(None) => "It was stopped by a signal.".to_string(),
            None => format!(
                "It ran out of time after {} seconds and was stopped.",
                timeout.as_secs()
            ),
        };
        if ran.lingering && ran.status.is_some() {
            exited.push_str(" Something it started is still running in the background.");
        }
        return Ok(format!("{}\n{}", exited, Self::shortened(&ran.output)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a command writes to stdout and stderr comes back together with how it exited.
    #[test]
    fn test_run() {
        let ran: Ran = RunBash::run(
            "echo out; echo error >&2; exit 3",
            &PathBuf::from("/"),
            DEFAULT_TIMEOUT,
        )
        .unwrap();
        assert_eq!(ran.status.and_then(|status| status.code()), Some(3));
        assert_eq!(ran.output, "out\nerror\n");
        assert!(!ran.lingering);
    }

    /// A command which leaves something running in the background still comes back, with what
    /// it wrote.
    #[test]
    fn test_background() {
        let started: Instant = Instant::now();
        let ran: Ran = RunBash::run(
            "echo started; sleep 5 &",
            &PathBuf::from("/"),
            DEFAULT_TIMEOUT,
        )
        .unwrap();
        assert!(started.elapsed() < Duration::from_secs(2));
        assert_eq!(ran.status.and_then(|status| status.code()), Some(0));
        assert_eq!(ran.output, "started\n");
        assert!(ran.lingering);
    }

    /// A command which runs out of time is stopped.
    #[test]
    fn test_timeout() {
        let ran: Ran = RunBash::run(
            "echo before; sleep 5",
            &PathBuf::from("/"),
            Duration::from_millis(200),
        )
        .unwrap();
        assert!(ran.status.is_none());
        assert_eq!(ran.output, "before\n");
    }
}
