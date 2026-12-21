//! `pg_dump` and `pg_restore`. The password reaches them only through the environment; the
//! output of a dump goes to a file through the child's standard output, and a restore reads
//! its piece from standard input, so neither tool needs a path the other side cannot see.

use std::ffi::OsString;
use std::path::Path;
use std::process::Stdio;

use server_common::env::PostgresEnv;
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

use super::error::BackupError;
use crate::input::clip;

const STDERR_CHARS: usize = 500;

/// What a dump takes: a whole section of the schema, or the data of some tables.
#[derive(Debug, Clone)]
pub(crate) enum Selection {
    Section(&'static str),
    Data(Vec<String>),
}

/// How the tools are started. In production they are the binaries of the image; a test runs
/// them inside the Postgres container, where the same major version is guaranteed.
#[derive(Debug, Clone, Default)]
pub(crate) struct PgTools {
    wrapper: Vec<OsString>,
    endpoint: Option<(String, u16)>,
}

impl PgTools {
    #[cfg(test)]
    pub(crate) fn in_container(container: &str) -> Self {
        Self {
            wrapper: ["docker", "exec", "-i", "-e", "PGPASSWORD", container]
                .map(OsString::from)
                .to_vec(),
            endpoint: Some(("127.0.0.1".to_string(), 5432)),
        }
    }

    #[cfg(test)]
    pub(crate) fn missing() -> Self {
        Self {
            wrapper: vec![OsString::from("homedeck-no-such-program")],
            endpoint: None,
        }
    }

    fn command(&self, program: &str, postgres: &PostgresEnv, database: &str) -> Command {
        let mut parts = self.wrapper.iter().cloned();
        let mut command = match parts.next() {
            Some(first) => {
                let mut command = Command::new(first);
                command.args(parts).arg(program);
                command
            }
            None => Command::new(program),
        };
        let (host, port) = self
            .endpoint
            .clone()
            .unwrap_or_else(|| (postgres.host.clone(), postgres.port));
        command
            .arg("--no-password")
            .args(["--host", &host])
            .args(["--port", &port.to_string()])
            .args(["--username", &postgres.user])
            .args(["--dbname", database])
            .env("PGPASSWORD", postgres.password.expose())
            .kill_on_drop(true);
        command
    }

    pub(crate) async fn dump(
        &self,
        postgres: &PostgresEnv,
        snapshot: &str,
        selection: &Selection,
        output: &Path,
        cancel: &CancellationToken,
    ) -> Result<(), BackupError> {
        let mut command = self.command("pg_dump", postgres, &postgres.database);
        command
            .arg("--format=custom")
            .arg(format!("--snapshot={snapshot}"));
        match selection {
            Selection::Section(section) => {
                command.arg(format!("--section={section}"));
            }
            Selection::Data(tables) => {
                command.arg("--section=data");
                for table in tables {
                    command.arg(format!("--table={table}"));
                }
            }
        }
        let file = std::fs::File::create(output)?;
        command
            .stdin(Stdio::null())
            .stdout(Stdio::from(file))
            .stderr(Stdio::piped());
        let result = run(command, cancel).await;
        if result.is_err() {
            let _ = tokio::fs::remove_file(output).await;
        }
        result.map_err(BackupError::Dump)
    }

    pub(crate) async fn restore(
        &self,
        postgres: &PostgresEnv,
        database: &str,
        input: &Path,
        cancel: &CancellationToken,
    ) -> Result<(), BackupError> {
        let mut command = self.command("pg_restore", postgres, database);
        command
            .args(["--no-owner", "--no-privileges", "--exit-on-error"])
            .stdin(Stdio::from(std::fs::File::open(input)?))
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        run(command, cancel).await.map_err(BackupError::Restore)
    }
}

async fn run(mut command: Command, cancel: &CancellationToken) -> Result<(), String> {
    let child = command.spawn().map_err(|error| error.to_string())?;
    let output = tokio::select! {
        output = child.wait_with_output() => output.map_err(|error| error.to_string())?,
        () = cancel.cancelled() => return Err("cancelled".to_string()),
    };
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    Err(clip(stderr.trim(), STDERR_CHARS))
}
