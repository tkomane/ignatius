//! Compare a terminal's `stty -g` readings from before and after a client.
//!
//! Every field must match except one bit. When a program puts a macOS terminal
//! back from raw to canonical mode, the kernel sets PENDIN in the local flags:
//! "retype pending input at the next read". It does so with nothing typed, and
//! setting the original attributes again cannot clear it. The next key, read or
//! select does, so a shell works as usual, and `less` leaves it set too.
//!
//! Whether `stty` still sees the bit after our client exits depends on timing.
//! The client's reader thread waits in select, up to 100 ms at a time, and stops
//! once the client is quitting. It clears the bit only if it is still waiting
//! when the terminal is restored, so a quit that a busy machine slows down can
//! leave it set. `tests/tty_attributes_contract.rs` shows that one ordinary line
//! read brings back the exact attributes.

/// PENDIN in macOS `<sys/termios.h>`. GNU `stty -g` has no `lflag=` field, so
/// Linux readings are compared whole.
const PENDIN: u32 = 0x2000_0000;

const REPORT: &str = "PTY-attributes ";

/// A shell script that runs `client` between two readings and reports both.
///
/// It exits with the client's status. The report repeats that status because
/// BSD script(1) can mask it.
pub fn script(setup: &str, client: &str) -> String {
    format!(
        r#"{setup} && before=$(stty -g) || exit
{client}
client=$?
after=$(stty -g)
echo "{REPORT}client=$client before=$before after=$after"
exit "$client""#
    )
}

/// The client's status and both readings, as the script reported them.
pub fn reported(transcript: &str) -> Option<(&str, &str, &str)> {
    let (_, report) = transcript.rsplit_once(REPORT)?;
    let mut fields = report.lines().next()?.split_whitespace();
    Some((
        fields.next()?.strip_prefix("client=")?,
        fields.next()?.strip_prefix("before=")?,
        fields.next()?.strip_prefix("after=")?,
    ))
}

/// Checks that the client succeeded and left the terminal as it found it.
pub fn check(transcript: &str) -> Result<(), String> {
    let (client, before, after) =
        reported(transcript).ok_or("the script reported no terminal attributes")?;
    if client == "0" && without_pendin(before) == without_pendin(after) {
        return Ok(());
    }
    Err(format!(
        "client exit status {client}\n  before {before}\n  after  {after}"
    ))
}

fn without_pendin(reading: &str) -> String {
    let fields = reading.split(':').map(|field| {
        field
            .strip_prefix("lflag=")
            .and_then(|flags| u32::from_str_radix(flags, 16).ok())
            .map_or_else(
                || field.to_owned(),
                |flags| format!("lflag={:x}", flags & !PENDIN),
            )
    });
    fields.collect::<Vec<_>>().join(":")
}
