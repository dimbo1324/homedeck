use std::collections::HashMap;
use std::net::{SocketAddrV4, SocketAddrV6};
use std::path::Path;
use std::sync::Mutex;

use grammers_client::session::types::{
    ChannelKind, ChannelState, DcOption, PeerAuth, PeerId, PeerInfo, UpdateState, UpdatesState,
};
use grammers_client::session::{BoxFuture, Session, SessionData};
use rusqlite::{Connection, OptionalExtension, params};

const SCHEMA_VERSION: i64 = 1;

#[derive(Debug, thiserror::Error)]
pub enum SessionStoreError {
    #[error("session lock poisoned")]
    Poisoned,
    #[error("session database error: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("invalid socket address in session: {0}")]
    Addr(#[from] std::net::AddrParseError),
    #[error("invalid auth key length {0}")]
    AuthKeyLength(usize),
    #[error("invalid peer id {0} in session")]
    PeerId(i64),
    #[error("unsupported session schema version {0}")]
    Version(i64),
}

struct Cache {
    home_dc: i32,
    dc_options: HashMap<i32, DcOption>,
}

pub struct RusqliteSession {
    db: Mutex<Connection>,
    cache: Mutex<Cache>,
}

fn channel_kind_to_i64(kind: ChannelKind) -> i64 {
    kind as i64
}

fn channel_kind_from_i64(value: i64) -> Option<ChannelKind> {
    match value {
        1 => Some(ChannelKind::Broadcast),
        2 => Some(ChannelKind::Megagroup),
        3 => Some(ChannelKind::Gigagroup),
        4 => Some(ChannelKind::Community),
        _ => None,
    }
}

impl RusqliteSession {
    pub fn open(path: &Path) -> Result<Self, SessionStoreError> {
        Self::from_connection(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Self, SessionStoreError> {
        Self::from_connection(Connection::open_in_memory()?)
    }

    fn from_connection(conn: Connection) -> Result<Self, SessionStoreError> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "FULL")?;
        migrate(&conn)?;

        let defaults = SessionData::default();
        let home_dc = conn
            .query_row("SELECT dc_id FROM dc_home LIMIT 1", [], |row| row.get(0))
            .optional()?
            .unwrap_or(defaults.home_dc);

        let mut dc_options = defaults.dc_options;
        {
            let mut stmt = conn.prepare("SELECT dc_id, ipv4, ipv6, auth_key FROM dc_option")?;
            let rows = stmt.query_map([], |row| {
                Ok((
                    row.get::<_, i32>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<Vec<u8>>>(3)?,
                ))
            })?;
            for row in rows {
                let (id, ipv4, ipv6, auth_key) = row?;
                let auth_key = match auth_key {
                    None => None,
                    Some(bytes) => Some(
                        <[u8; 256]>::try_from(bytes.as_slice())
                            .map_err(|_| SessionStoreError::AuthKeyLength(bytes.len()))?,
                    ),
                };
                dc_options.insert(
                    id,
                    DcOption {
                        id,
                        ipv4: ipv4.parse::<SocketAddrV4>()?,
                        ipv6: ipv6.parse::<SocketAddrV6>()?,
                        auth_key,
                    },
                );
            }
        }

        Ok(Self {
            db: Mutex::new(conn),
            cache: Mutex::new(Cache {
                home_dc,
                dc_options,
            }),
        })
    }

    fn with_db<T>(
        &self,
        f: impl FnOnce(&mut Connection) -> Result<T, SessionStoreError>,
    ) -> Result<T, SessionStoreError> {
        let mut guard = self.db.lock().map_err(|_| SessionStoreError::Poisoned)?;
        f(&mut guard)
    }

    fn cache(&self) -> Result<std::sync::MutexGuard<'_, Cache>, SessionStoreError> {
        self.cache.lock().map_err(|_| SessionStoreError::Poisoned)
    }
}

fn migrate(conn: &Connection) -> Result<(), SessionStoreError> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    match version {
        0 => {
            let tx = conn.unchecked_transaction()?;
            tx.execute_batch(
                "CREATE TABLE dc_home (dc_id INTEGER NOT NULL);
                 CREATE TABLE dc_option (
                     dc_id INTEGER PRIMARY KEY,
                     ipv4 TEXT NOT NULL,
                     ipv6 TEXT NOT NULL,
                     auth_key BLOB);
                 CREATE TABLE peer (
                     peer_id INTEGER PRIMARY KEY,
                     access_hash INTEGER,
                     is_bot INTEGER,
                     is_self INTEGER,
                     channel_kind INTEGER);
                 CREATE TABLE update_state (
                     id INTEGER PRIMARY KEY CHECK (id = 1),
                     pts INTEGER NOT NULL,
                     qts INTEGER NOT NULL,
                     date INTEGER NOT NULL,
                     seq INTEGER NOT NULL);
                 CREATE TABLE channel_state (
                     channel_id INTEGER PRIMARY KEY,
                     pts INTEGER NOT NULL);",
            )?;
            tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            tx.commit()?;
            Ok(())
        }
        SCHEMA_VERSION => Ok(()),
        other => Err(SessionStoreError::Version(other)),
    }
}

fn upsert_peer(conn: &Connection, info: &PeerInfo) -> Result<(), SessionStoreError> {
    let peer_id = info.id().bot_api_dialog_id_unchecked();
    let existing = read_peer(conn, info.id())?;
    let merged = match existing {
        Some(mut existing) => {
            existing.extend_info(info);
            existing
        }
        None => info.clone(),
    };
    let (access_hash, is_bot, is_self, kind) = match &merged {
        PeerInfo::User {
            auth, bot, is_self, ..
        } => (
            auth.map(|a| a.hash()),
            bot.map(i64::from),
            is_self.map(i64::from),
            None,
        ),
        PeerInfo::Chat { .. } => (None, None, None, None),
        PeerInfo::Channel { auth, kind, .. } => (
            auth.map(|a| a.hash()),
            None,
            None,
            kind.map(channel_kind_to_i64),
        ),
    };
    conn.execute(
        "INSERT OR REPLACE INTO peer (peer_id, access_hash, is_bot, is_self, channel_kind)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![peer_id, access_hash, is_bot, is_self, kind],
    )?;
    Ok(())
}

fn row_to_info(
    peer_id: PeerId,
    access_hash: Option<i64>,
    is_bot: Option<i64>,
    is_self: Option<i64>,
    kind: Option<i64>,
) -> Result<PeerInfo, SessionStoreError> {
    let bare = peer_id.bare_id().ok_or(SessionStoreError::PeerId(
        peer_id.bot_api_dialog_id().unwrap_or(0),
    ))?;
    use grammers_client::session::types::PeerKind;
    Ok(match peer_id.kind() {
        PeerKind::User => PeerInfo::User {
            id: bare,
            auth: access_hash.map(PeerAuth::from_hash),
            bot: is_bot.map(|v| v != 0),
            is_self: is_self.map(|v| v != 0),
        },
        PeerKind::Chat => PeerInfo::Chat { id: bare },
        PeerKind::Channel => PeerInfo::Channel {
            id: bare,
            auth: access_hash.map(PeerAuth::from_hash),
            kind: kind.and_then(channel_kind_from_i64),
        },
    })
}

fn read_peer(conn: &Connection, peer: PeerId) -> Result<Option<PeerInfo>, SessionStoreError> {
    let sql_all = "SELECT peer_id, access_hash, is_bot, is_self, channel_kind FROM peer";
    let map = |row: &rusqlite::Row<'_>| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, Option<i64>>(1)?,
            row.get::<_, Option<i64>>(2)?,
            row.get::<_, Option<i64>>(3)?,
            row.get::<_, Option<i64>>(4)?,
        ))
    };
    let row = match peer.bot_api_dialog_id() {
        Some(id) => conn
            .query_row(&format!("{sql_all} WHERE peer_id = ?1"), [id], map)
            .optional()?,
        None => conn
            .query_row(&format!("{sql_all} WHERE is_self = 1 LIMIT 1"), [], map)
            .optional()?,
    };
    match row {
        None => Ok(None),
        Some((id, hash, bot, is_self, kind)) => {
            let peer_id =
                PeerId::from_bot_api_dialog_id(id).ok_or(SessionStoreError::PeerId(id))?;
            Ok(Some(row_to_info(peer_id, hash, bot, is_self, kind)?))
        }
    }
}

impl Session for RusqliteSession {
    type Error = SessionStoreError;

    fn home_dc_id(&self) -> Result<i32, Self::Error> {
        Ok(self.cache()?.home_dc)
    }

    fn set_home_dc_id(&self, dc_id: i32) -> BoxFuture<'_, Result<(), Self::Error>> {
        Box::pin(async move {
            self.cache()?.home_dc = dc_id;
            self.with_db(|conn| {
                let tx = conn.transaction()?;
                tx.execute("DELETE FROM dc_home", [])?;
                tx.execute("INSERT INTO dc_home (dc_id) VALUES (?1)", [dc_id])?;
                tx.commit()?;
                Ok(())
            })
        })
    }

    fn dc_option(&self, dc_id: i32) -> Result<Option<DcOption>, Self::Error> {
        Ok(self.cache()?.dc_options.get(&dc_id).cloned())
    }

    fn set_dc_option(&self, dc_option: &DcOption) -> BoxFuture<'_, Result<(), Self::Error>> {
        let dc_option = dc_option.clone();
        Box::pin(async move {
            self.cache()?
                .dc_options
                .insert(dc_option.id, dc_option.clone());
            self.with_db(|conn| {
                conn.execute(
                    "INSERT OR REPLACE INTO dc_option (dc_id, ipv4, ipv6, auth_key)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![
                        dc_option.id,
                        dc_option.ipv4.to_string(),
                        dc_option.ipv6.to_string(),
                        dc_option.auth_key.map(|key| key.to_vec()),
                    ],
                )?;
                Ok(())
            })
        })
    }

    fn peer(&self, peer: PeerId) -> BoxFuture<'_, Result<Option<PeerInfo>, Self::Error>> {
        Box::pin(async move { self.with_db(|conn| read_peer(conn, peer)) })
    }

    fn cache_peer(&self, peer: PeerInfo) -> BoxFuture<'_, Result<(), Self::Error>> {
        Box::pin(async move { self.with_db(|conn| upsert_peer(conn, &peer)) })
    }

    fn cache_peers(&self, peers: Vec<PeerInfo>) -> BoxFuture<'_, Result<(), Self::Error>> {
        Box::pin(async move {
            self.with_db(|conn| {
                let tx = conn.transaction()?;
                for peer in &peers {
                    upsert_peer(&tx, peer)?;
                }
                tx.commit()?;
                Ok(())
            })
        })
    }

    fn updates_state(&self) -> BoxFuture<'_, Result<UpdatesState, Self::Error>> {
        Box::pin(async move {
            self.with_db(|conn| {
                let mut state = conn
                    .query_row(
                        "SELECT pts, qts, date, seq FROM update_state WHERE id = 1",
                        [],
                        |row| {
                            Ok(UpdatesState {
                                pts: row.get(0)?,
                                qts: row.get(1)?,
                                date: row.get(2)?,
                                seq: row.get(3)?,
                                channels: Vec::new(),
                            })
                        },
                    )
                    .optional()?
                    .unwrap_or_default();
                let mut stmt = conn.prepare("SELECT channel_id, pts FROM channel_state")?;
                state.channels = stmt
                    .query_map([], |row| {
                        Ok(ChannelState {
                            id: row.get(0)?,
                            pts: row.get(1)?,
                        })
                    })?
                    .collect::<Result<_, _>>()?;
                Ok(state)
            })
        })
    }

    fn set_update_state(&self, update: UpdateState) -> BoxFuture<'_, Result<(), Self::Error>> {
        Box::pin(async move {
            self.with_db(|conn| {
                let tx = conn.transaction()?;
                match update {
                    UpdateState::All(state) => {
                        tx.execute(
                            "INSERT OR REPLACE INTO update_state (id, pts, qts, date, seq)
                             VALUES (1, ?1, ?2, ?3, ?4)",
                            params![state.pts, state.qts, state.date, state.seq],
                        )?;
                        tx.execute("DELETE FROM channel_state", [])?;
                        for channel in &state.channels {
                            tx.execute(
                                "INSERT INTO channel_state (channel_id, pts) VALUES (?1, ?2)",
                                params![channel.id, channel.pts],
                            )?;
                        }
                    }
                    UpdateState::Primary { pts, date, seq } => {
                        tx.execute(
                            "INSERT INTO update_state (id, pts, qts, date, seq)
                             VALUES (1, ?1, 0, ?2, ?3)
                             ON CONFLICT(id) DO UPDATE SET pts = ?1, date = ?2, seq = ?3",
                            params![pts, date, seq],
                        )?;
                    }
                    UpdateState::Secondary { qts } => {
                        tx.execute(
                            "INSERT INTO update_state (id, pts, qts, date, seq)
                             VALUES (1, 0, ?1, 0, 0)
                             ON CONFLICT(id) DO UPDATE SET qts = ?1",
                            params![qts],
                        )?;
                    }
                    UpdateState::Channel { id, pts } => {
                        tx.execute(
                            "INSERT OR REPLACE INTO channel_state (channel_id, pts)
                             VALUES (?1, ?2)",
                            params![id, pts],
                        )?;
                    }
                }
                tx.commit()?;
                Ok(())
            })
        })
    }
}
