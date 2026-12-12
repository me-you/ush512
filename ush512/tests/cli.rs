//! Tests for the `ushsum` command line: exit status and argument handling.

// Starts the ushsum process, which WebAssembly test runners (wasm32-wasip1) cannot do
#![cfg(not(target_family = "wasm"))]

use std::io::Write;
use std::process::{Command, Output, Stdio};

fn ushsum(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ushsum"))
        .args(args)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn stdout(o: &Output) -> String {
    String::from_utf8(o.stdout.clone()).unwrap()
}

fn temp_file(name: &str, data: &[u8]) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ushsum-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(name);
    std::fs::write(&p, data).unwrap();
    p
}

#[test]
fn string() {
    let o = ushsum(&["-s", "hello"]);
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(stdout(&o), format!("{}\n", ush512::hash(b"hello").to_base62()));

    let o = ushsum(&["--base16", "--string", "hello"]);
    assert_eq!(stdout(&o), format!("{}\n", ush512::hash(b"hello").to_base16()));

    // The argument after -s is always the text, even if it looks like an option
    let o = ushsum(&["-s", "-x"]);
    assert_eq!(stdout(&o), format!("{}\n", ush512::hash(b"-x").to_base62()));
}

#[test]
fn string_without_argument_is_an_error() {
    for opt in ["-s", "--string"] {
        let o = ushsum(&[opt]);
        assert_eq!(o.status.code(), Some(2), "{opt}");
        assert!(o.stdout.is_empty());
    }
}

#[test]
fn string_with_files_is_an_error() {
    let o = ushsum(&["-s", "hello", "/nonexistent/ushsum-test"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(o.stdout.is_empty());
    let o = ushsum(&["file", "-s", "hello"]);
    assert_eq!(o.status.code(), Some(2));
    let o = ushsum(&["-s", "a", "-s", "b"]);
    assert_eq!(o.status.code(), Some(2));
}

#[test]
fn unknown_option() {
    let o = ushsum(&["--nope"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(o.stdout.is_empty());
}

#[test]
fn files_and_missing_file() {
    let p = temp_file("a.bin", b"abc");
    let ps = p.to_str().unwrap();
    let o = ushsum(&[ps]);
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(stdout(&o), format!("{}  {ps}\n", ush512::hash(b"abc").to_base62()));

    // A missing file fails the run, but the other files are still printed
    let o = ushsum(&[ps, "/nonexistent/ushsum-test", ps]);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(stdout(&o).lines().count(), 2);
    assert!(String::from_utf8_lossy(&o.stderr).contains("/nonexistent/ushsum-test"));
}

#[test]
fn double_dash_ends_options() {
    let p = temp_file("-dash", b"xyz");
    let dir = p.parent().unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_ushsum"))
        .args(["--base16", "--", "-dash", "-s"])
        .current_dir(dir)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    // "-dash" is read; "-s" after -- is a (missing) file name, not an option
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(stdout(&o), format!("{}  -dash\n", ush512::hash(b"xyz").to_base16()));
}

#[test]
fn standard_input() {
    let mut c = Command::new(env!("CARGO_BIN_EXE_ushsum"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    c.stdin.take().unwrap().write_all(b"hello").unwrap();
    let o = c.wait_with_output().unwrap();
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(stdout(&o), format!("{}  -\n", ush512::hash(b"hello").to_base62()));
}

#[cfg(unix)]
#[test]
fn closed_output_is_not_a_panic() {
    let p = temp_file("small.bin", b"x");
    let ps = p.to_str().unwrap().to_string();
    // Far more output than a pipe buffer holds, so writing must hit the closed pipe
    let args: Vec<String> = std::iter::repeat_n(ps, 5000).collect();
    let mut c = Command::new(env!("CARGO_BIN_EXE_ushsum"))
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(c.stdout.take()); // the reader goes away, like `ushsum ... | head -0`
    let o = c.wait_with_output().unwrap();
    assert_eq!(
        o.status.code(),
        Some(1),
        "stderr: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(!String::from_utf8_lossy(&o.stderr).contains("panicked"));
}

#[test]
fn large_file_is_read_in_blocks() {
    // Larger than the 16 MiB read buffer and not a multiple of it
    let data: Vec<u8> = (0..(40 << 20) + 12_345).map(|i: usize| (i % 251) as u8).collect();
    let p = temp_file("large.bin", &data);
    let ps = p.to_str().unwrap();
    let o = ushsum(&["--base16", ps]);
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(stdout(&o), format!("{}  {ps}\n", ush512::hash(&data).to_base16()));

    // The same through standard input
    let mut c = Command::new(env!("CARGO_BIN_EXE_ushsum"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = c.stdin.take().unwrap();
    let writer = std::thread::spawn(move || stdin.write_all(&data).unwrap());
    let o = c.wait_with_output().unwrap();
    writer.join().unwrap();
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(
        stdout(&o).split_whitespace().next(),
        Some(ush512::hash(&std::fs::read(&p).unwrap()).to_base62().as_str())
    );
}

#[cfg(unix)]
#[test]
fn arguments_that_are_not_utf8() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let dir = temp_file("utf8-probe", b"").parent().unwrap().to_path_buf();
    let name = OsStr::from_bytes(b"bad-\xff-name");
    // Some file systems (e.g. APFS) refuse names that are not UTF-8: then only check that the
    // argument does not crash ushsum
    let created = std::fs::write(dir.join(name), b"abc").is_ok();
    let o = Command::new(env!("CARGO_BIN_EXE_ushsum"))
        .arg(name)
        .current_dir(&dir)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    if created {
        assert_eq!(o.status.code(), Some(0));
        assert_eq!(
            stdout(&o),
            format!("{}  bad-\u{fffd}-name\n", ush512::hash(b"abc").to_base62())
        );
    } else {
        assert_eq!(o.status.code(), Some(1));
    }

    // The text of -s must be UTF-8: a usage error, not a panic
    let o = Command::new(env!("CARGO_BIN_EXE_ushsum"))
        .arg("-s")
        .arg(name)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&o.stderr).contains("not valid UTF-8"));
}
