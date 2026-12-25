//! Entries logged just before the process ends reach the console.
use asp_dot_rust::logging::LOGGER;
use std::process::Command;
use tokio::runtime::Builder;

const CHILD: &str = "ASP_LOGGER_EXIT_CHILD";
const ENTRIES: usize = 200;

/// Runs `process_that_ends` in a process of its own and returns its console output.
fn run(case: &str) -> (bool, String) {
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "process_that_ends", "--nocapture"])
        .env(CHILD, case)
        .output()
        .unwrap();
    (output.status.success(), String::from_utf8_lossy(&[output.stdout, output.stderr].concat()).into_owned())
}

#[test]
fn process_that_ends() {
    let Ok(case) = std::env::var(CHILD) else { return };
    let mut builder = if case.contains("current_thread") { Builder::new_current_thread() } else { Builder::new_multi_thread() };
    builder.enable_all().build().unwrap().block_on(async {
        for index in 0..ENTRIES {
            LOGGER::info(format!("<entry {index}>"));
        }
        LOGGER::error("<the reason>");
        assert!(!case.contains("panic"), "startup failed");
    });
}

#[test]
fn entries_logged_just_before_the_end_are_written_once() {
    for case in ["return", "panic", "return current_thread", "panic current_thread"] {
        let (success, output) = run(case);
        assert_eq!(success, !case.contains("panic"), "{case}: {output}");
        for entry in (0..ENTRIES).map(|index| format!("<entry {index}>")).chain(["<the reason>".to_owned()]) {
            assert_eq!(output.matches(&entry).count(), 1, "{case}: {entry}: {output}");
        }
    }
}
