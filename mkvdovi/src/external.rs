use anyhow::{Context, Result};
use colored::Colorize;
use std::fs::File;
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use crate::film::command_line;
use crate::progress::{self, ByteProgress, Spinner};

/// Find a specific tool on PATH.
pub fn find_tool(tool_name: &str) -> Option<PathBuf> {
    let locator = if cfg!(target_os = "windows") {
        "where"
    } else {
        "which"
    };
    let output = Command::new(locator)
        .arg(tool_name)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    String::from_utf8(output.stdout)
        .ok()?
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(PathBuf::from)
}

/// Run a command and log its output to a file.
/// Returns true if success code.
pub fn run_command(cmd: &mut Command, log_path: &Path) -> Result<bool> {
    let log_file = File::create(log_path).context("Failed to create log file")?;
    let mut writer = std::io::BufWriter::new(log_file);

    // Write command line for debugging
    writeln!(writer, "Running command: {:?}", cmd)?;
    writer.flush()?;

    // wait_with_output drains stdout and stderr concurrently, so a child that writes more
    // than a pipe buffer (64 KB on Linux) cannot block. The pipes must stay on `child`:
    // taking them out first leaves nothing to drain them, and the child and this process
    // then wait on each other forever.
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    let output = cmd
        .spawn()
        .context("Failed to spawn command")?
        .wait_with_output()?;

    writer.write_all(&output.stdout)?;
    writer.write_all(&output.stderr)?;

    Ok(output.status.success())
}

/// Runs `producer | consumer` (ROADMAP E7.4): the producer's stdout feeds the consumer's stdin,
/// so no intermediate file is written. Each child's other output goes straight to its log file,
/// never to a pipe this process would have to drain, so neither can block on a full pipe.
/// True only when both exit successfully. A consumer that stops early leaves the pipe without a
/// reader, so the producer fails on its broken pipe; it is also killed, so a long producer does
/// not run on.
pub fn run_piped_commands(
    producer: &mut Command,
    producer_log: &Path,
    consumer: &mut Command,
    consumer_log: &Path,
) -> Result<bool> {
    let mut producer_file = File::create(producer_log).context("Failed to create log file")?;
    writeln!(producer_file, "Running command: {producer:?} |")?;
    let mut consumer_file = File::create(consumer_log).context("Failed to create log file")?;
    writeln!(consumer_file, "Running command: | {consumer:?}")?;
    // Every fallible setup step comes before the producer starts: an early return after its
    // spawn would leave it running, unreaped.
    let consumer_stdout = consumer_file.try_clone()?;

    producer.stdin(Stdio::null());
    producer.stdout(Stdio::piped());
    producer.stderr(Stdio::from(producer_file));
    let mut first = producer.spawn().context("Failed to spawn command")?;
    // The consumer drains this pipe; it is moved into the consumer, not left on `first`.
    let Some(pipe) = first.stdout.take() else {
        let _ = first.kill();
        let _ = first.wait();
        anyhow::bail!("The producer has no stdout");
    };

    consumer.stdin(Stdio::from(pipe));
    consumer.stdout(Stdio::from(consumer_stdout));
    consumer.stderr(Stdio::from(consumer_file));
    let spawned = consumer.spawn();
    // `Command` keeps the read end it was given after the spawn. Dropping it here leaves the
    // consumer as the pipe's only reader, so its exit gives the producer a broken pipe instead
    // of a full pipe this process would hold open forever.
    consumer.stdin(Stdio::null());
    let consumer_ok = match spawned.and_then(|mut second| second.wait()) {
        Ok(status) => status.success(),
        Err(error) => {
            let _ = first.kill();
            let _ = first.wait();
            return Err(error).context("Failed to run command");
        }
    };
    if !consumer_ok {
        let _ = first.kill();
    }
    let producer_ok = first.wait()?.success();
    Ok(producer_ok && consumer_ok)
}

/// Run a command with a spinner, logging output to a file.
/// Shows elapsed time and success/failure status.
pub fn run_command_with_spinner(cmd: &mut Command, log_path: &Path, message: &str) -> Result<bool> {
    let spinner = Spinner::new(message);

    // In verbose mode, use live output instead
    if progress::is_verbose() {
        let result = run_command_live(cmd, log_path)?;
        if result {
            spinner.finish_success();
        } else {
            spinner.finish_error(Some("command failed"));
        }
        return Ok(result);
    }

    let log_file = File::create(log_path).context("Failed to create log file")?;
    let mut writer = std::io::BufWriter::new(log_file);

    // Write command line for debugging
    writeln!(writer, "Running command: {:?}", cmd)?;
    writer.flush()?;

    // Same pipe handling as `run_command`: leave the pipes on the child so
    // wait_with_output drains both and a verbose tool cannot deadlock.
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    let output = cmd
        .spawn()
        .context("Failed to spawn command")?
        .wait_with_output()?;

    writer.write_all(&output.stdout)?;
    writer.write_all(&output.stderr)?;

    if output.status.success() {
        spinner.finish_success();
        Ok(true)
    } else {
        // Try to extract error from output
        let stderr_str = String::from_utf8_lossy(&output.stderr);
        let err_hint = stderr_str.lines().last().unwrap_or("check log for details");
        spinner.finish_error(Some(err_hint));
        Ok(false)
    }
}

/// Run a long, file-producing command with a byte-progress bar driven by the growth of
/// `output_path`. The child's stdout+stderr are streamed to `log_path` live (so the log
/// fills during the run, surfacing tool warnings), and a warning is shown if the output
/// stops growing for `stall_secs` seconds (`0` disables the stall check).
///
/// This is the robust replacement for `run_command_with_spinner` on steps that move many
/// gigabytes (extract / inject / mux): the bytes + throughput + ETA readout makes
/// a slow-but-working step distinguishable from a hung one.
pub fn run_command_with_progress(
    cmd: &mut Command,
    log_path: &Path,
    message: &str,
    output_path: &Path,
    expected_total: Option<u64>,
    stall_secs: u64,
) -> Result<bool> {
    // Verbose mode: stream raw output to the terminal instead of drawing a bar.
    if progress::is_verbose() {
        let bar = ByteProgress::new(message, expected_total);
        let result = run_command_live(cmd, log_path)?;
        if result {
            bar.finish_success();
        } else {
            bar.finish_error(Some("command failed"));
        }
        return Ok(result);
    }

    let log_file = File::create(log_path).context("Failed to create log file")?;
    let mut log_writer = std::io::BufWriter::new(log_file);
    writeln!(log_writer, "Running command: {:?}", cmd)?;
    log_writer.flush()?;

    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    let mut child = cmd.spawn().context("Failed to spawn command")?;

    let stdout = child.stdout.take().expect("Failed to open stdout");
    let stderr = child.stderr.take().expect("Failed to open stderr");

    // Drain both pipes to the log on dedicated threads so the child never blocks on a full
    // pipe buffer while we poll the output file.
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let tx_err = tx.clone();
    let t_out = thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut buf = [0u8; 4096];
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 {
                break;
            }
            let _ = tx.send(buf[..n].to_vec());
        }
    });
    let t_err = thread::spawn(move || {
        let mut reader = BufReader::new(stderr);
        let mut buf = [0u8; 4096];
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 {
                break;
            }
            let _ = tx_err.send(buf[..n].to_vec());
        }
    });
    let t_log = thread::spawn(move || {
        for data in rx {
            let s = String::from_utf8_lossy(&data);
            let _ = log_writer.write_all(s.replace('\r', "\n").as_bytes());
        }
        let _ = log_writer.flush();
    });

    // Poll output-file growth and update the bar until the child exits.
    let bar = ByteProgress::new(message, expected_total);
    let poll = Duration::from_millis(500);
    let mut last_size: u64 = 0;
    let mut last_growth = Instant::now();
    let mut warned = false;
    let status = loop {
        let size = std::fs::metadata(output_path).map(|m| m.len()).unwrap_or(0);
        bar.set_bytes(size);
        if size > last_size {
            last_size = size;
            last_growth = Instant::now();
            if warned {
                bar.set_stall(None);
                warned = false;
            }
        } else if stall_secs > 0 {
            let stalled = last_growth.elapsed();
            if stalled.as_secs() >= stall_secs {
                bar.set_stall(Some(stalled));
                warned = true;
            }
        }
        if let Some(status) = child.try_wait()? {
            break status;
        }
        thread::sleep(poll);
    };

    // Final position update + drain the logging pipeline.
    let final_size = std::fs::metadata(output_path)
        .map(|m| m.len())
        .unwrap_or(last_size);
    bar.set_bytes(final_size);
    let _ = t_out.join();
    let _ = t_err.join();
    let _ = t_log.join();

    if status.success() {
        bar.finish_success();
        Ok(true)
    } else {
        bar.finish_error(Some("check log for details"));
        Ok(false)
    }
}

/// Run a command and stream output to both terminal (stderr mainly for progress) and a log file.
/// This matches `run_command_live` from Python.
pub fn run_command_live(cmd: &mut Command, log_path: &Path) -> Result<bool> {
    let log_file = File::create(log_path).context("Failed to create log file")?;
    // We clone the file handle for the threads
    let mut log_writer = std::io::BufWriter::new(log_file);

    writeln!(log_writer, "Running command live: {:?}", cmd)?;

    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());

    let mut child = cmd.spawn().context("Failed to spawn command")?;

    let stdout = child.stdout.take().expect("Stdout capture failed");
    let stderr = child.stderr.take().expect("Stderr capture failed");

    // Channels to send output back to main thread or just distinct threads handling writing
    // The Python script uses `select`. In Rust, threads are easier for cross-platform.

    let (tx, rx) = mpsc::channel();
    let tx_err = tx.clone();

    let t_out = thread::spawn(move || {
        let reader = BufReader::new(stdout);
        // We read byte by byte or chunk to preserve exact output (including \r)
        // copy() might buffer too much?
        // Let's just read chunks.
        let mut reader = reader;
        let mut binding = [0u8; 1024];
        while let Ok(n) = reader.read(&mut binding) {
            if n == 0 {
                break;
            }
            let _ = tx.send((false, binding[..n].to_vec()));
        }
    });

    let t_err = thread::spawn(move || {
        let reader = BufReader::new(stderr);
        let mut reader = reader;
        let mut binding = [0u8; 1024];
        while let Ok(n) = reader.read(&mut binding) {
            if n == 0 {
                break;
            }
            let _ = tx_err.send((true, binding[..n].to_vec()));
        }
    });

    // Main loop: receive from channel, write to log + screen
    let mut stdout_handle = std::io::stdout();
    let mut stderr_handle = std::io::stderr();

    for (is_err, data) in rx {
        // Write to log (replacing \r with \n for readability in logs, as python did)
        // Python: chunk.decode(...).replace('\r', '\n')
        // We'll just write raw bytes to log? Or try sanitize.
        // Valid utf8 is safer for replacing strings.
        let s = String::from_utf8_lossy(&data);
        let clean_s = s.replace('\r', "\n");
        let _ = log_writer.write_all(clean_s.as_bytes());

        // Write to terminal (raw)
        if is_err {
            let _ = stderr_handle.write_all(&data);
            let _ = stderr_handle.flush();
        } else {
            let _ = stdout_handle.write_all(&data);
            let _ = stdout_handle.flush();
        }
    }

    // Close up
    let _ = t_out.join();
    let _ = t_err.join();

    let status = child.wait()?;
    Ok(status.success())
}

pub fn check_dependencies() -> Result<()> {
    let required = ["ffmpeg", "mkvmerge"];
    let mut missing = false;

    for tool in required {
        if find_tool(tool).is_none() {
            println!(
                "{}",
                format!("Error: Required command '{}' not found in PATH.", tool).red()
            );
            missing = true;
        }
    }

    if find_tool("mediainfo").is_none() && find_tool("ffprobe").is_none() {
        println!(
            "{}",
            "Error: Neither 'mediainfo' nor 'ffprobe' found. One is required.".red()
        );
        missing = true;
    }

    if find_tool("dovi_tool").is_none() {
        println!("{}", "Error: Required command 'dovi_tool' not found.".red());
        missing = true;
    }

    if missing {
        anyhow::bail!("Missing dependencies");
    }
    Ok(())
}

/// Run a command and capture its stdout as a string.
pub fn get_command_output(cmd: &mut Command) -> Result<String> {
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::null()); // Silence stderr for data fetching commands usually

    let output = cmd.output().context("Failed to execute command")?;

    if output.status.success() {
        let s = String::from_utf8(output.stdout).context("Command output is not valid UTF-8")?;
        Ok(s)
    } else {
        anyhow::bail!("Command failed with status: {}", output.status)
    }
}

/// Detect a usable NVIDIA GPU by asking nvidia-smi to list devices.
/// On WSL2 the binary may live outside PATH in /usr/lib/wsl/lib.
pub fn detect_nvidia_gpu() -> bool {
    let smi = find_tool("nvidia-smi").or_else(|| {
        let wsl = Path::new("/usr/lib/wsl/lib/nvidia-smi");
        wsl.exists().then(|| wsl.to_path_buf())
    });
    let Some(smi) = smi else {
        return false;
    };
    get_command_output(Command::new(smi).arg("-L"))
        .map(|out| out.contains("GPU"))
        .unwrap_or(false)
}

/// Check whether an hdr_analyzer_mvp binary was built with the CUDA analysis
/// backend (its --version output advertises "+cuda").
pub fn analyzer_has_cuda_feature(exe: &Path) -> bool {
    get_command_output(Command::new(exe).arg("--version"))
        .map(|out| out.contains("+cuda"))
        .unwrap_or(false)
}

/// Whether the analyzer's `--help` lists `option` (probe for options added after 0.5.1).
pub fn analyzer_lists_option(exe: &Path, option: &str) -> bool {
    get_command_output(Command::new(exe).arg("--help"))
        .map(|out| out.contains(option))
        .unwrap_or(false)
}

/// A `(major, minor, patch)` tool version; tuple ordering gives version comparison.
pub type ToolVersion = (u32, u32, u32);

/// Parse a `--version` line such as `dovi_tool 2.3.4` into `(2, 3, 4)`.
/// Pre-release/build suffixes (`-beta.1`, `+cuda`) and a leading `v` are ignored.
pub fn parse_tool_version(output: &str) -> Option<ToolVersion> {
    let token = output
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())?
        .split_whitespace()
        .last()?;
    let token = token.strip_prefix('v').unwrap_or(token);
    let core = token.split(['-', '+']).next()?;
    let mut parts = core.split('.').map(|part| part.parse::<u32>().ok());
    let version = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(version)
}

/// The installed `dovi_tool` version, or `None` when it is missing or unparseable.
pub fn dovi_tool_version() -> Option<ToolVersion> {
    find_tool("dovi_tool")?;
    get_command_output(dovi_tool_command().arg("--version"))
        .ok()
        .as_deref()
        .and_then(parse_tool_version)
}

/// A `Command` for the `dovi_tool` found on PATH (canonicalized, so symlinked installs work).
pub fn dovi_tool_command() -> Command {
    let path = find_tool("dovi_tool").unwrap_or_else(|| PathBuf::from("dovi_tool"));
    Command::new(std::fs::canonicalize(&path).unwrap_or(path))
}

/// Run a command, inheriting stderr (so progress bars work naturally) but capturing/logging stdout.
pub fn run_command_inherit_stderr(cmd: &mut Command, log_path: &Path) -> Result<bool> {
    let log_file = File::create(log_path).context("Failed to create log file")?;
    let mut log_writer = std::io::BufWriter::new(log_file);

    writeln!(
        log_writer,
        "Running command (stderr inherited): {}",
        command_line(cmd)
    )?;

    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::inherit());

    let mut child = cmd.spawn().context("Failed to spawn command")?;

    let stdout = child.stdout.take().expect("Stdout capture failed");

    // We only need one thread for stdout
    let (tx, rx) = mpsc::channel();

    let t_out = thread::spawn(move || {
        let reader = BufReader::new(stdout);
        let mut reader = reader;
        let mut binding = [0u8; 1024];
        while let Ok(n) = reader.read(&mut binding) {
            if n == 0 {
                break;
            }
            let _ = tx.send(binding[..n].to_vec());
        }
    });

    let mut stdout_handle = std::io::stdout();

    for data in rx {
        // Write to log
        let s = String::from_utf8_lossy(&data);
        let clean_s = s.replace('\r', "\n");
        let _ = log_writer.write_all(clean_s.as_bytes());

        // Write to terminal
        let _ = stdout_handle.write_all(&data);
        let _ = stdout_handle.flush();
    }

    let _ = t_out.join();

    let status = child.wait()?;
    Ok(status.success())
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_analyzer_that_cannot_be_started_lists_no_option() {
        let missing = Path::new("/nonexistent/hdr_analyzer_mvp");
        assert!(!analyzer_lists_option(missing, "l1-sidecar-frame-peak"));
    }

    use super::*;

    /// A child that writes far more than a pipe buffer to both streams. Before the fix,
    /// `run_command` held the pipes without reading them and this never returned.
    #[cfg(unix)]
    fn chatty_command(exit_code: i32) -> Command {
        let mut cmd = Command::new("sh");
        cmd.arg("-c").arg(format!(
            "head -c 300000 /dev/zero | tr '\\0' o; head -c 300000 /dev/zero | tr '\\0' e >&2; exit {exit_code}"
        ));
        cmd
    }

    #[cfg(unix)]
    #[test]
    fn run_command_drains_large_output_into_the_log() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("chatty.log");
        assert!(run_command(&mut chatty_command(0), &log).unwrap());
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(text.contains(&"o".repeat(300_000)));
        assert!(text.contains(&"e".repeat(300_000)));
        assert!(!run_command(&mut chatty_command(3), &log).unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn run_command_with_spinner_drains_large_output() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("chatty.log");
        assert!(run_command_with_spinner(&mut chatty_command(0), &log, "chatty").unwrap());
        assert!(std::fs::metadata(&log).unwrap().len() >= 600_000);
    }

    #[test]
    fn parses_plain_tool_versions() {
        assert_eq!(parse_tool_version("dovi_tool 2.3.4\n"), Some((2, 3, 4)));
        assert_eq!(
            parse_tool_version("\n  dovi_tool v10.0.1  "),
            Some((10, 0, 1))
        );
        assert_eq!(parse_tool_version("2.3.3"), Some((2, 3, 3)));
    }

    #[test]
    fn ignores_prerelease_and_build_suffixes() {
        assert_eq!(
            parse_tool_version("dovi_tool 2.4.0-beta.1"),
            Some((2, 4, 0))
        );
        assert_eq!(
            parse_tool_version("hdr_analyzer_mvp 0.3.0+cuda"),
            Some((0, 3, 0))
        );
    }

    #[test]
    fn rejects_malformed_versions() {
        assert_eq!(parse_tool_version(""), None);
        assert_eq!(parse_tool_version("dovi_tool"), None);
        assert_eq!(parse_tool_version("dovi_tool 2.3"), None);
        assert_eq!(parse_tool_version("dovi_tool 2.3.4.5"), None);
        assert_eq!(parse_tool_version("dovi_tool 2.x.4"), None);
    }

    #[test]
    fn tool_versions_order_numerically() {
        assert!((2, 3, 4) > (2, 3, 3));
        assert!((2, 10, 0) > (2, 3, 4));
        assert!((3, 0, 0) > (2, 99, 99));
    }

    /// `run_piped_commands` on a thread, `None` when it has not returned within 30 s.
    #[cfg(unix)]
    fn piped_within_timeout(producer: &str, consumer: &str) -> Option<(bool, String)> {
        let dir = tempfile::tempdir().unwrap();
        let (producer, consumer) = (producer.to_owned(), consumer.to_owned());
        let (tx, rx) = mpsc::channel();
        let logs = dir.path().to_path_buf();
        thread::spawn(move || {
            let mut first = Command::new("sh");
            first.arg("-c").arg(producer);
            let mut second = Command::new("sh");
            second.arg("-c").arg(consumer);
            let ok = run_piped_commands(
                &mut first,
                &logs.join("producer.log"),
                &mut second,
                &logs.join("consumer.log"),
            )
            .unwrap();
            let log = std::fs::read_to_string(logs.join("consumer.log")).unwrap();
            let _ = tx.send((ok, log));
        });
        rx.recv_timeout(Duration::from_secs(30)).ok()
    }

    #[cfg(unix)]
    #[test]
    fn piped_commands_feed_the_producers_output_to_the_consumer() {
        let (ok, log) =
            piped_within_timeout("head -c 300000 /dev/zero; echo done >&2", "wc -c").unwrap();
        assert!(ok);
        assert!(log.contains("300000"), "{log}");
    }

    #[cfg(unix)]
    #[test]
    fn piped_commands_return_when_the_consumer_stops_early() {
        // 100 MB into a consumer that reads nothing: before the fix this process kept the
        // pipe's read end open, and the producer blocked on the full pipe forever.
        let run = piped_within_timeout("head -c 100000000 /dev/zero", "exit 1");
        assert_eq!(run.map(|(ok, _)| ok), Some(false));
    }

    #[cfg(unix)]
    #[test]
    fn piped_commands_fail_when_the_producer_fails() {
        let (ok, _) =
            piped_within_timeout("head -c 1000 /dev/zero; exit 3", "cat > /dev/null").unwrap();
        assert!(!ok);
    }
}
