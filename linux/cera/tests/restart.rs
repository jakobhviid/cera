//! `cera --restart-for-update`, the Homebrew cask's postflight step (ARCHITECTURE.md, "Restarting for an update"):
//! with no Cera running it starts nothing, says nothing and succeeds, so an install never fails on it and a person who
//! had Cera closed does not find it open after an upgrade. It needs no display.

use std::process::{Command, Output};

fn run(bus: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_cera"))
        .arg("--restart-for-update")
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("HOMEBREW_DBUS_SESSION_BUS_ADDRESS")
        .env("DBUS_SESSION_BUS_ADDRESS", bus)
        .output()
        .expect("cera runs")
}

fn quiet_success(output: &Output) {
    assert!(output.status.success(), "{output:?}");
    assert!(output.stdout.is_empty(), "nothing said: {output:?}");
    assert!(output.stderr.is_empty(), "nothing said: {output:?}");
}

#[test]
fn with_no_bus_to_reach_it_succeeds_and_says_nothing() {
    let folder = tempfile::tempdir().expect("a folder");
    quiet_success(&run(&format!("unix:path={}/no-bus", folder.path().display())));
}

#[test]
fn with_a_bus_and_no_cera_on_it_it_starts_nothing_and_says_nothing() {
    // A private session bus, where one can be started: nothing owns Cera's name on it.
    let Ok(mut bus) = Command::new("dbus-daemon").args(["--session", "--nofork", "--print-address=1"]).stdout(std::process::Stdio::piped()).spawn() else {
        eprintln!("no dbus-daemon here: skipped");
        return;
    };
    let address = {
        use std::io::BufRead;
        let mut line = String::new();
        std::io::BufReader::new(bus.stdout.take().expect("its address")).read_line(&mut line).expect("an address");
        line.trim().to_owned()
    };
    let output = run(&address);
    let _ = bus.kill();
    let _ = bus.wait();
    quiet_success(&output);
}
