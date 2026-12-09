//! Deadline and bounded pipe capture for trusted Git CLI direct children.
//! This does not contain descendants or bound memory used inside Git itself.
use std::{
    io::{self, Read},
    process::{Child, Command, Output, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

pub(crate) const MAX_STDOUT: usize = 8 * 1024 * 1024;
const MAX_STDERR: usize = 1024 * 1024;
const REAP_BUDGET: Duration = Duration::from_secs(2);
const POLL: Duration = Duration::from_millis(5);

fn capture(pipe: impl Read, limit: usize) -> io::Result<Vec<u8>> {
    let mut data = Vec::new();
    pipe.take((limit + 1) as u64).read_to_end(&mut data)?;
    if data.len() > limit {
        return Err(io::Error::other("Git output exceeds capture budget"));
    }
    Ok(data)
}

fn reap(child: &mut Child) -> io::Result<()> {
    if child.try_wait()?.is_some() {
        return Ok(());
    }
    let _ = child.kill();
    let start = Instant::now();
    loop {
        if child.try_wait()?.is_some() {
            return Ok(());
        }
        if start.elapsed() >= REAP_BUDGET {
            return Err(io::Error::other(
                "Git direct-child cleanup deadline exceeded",
            ));
        }
        thread::sleep(POLL);
    }
}

pub(crate) fn run(
    command: &mut Command,
    timeout: Duration,
    stdout_limit: usize,
) -> io::Result<Output> {
    if timeout.is_zero() || stdout_limit > MAX_STDOUT {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid Git process budget",
        ));
    }
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let start = Instant::now();
    let result = (|| {
        let out = child.stdout.take().expect("piped stdout");
        let err = child.stderr.take().expect("piped stderr");
        let (tx, rx) = mpsc::channel();
        let sender = tx.clone();
        thread::Builder::new().spawn(move || {
            let _ = sender.send((true, capture(out, stdout_limit)));
        })?;
        thread::Builder::new().spawn(move || {
            let _ = tx.send((false, capture(err, MAX_STDERR)));
        })?;
        let (mut stdout, mut stderr, mut status) = (None, None, None);
        loop {
            if start.elapsed() >= timeout {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "Git direct-child deadline exceeded",
                ));
            }
            while let Ok((is_stdout, data)) = rx.try_recv() {
                if is_stdout {
                    stdout = Some(data?);
                } else {
                    stderr = Some(data?);
                }
            }
            if status.is_none() {
                status = child.try_wait()?;
            }
            if let (Some(status), Some(stdout), Some(stderr)) =
                (status, stdout.as_mut(), stderr.as_mut())
            {
                return Ok(Output {
                    status,
                    stdout: std::mem::take(stdout),
                    stderr: std::mem::take(stderr),
                });
            }
            thread::sleep(POLL);
        }
    })();
    if result.is_err() {
        reap(&mut child)?;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    // Invoke only this first-party test executable, never an acquired program.
    #[test]
    fn child_probe() {
        use std::io::Write;
        match std::env::var("COMPOSER_GIT_PROCESS_TEST").as_deref() {
            Ok("hang") => thread::sleep(Duration::from_secs(15)),
            Ok("stdout") => io::stdout().write_all(&vec![b'x'; 8192]).unwrap(),
            Ok("stderr") => io::stderr().write_all(&vec![b'x'; MAX_STDERR + 1]).unwrap(),
            Ok("ok") => {
                println!("owned stdout");
                eprintln!("owned stderr");
            }
            _ => {}
        }
    }

    fn probe(mode: &str) -> Command {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", "git_process::tests::child_probe", "--nocapture"])
            .env("COMPOSER_GIT_PROCESS_TEST", mode);
        command
    }

    #[test]
    fn captures_both_pipes_and_normal_exit() {
        let result = run(&mut probe("ok"), Duration::from_secs(10), 4096).unwrap();
        assert!(result.status.success());
        assert!(String::from_utf8_lossy(&result.stdout).contains("owned stdout"));
        assert!(String::from_utf8_lossy(&result.stderr).contains("owned stderr"));
    }

    #[test]
    fn refuses_both_pipe_overflows() {
        for mode in ["stdout", "stderr"] {
            let err = run(&mut probe(mode), Duration::from_secs(10), 4096).unwrap_err();
            assert_eq!(err.to_string(), "Git output exceeds capture budget");
        }
    }

    #[test]
    fn stalled_direct_child_is_reaped_on_deadline() {
        let start = Instant::now();
        let err = run(&mut probe("hang"), Duration::from_millis(500), 4096).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        assert!(start.elapsed() < Duration::from_secs(5));
    }
}
