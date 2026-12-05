use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
pub const CREATE_NO_WINDOW: u32 = 0x08000000;

pub const EXEC_TIMEOUT: Duration = Duration::from_secs(10);

fn wait_child_with_pipes(
    mut child: Child,
    label: &str,
    timeout: Duration,
    start: Instant,
) -> (Option<(Vec<u8>, Vec<u8>)>, String) {
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let stdout_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut p) = stdout_pipe {
            let _ = p.read_to_end(&mut buf);
        }
        buf
    });
    let stderr_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut p) = stderr_pipe {
            let _ = p.read_to_end(&mut buf);
        }
        buf
    });

    let deadline = start + timeout;
    let mut wait_err = None;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(30));
            }
            Err(e) => {
                wait_err = Some(e.to_string());
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };

    let stdout_buf = stdout_thread.join().unwrap_or_default();
    let stderr_buf = stderr_thread.join().unwrap_or_default();
    let elapsed = start.elapsed();

    if let Some(e) = wait_err {
        return (None, format!("{e} ({elapsed:?})"));
    }

    match status {
        Some(status) => {
            if status.success() {
                let len = stdout_buf.len();
                (Some((stdout_buf, stderr_buf)), format!("ok ({len} bytes, {elapsed:?})"))
            } else {
                let stderr = String::from_utf8_lossy(&stderr_buf).trim().to_string();
                let detail = if stderr.is_empty() {
                    format!("exit {status}")
                } else {
                    stderr
                };
                (None, format!("{detail} ({elapsed:?})"))
            }
        }
        None => (None, format!("`{label}` timed out after {elapsed:?}")),
    }
}

pub fn exec(args: &[&str]) -> Option<String> {
    exec_debug(args).0
}

pub fn exec_debug(args: &[&str]) -> (Option<String>, String) {
    exec_debug_timeout(args, EXEC_TIMEOUT)
}

pub fn exec_debug_timeout(args: &[&str], timeout: Duration) -> (Option<String>, String) {
    let (bytes_opt, detail) = exec_raw(args, timeout);
    let text_opt = bytes_opt.map(|b| decode_wsl_output(&b));
    (text_opt, detail)
}

pub fn exec_raw(args: &[&str], timeout: Duration) -> (Option<Vec<u8>>, String) {
    if args.is_empty() {
        return (None, "empty command".into());
    }
    let start = Instant::now();
    let mut cmd = Command::new(args[0]);
    cmd.args(&args[1..]);
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return (None, format!("{e} ({:?})", start.elapsed())),
    };

    let (res, detail) = wait_child_with_pipes(child, &args.join(" "), timeout, start);
    (res.map(|(out, _)| out), detail)
}

pub fn exec_with_stdin(args: &[&str], stdin_data: &str, timeout: Duration) -> (Option<String>, String) {
    if args.is_empty() {
        return (None, "empty command".into());
    }
    let start = Instant::now();
    let mut cmd = Command::new(args[0]);
    cmd.args(&args[1..]);
    cmd.stdin(Stdio::piped());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return (None, format!("{e} ({:?})", start.elapsed())),
    };

    if let Some(mut stdin_pipe) = child.stdin.take() {
        let payload = stdin_data.as_bytes().to_vec();
        std::thread::spawn(move || {
            let _ = stdin_pipe.write_all(&payload);
        });
    }

    let (res, detail) = wait_child_with_pipes(child, &args.join(" "), timeout, start);
    (res.map(|(out, _)| decode_wsl_output(&out)), detail)
}

pub fn exec_checked(args: &[&str]) -> Result<(), String> {
    match exec_debug(args) {
        (Some(_), _) => Ok(()),
        (None, detail) => Err(detail),
    }
}

pub fn decode_wsl_output(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    let has_even_len = bytes.len() % 2 == 0;
    let odd_nulls = bytes.iter().skip(1).step_by(2).filter(|&&b| b == 0).count();
    if has_even_len && bytes.len() >= 4 && odd_nulls * 2 >= bytes.len() / 2 {
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    String::from_utf8_lossy(bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::decode_wsl_output;

    #[test]
    fn decodes_utf8_and_utf16le() {
        assert_eq!(decode_wsl_output(b"Ubuntu\nDebian\n"), "Ubuntu\nDebian\n");
        let mut utf16 = vec![0xFFu8, 0xFE];
        for ch in "Ubuntu\r\n".encode_utf16() {
            utf16.extend_from_slice(&ch.to_le_bytes());
        }
        assert_eq!(decode_wsl_output(&utf16), "Ubuntu\r\n");

        let mut no_bom = Vec::new();
        for ch in "Ubuntu-22.04\r\n".encode_utf16() {
            no_bom.extend_from_slice(&ch.to_le_bytes());
        }
        assert_eq!(decode_wsl_output(&no_bom), "Ubuntu-22.04\r\n");
    }
}
