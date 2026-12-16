//! What every SQLite file of this crate is opened with.

use std::time::Duration;

use rusqlite::Connection;

/// How long a statement waits for the file's writer before it fails as busy.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// The settings SQLite does not keep in the file and every connection has to ask for again.
pub(crate) fn configure(conn: &Connection) -> rusqlite::Result<()> {
    conn.busy_timeout(BUSY_TIMEOUT)?;
    conn.pragma_update(None, "foreign_keys", true)
}
