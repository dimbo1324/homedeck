//! The download loop: raw `upload.getFile` requests, a byte counter, our own timeout, and the
//! hop to another data centre when the file lives there. The limit is checked on every chunk,
//! whatever the file's announced size.

use grammers_client::media::{Downloadable, Media};
use grammers_client::session::Session;
use grammers_client::{Client, InvocationError, tl};

use super::errors::{CALL_TIMEOUT, RPC_SEE_OTHER, call, classify};
use super::{MediaOutcome, MediaSink};
use crate::error::GatewayError;
use crate::session::RusqliteSession;

/// How many times a download follows the server to another data centre before it gives up.
const MAX_DC_MIGRATIONS: u8 = 3;

const DOWNLOAD_CHUNK: i32 = 512 * 1024;

pub(super) async fn download(
    client: &Client,
    session: &RusqliteSession,
    media: &Media,
    limit_bytes: u64,
    sink: &mut dyn MediaSink,
) -> Result<MediaOutcome, GatewayError> {
    match Downloadable::size(media) {
        Some(size) if (size as u64) <= limit_bytes => {}
        _ => return Ok(MediaOutcome::TooLarge),
    }
    let location = media
        .to_raw_input_location()
        .ok_or(GatewayError::Unexpected("not downloadable"))?;
    let home = session
        .home_dc_id()
        .map_err(|_| GatewayError::Unexpected("session"))?;
    let (mut dc, mut offset, mut bytes, mut copied, mut migrations) = (
        Downloadable::dc_id(media).unwrap_or(home),
        0i64,
        0u64,
        false,
        0u8,
    );
    loop {
        let request = tl::functions::upload::GetFile {
            precise: false,
            cdn_supported: false,
            location: location.clone(),
            offset,
            limit: DOWNLOAD_CHUNK,
        };
        match tokio::time::timeout(CALL_TIMEOUT, client.invoke_in_dc(dc, &request)).await {
            Err(_) => return Err(GatewayError::Timeout),
            Ok(Ok(tl::enums::upload::File::File(file))) => {
                let read = file.bytes.len() as u64;
                bytes += read;
                if bytes > limit_bytes {
                    return Ok(MediaOutcome::TooLarge);
                }
                sink.write(&file.bytes)
                    .map_err(|_| GatewayError::Unexpected("sink"))?;
                offset += i64::try_from(read).unwrap_or(0);
                if read < DOWNLOAD_CHUNK as u64 {
                    return Ok(MediaOutcome::Completed { bytes });
                }
            }
            Ok(Ok(tl::enums::upload::File::CdnRedirect(_))) => {
                return Err(GatewayError::Unexpected("cdn redirect"));
            }
            Ok(Err(InvocationError::Rpc(rpc)))
                if rpc.code == RPC_SEE_OTHER && migrations < MAX_DC_MIGRATIONS =>
            {
                dc = rpc
                    .value
                    .and_then(|value| i32::try_from(value).ok())
                    .ok_or(GatewayError::Unexpected("migrate without dc"))?;
                migrations += 1;
            }
            Ok(Err(InvocationError::Rpc(rpc)))
                if rpc.is("AUTH_KEY_UNREGISTERED") && dc != home && !copied =>
            {
                let exported =
                    call(client.invoke(&tl::functions::auth::ExportAuthorization { dc_id: dc }))
                        .await?;
                let tl::enums::auth::ExportedAuthorization::Authorization(exported) = exported;
                call(client.invoke_in_dc(
                    dc,
                    &tl::functions::auth::ImportAuthorization {
                        id: exported.id,
                        bytes: exported.bytes,
                    },
                ))
                .await?;
                copied = true;
            }
            Ok(Err(error)) => return Err(classify(&error)),
        }
    }
}
