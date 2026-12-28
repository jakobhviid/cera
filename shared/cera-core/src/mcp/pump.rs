//! `cera --mcp`, the stdio server an agent starts (ARCHITECTURE.md, "Cera for AI agents"): each line from the agent
//! goes to the running app's socket and each line from it back, until either side ends. It holds no account and no
//! state; the tools run in the app.

use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

/// Passes lines between `input` and `output` (the agent's) and the app serving at `path`, until the app ends the
/// connection or the agent ends its input and every answer has come back. Fails at once where nothing serves.
pub fn pump(path: &Path, input: impl BufRead + Send + 'static, output: impl Write) -> io::Result<()> {
    pump_over(UnixStream::connect(path)?, input, output)
}

/// [`pump`] over a connection made already.
pub fn pump_over(stream: UnixStream, input: impl BufRead + Send + 'static, mut output: impl Write) -> io::Result<()> {
    let mut to_app = stream.try_clone()?;
    std::thread::spawn(move || {
        for line in input.lines() {
            let Ok(line) = line else { break };
            if writeln!(to_app, "{line}").is_err() {
                break;
            }
        }
        // The agent is done: the app answers what it has and closes its side.
        let _ = to_app.shutdown(std::net::Shutdown::Write);
    });
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else { break };
        writeln!(output, "{line}")?;
        output.flush()?;
    }
    Ok(())
}

/// A connection to the app at `path`, waiting up to `wait` for it to start serving (a Cera just started).
pub fn connect_within(path: &Path, wait: Duration) -> Option<UnixStream> {
    let started = Instant::now();
    loop {
        if let Ok(stream) = UnixStream::connect(path) {
            return Some(stream);
        }
        if started.elapsed() >= wait {
            return None;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}
