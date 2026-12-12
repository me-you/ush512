//! `ushsum` command: print USH-512 hashes of files, standard input or strings.
//!
//! ```text
//! ushsum [options] [FILE]...    hash files (no FILE, or -, reads standard input)
//! ushsum [options] -s TEXT      hash a string
//! ```
//!
//! Run `ushsum --help` for all options. The algorithm is described in the library docs and SPEC.md.
//!
//! Exit status: 0 on success, 1 if a file could not be read or the output could not be written,
//! 2 for a usage error (unknown option, missing argument, `-s` together with files).

use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "\
ushsum - USH-512 hashes (USH: Unified Scalable Hash)

Usage: ushsum [options] [FILE]...
       ushsum [options] -s TEXT

With no FILE, or when FILE is -, read standard input.

Options:
  -b, --base62     base62 0-9A-Za-z, 86 characters (default)
      --base16     base16 0-9a-f, 128 characters
  -s, --string     Hash the next argument as a string (cannot be combined with FILE)
      --backend    Print the detected and available SIMD backends
  -h, --help       Print this help
  -V, --version    Print version
  --               End of options: every later argument is a FILE

Exit status: 0 success, 1 read or write error, 2 usage error.

Examples:
  ushsum -s hello            hash a string
  ushsum --base16 file.bin   hash a file, print base16
  echo -n hello | ushsum     hash standard input
  ushsum -- -file            hash a file whose name starts with -

Note: base62 output is case-sensitive. Store it with a binary collation.";

const EXIT_ERROR: u8 = 1;
const EXIT_USAGE: u8 = 2;

#[derive(Clone, Copy)]
enum Out {
    Base62,
    Base16,
}

fn render(h: ush512::Hash, out: Out) -> String {
    match out {
        Out::Base62 => h.to_base62(),
        Out::Base16 => h.to_base16(),
    }
}

/// Read size: a power of two, so that every full buffer is one whole subtree that `update`
/// hashes with SIMD and threads. Memory use stays at this size whatever the file size.
const BUF_LEN: usize = 16 << 20;

/// Fills `buf` as far as possible (a short count means end of input)
fn read_full(r: &mut impl Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match r.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}

fn hash_reader(mut r: impl Read, buf: &mut [u8]) -> io::Result<ush512::Hash> {
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    let mut h = ush512::Hasher::new();
    loop {
        let n = read_full(&mut r, buf)?;
        h.update_with_threads(&buf[..n], threads);
        if n < buf.len() {
            return Ok(h.finalize());
        }
    }
}

/// What the command line asks for
enum Command {
    Help,
    Version,
    Backend,
    Text(String, Out),
    Files(Vec<PathBuf>, Out),
}

/// Arguments are taken as `OsString`, so a file name that is not valid UTF-8 works (and does not
/// panic); only the text given to `-s` must be UTF-8.
fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Command, String> {
    let mut out = Out::Base62;
    let mut text: Option<String> = None;
    let mut files: Vec<PathBuf> = Vec::new();
    let mut args = args.into_iter();
    while let Some(a) = args.next() {
        // Options are ASCII; an argument that is not UTF-8 can only be a file name
        let Some(s) = a.to_str() else {
            files.push(a.into());
            continue;
        };
        match s {
            "--" => {
                files.extend(args.by_ref().map(PathBuf::from));
                break;
            }
            "-b" | "--base62" => out = Out::Base62,
            "--base16" => out = Out::Base16,
            "-s" | "--string" => {
                if text.is_some() {
                    return Err(format!("{s} given more than once"));
                }
                match args.next() {
                    Some(t) => match t.into_string() {
                        Ok(t) => text = Some(t),
                        Err(_) => return Err(format!("the argument of {s} is not valid UTF-8")),
                    },
                    None => return Err(format!("{s} needs an argument (TEXT)")),
                }
            }
            "--backend" => return Ok(Command::Backend),
            "-V" | "--version" => return Ok(Command::Version),
            "-h" | "--help" => return Ok(Command::Help),
            s if s.starts_with('-') && s != "-" => return Err(format!("unknown option: {s}")),
            _ => files.push(a.into()),
        }
    }
    match text {
        Some(_) if !files.is_empty() => Err("-s cannot be combined with FILE arguments".to_string()),
        Some(t) => Ok(Command::Text(t, out)),
        None => {
            if files.is_empty() {
                files.push(PathBuf::from("-"));
            }
            Ok(Command::Files(files, out))
        }
    }
}

/// Runs the command. `Err` is an output error: the caller decides how to report it.
fn run(cmd: Command, w: &mut impl Write) -> io::Result<u8> {
    match cmd {
        Command::Help => writeln!(w, "{USAGE}")?,
        Command::Version => writeln!(w, "ushsum {}", env!("CARGO_PKG_VERSION"))?,
        Command::Backend => {
            writeln!(w, "detected: {}", ush512::backend::detected())?;
            let av: Vec<_> = ush512::backend::available().iter().map(|b| b.name()).collect();
            writeln!(w, "available: {}", av.join(", "))?;
        }
        Command::Text(t, out) => writeln!(w, "{}", render(ush512::hash(t.as_bytes()), out))?,
        Command::Files(files, out) => {
            let mut status = 0;
            let mut buf = vec![0u8; BUF_LEN];
            for f in &files {
                let res = if f.as_os_str() == "-" {
                    hash_reader(io::stdin().lock(), &mut buf)
                } else {
                    std::fs::File::open(f).and_then(|file| hash_reader(file, &mut buf))
                };
                // A name that is not valid UTF-8 is printed with U+FFFD in place of the bad bytes
                let f = f.display();
                match res {
                    Ok(h) => {
                        writeln!(w, "{}  {f}", render(h, out))?;
                        // Show each line as soon as it is ready, like other *sum commands
                        w.flush()?;
                    }
                    Err(e) => {
                        eprintln!("ushsum: {f}: {e}");
                        status = EXIT_ERROR;
                    }
                }
            }
            return w.flush().map(|_| status);
        }
    }
    w.flush()?;
    Ok(0)
}

fn main() -> ExitCode {
    let cmd = match parse(std::env::args_os().skip(1)) {
        Ok(c) => c,
        Err(msg) => {
            eprintln!("ushsum: {msg}\n\n{USAGE}");
            return ExitCode::from(EXIT_USAGE);
        }
    };
    let stdout = io::stdout();
    let mut w = io::BufWriter::new(stdout.lock());
    match run(cmd, &mut w) {
        Ok(code) => ExitCode::from(code),
        // The reader went away (e.g. `ushsum * | head -1`): stop quietly, but do not report success
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => ExitCode::from(EXIT_ERROR),
        Err(e) => {
            eprintln!("ushsum: write error: {e}");
            ExitCode::from(EXIT_ERROR)
        }
    }
}
