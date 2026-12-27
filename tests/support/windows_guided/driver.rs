//! Drives the 120x32 guided edit journey through the ConPTY bridge's byte streams.
#![forbid(unsafe_code)]

#[path = "../pty_screen.rs"]
mod pty_screen;

use std::env;
use std::error::Error;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

// Only a step that never comes reaches these. The step in ci.yml may take four minutes.
const STEP: Duration = Duration::from_secs(45);
const TOTAL: Duration = Duration::from_secs(150);
const POLL: Duration = Duration::from_millis(25);
const MAX_TRANSCRIPT: usize = 4 * 1024 * 1024;
// Refusal and timeout share the Results detail. The header can still show
// the failed connection after local Help replaces that detail.
const CONNECT_ATTEMPT: &str = "While: connecting to someone@127.0.0.1:1/nothing";
const SOURCE_ROW: &str = r" 1 |\h ";
const STAGED_ROW: &str = r" 1 |\? ";
const COMMANDS: &str = "Command palette";
const PREPARE: &str = "Prepare psql command";
const REMOVE: &str = "Remove psql command";
const HELP: &str = "Show the psql command help table";
const TAB: &str = "buffer-2.sql";
const EDIT_ARGUMENTS: &str = "Edit psql arguments";
const PROMPT: &str = "Edit arguments";
const OFF_ROW: &str = r" 1 |\x off ";
const ON_ROW: &str = r" 1 |\x on ";
const PREVIOUS_SQL: &[u8] = b"SELECT 2 AS previous;\r\n";

struct Session {
    child: Child,
    output: File,
    bytes: Vec<u8>,
    screen: String,
    input_offset: u64,
    deadline: Instant,
    phase: &'static str,
    ran_help: bool,
}

impl Session {
    fn start(bridge: &Path, client: &Path, root: &Path) -> Result<Self> {
        let path = root.join("guided-vt.bin");
        let writer = File::create_new(&path)?;
        let output = File::open(&path)?;
        let child = Command::new(bridge)
            .arg(client)
            .arg(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::from(writer))
            .stderr(Stdio::inherit())
            .spawn()?;
        Ok(Self {
            child,
            output,
            bytes: Vec::new(),
            screen: String::new(),
            input_offset: 0,
            deadline: Instant::now() + TOTAL,
            phase: "start workbench",
            ran_help: false,
        })
    }

    fn refresh(&mut self) -> Result<()> {
        let before = self.bytes.len();
        (&self.output)
            .take((MAX_TRANSCRIPT - before + 1) as u64)
            .read_to_end(&mut self.bytes)?;
        if self.bytes.len() > MAX_TRANSCRIPT {
            return Err("translated terminal output exceeded 4 MiB".into());
        }
        if self.bytes.len() > before {
            let text = String::from_utf8_lossy(&self.bytes);
            self.screen = pty_screen::rendered_screen(&text, 120, 32, true).join("\n");
            if !self.ran_help && self.has_help_grid() {
                return Err("help result appeared before the explicit Run key".into());
            }
        }
        Ok(())
    }

    fn has_help_grid(&self) -> bool {
        // At this viewport the grid can leave Description off screen.
        self.screen.contains("Results  Completed")
            && self
                .screen
                .lines()
                .any(|row| row.contains("# Command") && row.contains("| Syntax"))
            && self.screen.contains(r"\d [pattern]")
    }

    fn send(&mut self, phase: &'static str, input: &[u8]) -> Result<()> {
        self.phase = phase;
        self.input_offset = self.output.metadata()?.len();
        let stdin = self.child.stdin.as_mut().ok_or("bridge stdin closed")?;
        stdin.write_all(input)?;
        stdin.flush()?;
        Ok(())
    }

    fn expect(&mut self, present: &[&str], absent: &[&str]) -> Result<()> {
        let until = self.deadline.min(Instant::now() + STEP);
        loop {
            self.refresh()?;
            if let Some(status) = self.child.try_wait()? {
                return Err(format!("bridge exited early ({status})").into());
            }
            if Instant::now() >= until {
                return Err(
                    format!("timed out waiting for {present:?}, excluding {absent:?}").into(),
                );
            }
            if self.bytes.len() as u64 > self.input_offset
                && present.iter().all(|s| self.screen.contains(s))
                && absent.iter().all(|s| !self.screen.contains(s))
                && (!self.ran_help || self.has_help_grid())
            {
                println!("{}: observed at VT byte {}", self.phase, self.bytes.len());
                return Ok(());
            }
            sleep(POLL);
        }
    }

    fn command(&mut self, name: &str) -> Result<()> {
        self.send("open command palette", b"\x10")?;
        self.expect(&[COMMANDS, "Type to search"], &[])?;
        self.send("filter command palette", name.as_bytes())?;
        self.expect(
            &[COMMANDS, &format!("> {name}|"), &format!("Editor  {name}")],
            &[],
        )?;
        self.send("choose filtered command", b"\r")
    }

    fn removal_review(&mut self) -> Result<()> {
        self.command(REMOVE)?;
        self.phase = "review exact command and Keep binding";
        self.expect(
            &[
                REMOVE,
                r"Command  \?",
                "[Enter] Remove command",
                "[Ctrl+E] Keep",
            ],
            &[COMMANDS],
        )
    }

    fn review_saved_destination(&mut self, destination: &Path) -> Result<()> {
        const SAVE: &str = "Save the buffer as";
        const REVIEW: &str = "Replace saved query";
        const FILE: &str = "Selected file  ops/monthly.sql";
        const FIELD: &str = "Name: ops/monthly|";
        const EDIT: &str = "[Enter] Edit name";
        const REPLACE: &str = "[Enter] Replace";

        self.send("open Save on the file-backed draft", b"\x0bw")?;
        self.expect(&[SAVE, "Name: |", "[Enter] Save", "[Ctrl+E] Cancel"], &[])?;
        self.send("enter the occupied collection name", b"ops/monthly")?;
        self.expect(&[SAVE, FIELD], &[REVIEW])?;
        self.send("review the occupied file with Edit name selected", b"\r")?;
        self.expect(&[REVIEW, FILE, EDIT], &[SAVE, REPLACE])?;
        if fs::read(destination)? != PREVIOUS_SQL {
            return Err("opening Save review changed the occupied file".into());
        }

        self.send("accept the default Edit name action", b"\r")?;
        self.expect(&[SAVE, FIELD], &[REVIEW])?;
        self.send("review the same saved file again", b"\r")?;
        self.expect(&[REVIEW, FILE, EDIT], &[SAVE, REPLACE])?;
        self.send("select Replace without writing", b"\x1b[B")?;
        self.expect(&[REVIEW, FILE, REPLACE], &[EDIT])?;
        if fs::read(destination)? != PREVIOUS_SQL {
            return Err("selecting Replace changed the file before confirmation".into());
        }
        self.send("confirm replacement of the reviewed file", b"\r")?;
        self.expect(&[SOURCE_ROW, "Save default ops/monthly"], &[SAVE, REVIEW])?;
        if fs::read(destination)? != b"\\h\n" {
            return Err("confirmed saved query differs from the original draft plus LF".into());
        }
        Ok(())
    }

    fn edit_display_argument(&mut self) -> Result<()> {
        const ARGUMENT_TAB: &str = "buffer-3.sql";
        const DESTINATION: &str = r"Current scratch tab: \x";
        const PREPARE_ARGUMENTS: &str = "Prepare arguments";

        self.send("new scratch tab for the display setting", b"\x0b=")?;
        self.expect(&[ARGUMENT_TAB, CONNECT_ATTEMPT], &[STAGED_ROW])?;
        self.command(PREPARE)?;
        self.phase = "open Prepare in the empty scratch tab";
        self.expect(&[PREPARE, "Choose a command to edit"], &[COMMANDS])?;
        self.send("review the display directive and its Arguments key", br"\x")?;
        self.expect(
            &[PREPARE, r"> \x|", DESTINATION, "[Tab] Arguments"],
            &[OFF_ROW],
        )?;
        self.send("open the empty display argument before staging", b"\t")?;
        self.expect(
            &[
                PREPARE_ARGUMENTS,
                DESTINATION,
                "Value: |",
                "[Enter] Stage",
                "[Ctrl+E] Cancel",
            ],
            &[PREPARE, OFF_ROW],
        )?;
        self.send("enter the display argument before staging", b"off")?;
        self.expect(&[PREPARE_ARGUMENTS, DESTINATION, "Value: off|"], &[OFF_ROW])?;
        self.send(
            "stage the complete display directive without running it",
            b"\r",
        )?;
        self.expect(
            &[ARGUMENT_TAB, OFF_ROW, CONNECT_ATTEMPT],
            &[PREPARE_ARGUMENTS, PREPARE, ON_ROW],
        )?;

        self.command(EDIT_ARGUMENTS)?;
        self.phase = "review the selected display argument";
        self.expect(
            &[
                PROMPT,
                r"\x setting",
                "Replace: off|",
                "[Enter] Apply",
                "[Ctrl+E] Cancel",
            ],
            &[COMMANDS],
        )?;
        self.send("collapse the selection at its right edge", b"\x1b[C")?;
        self.expect(
            &[PROMPT, "Value: off|", OFF_ROW],
            &["Replace: off|", ON_ROW],
        )?;
        self.send("move left before the final f", b"\x1b[D")?;
        self.expect(&[PROMPT, "Value: of|f", OFF_ROW], &[ON_ROW])?;
        self.send("remove the f before the caret", b"\x7f")?;
        self.expect(&[PROMPT, "Value: o|f", OFF_ROW], &[ON_ROW])?;
        self.send("remove the f after the caret", b"\x1b[3~")?;
        self.expect(&[PROMPT, "Value: o|", OFF_ROW], &["Value: o|f", ON_ROW])?;
        self.send("insert n at the caret without applying", b"n")?;
        self.expect(&[PROMPT, "Value: on|", OFF_ROW], &[ON_ROW])?;
        self.send("apply the argument without running it", b"\r")?;
        self.expect(
            &[ARGUMENT_TAB, ON_ROW, "Argument updated.", CONNECT_ATTEMPT],
            &[PROMPT, OFF_ROW],
        )?;
        self.send("undo the argument edit", b"\x1a")?;
        self.expect(&[ARGUMENT_TAB, OFF_ROW, CONNECT_ATTEMPT], &[PROMPT, ON_ROW])?;

        self.repair_invalid_display_argument()?;
        self.send("return to the unchanged display draft", b"\x0b{")?;
        self.expect(
            &[ARGUMENT_TAB, OFF_ROW, CONNECT_ATTEMPT],
            &[PROMPT, ON_ROW, STAGED_ROW],
        )?;

        // Ctrl+K then { returns to the restored help directive. Its later Run
        // must still produce a grid: undoing text cannot reverse an executed \x on.
        self.send("return to the staged help directive", b"\x0b{")?;
        self.expect(
            &[TAB, STAGED_ROW, CONNECT_ATTEMPT],
            &[PROMPT, OFF_ROW, SOURCE_ROW],
        )
    }

    fn repair_invalid_display_argument(&mut self) -> Result<()> {
        const REPAIR_TAB: &str = "buffer-4.sql";
        const INVALID_ROW: &str = r" 1 |\x maybe ";
        const GUIDANCE: &str = "Enter on, off, or leave empty";

        self.send("new scratch tab for the invalid setting", b"\x0b=")?;
        self.expect(&[REPAIR_TAB, CONNECT_ATTEMPT], &[OFF_ROW])?;
        self.send("enter an invalid display argument", br"\x maybe")?;
        self.expect(&[REPAIR_TAB, INVALID_ROW, CONNECT_ATTEMPT], &[PROMPT])?;
        self.command(EDIT_ARGUMENTS)?;
        self.phase = "review the invalid argument and its correction guidance";
        self.expect(
            &[
                PROMPT,
                r"\x setting",
                "Replace: maybe|",
                GUIDANCE,
                "[Ctrl+E] Cancel",
                INVALID_ROW,
            ],
            &[COMMANDS, "[Enter] Apply", ON_ROW],
        )?;
        self.send("try Enter and then correct the invalid setting", b"\ron")?;
        self.expect(
            &[PROMPT, "Value: on|", "[Enter] Apply", INVALID_ROW],
            &["Replace: maybe|", GUIDANCE, ON_ROW],
        )?;
        self.send("apply the repaired argument without running it", b"\r")?;
        self.expect(
            &[REPAIR_TAB, ON_ROW, "Argument updated.", CONNECT_ATTEMPT],
            &[PROMPT, INVALID_ROW, GUIDANCE],
        )?;
        self.send("undo restores the invalid argument", b"\x1a")?;
        self.expect(
            &[REPAIR_TAB, INVALID_ROW, CONNECT_ATTEMPT],
            &[PROMPT, ON_ROW],
        )
    }

    fn journey(&mut self, destination: &Path) -> Result<()> {
        self.expect(&["Connection failed", CONNECT_ATTEMPT, SOURCE_ROW], &[TAB])?;
        self.review_saved_destination(destination)?;
        self.command(PREPARE)?;
        self.phase = "enter Prepare picker";
        self.expect(&[PREPARE, "Choose a command to edit"], &[COMMANDS])?;
        self.send("preview help in a new scratch tab", HELP.as_bytes())?;
        self.expect(
            &[
                PREPARE,
                &format!("> {HELP}|"),
                r"New scratch tab: \?",
                "[Enter] Stage",
            ],
            &[],
        )?;
        self.send("stage help without executing it", b"\r")?;
        self.expect(&[TAB, STAGED_ROW, CONNECT_ATTEMPT], &[PREPARE, SOURCE_ROW])?;
        self.removal_review()?;
        self.send("keep the staged directive with Ctrl+E", b"\x05")?;
        self.expect(&[TAB, STAGED_ROW, CONNECT_ATTEMPT], &[REMOVE])?;
        self.removal_review()?;
        self.send("remove only the reviewed directive", b"\r")?;
        self.expect(
            &[TAB, "psql command removed", CONNECT_ATTEMPT],
            &[REMOVE, STAGED_ROW],
        )?;
        self.send("undo restores the directive", b"\x1a")?;
        self.expect(&[TAB, STAGED_ROW, CONNECT_ATTEMPT], &[REMOVE])?;

        self.edit_display_argument()?;
        self.ran_help = true;
        self.send("run the restored local help command with Ctrl+R", b"\x12")?;
        self.expect(&[TAB, STAGED_ROW], &[CONNECT_ATTEMPT, REMOVE])?;
        self.send("quit with Ctrl+Q", b"\x11")?;
        // Leave stdin open until exit. An EOF-triggered exit cannot satisfy this phase.
        let until = self.deadline.min(Instant::now() + STEP);
        loop {
            self.refresh()?;
            if let Some(status) = self.child.try_wait()? {
                if !status.success() {
                    return Err(format!("bridge exited with {status}").into());
                }
                println!("Ctrl+Q: bridge exited successfully with stdin open");
                return Ok(());
            }
            if Instant::now() >= until {
                return Err("timeout waiting for Ctrl+Q exit".into());
            }
            sleep(POLL);
        }
    }

    fn reap_after_failure(&mut self) -> Result<()> {
        drop(self.child.stdin.take());
        for force in [false, true] {
            if self.child.try_wait()?.is_some() {
                return Ok(());
            }
            if force {
                self.child.kill()?;
            }
            let until = Instant::now() + Duration::from_secs(3);
            while Instant::now() < until {
                if self.child.try_wait()?.is_some() {
                    return Ok(());
                }
                sleep(POLL);
            }
        }
        Err("owned bridge did not exit within its cleanup deadline".into())
    }
}

fn print_failure_trace(bytes: &[u8]) {
    const EDGE: usize = 4096;
    const ROW: usize = 32;
    let prefix_end = EDGE.min(bytes.len());
    let tail_start = bytes.len().saturating_sub(EDGE).max(prefix_end);
    eprintln!(
        "Translated VT: {} bytes total, {} omitted; hex rows start at original byte offsets",
        bytes.len(),
        tail_start - prefix_end,
    );
    for (start, segment) in [
        (0, &bytes[..prefix_end]),
        (tail_start, &bytes[tail_start..]),
    ] {
        for (index, row) in segment.chunks(ROW).enumerate() {
            eprintln!("{:08x}: {row:02x?}", start + index * ROW);
        }
    }
}

fn run() -> Result<()> {
    let args: Vec<PathBuf> = env::args_os().skip(1).map(PathBuf::from).collect();
    let [bridge, client, root] = args.as_slice() else {
        return Err(
            "usage: driver <bridge exe> <absolute ignatius exe> <absolute owned fixture dir>"
                .into(),
        );
    };
    if !client.is_absolute() || !root.is_absolute() {
        return Err("client and fixture directory must be absolute".into());
    }
    fs::create_dir_all(root)?;
    let config = root.join("config");
    fs::create_dir(&config)?;
    fs::create_dir(root.join("data"))?;
    File::create_new(config.join("config.toml"))?.write_all(
        b"[ui]\ncompletion = false\nmouse = false\nreduced-motion = true\n[keys]\ndismiss = \"ctrl+e\"\n",
    )?;
    let draft = root.join("draft.sql");
    File::create_new(&draft)?.write_all(br"\h")?;
    let collection = config.join("queries").join("ops");
    fs::create_dir_all(&collection)?;
    let destination = collection.join("monthly.sql");
    File::create_new(&destination)?.write_all(PREVIOUS_SQL)?;
    let mut session = Session::start(bridge, client, root)?;
    if let Err(error) = session.journey(&destination) {
        eprintln!(
            "{} failed: {error}\nLast 120x32 frame:\n{}",
            session.phase, session.screen
        );
        print_failure_trace(&session.bytes);
        session.reap_after_failure()?;
        return Err(error);
    }
    if fs::read(&draft)? != br"\h" {
        return Err("guided operations changed draft.sql on disk".into());
    }
    println!("Original draft.sql preserved byte-for-byte.");
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("guided ConPTY smoke failed: {error}");
            ExitCode::FAILURE
        }
    }
}
