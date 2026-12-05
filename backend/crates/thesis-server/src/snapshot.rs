//! Seeding a new install from a desktop database (`docs/plans/android/00-plan.md`, phase 7).
//!
//! `thesis-server snapshot share` writes a compact copy of the database and serves only that
//! file on the local network, under a path with a random code, until Ctrl-C or
//! [`SHARE_TIME_LIMIT`]. The Android app downloads it on first run with [`install`].

use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::{Path as UrlPath, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use futures_util::StreamExt;
use thesis_db::{inspect_snapshot, newest_migration, Database, SnapshotSummary};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio_util::io::ReaderStream;

use crate::{RuntimeConfig, ServerError};

/// The port `snapshot share` listens on unless told otherwise.
pub const SHARE_PORT: u16 = 8765;
/// `snapshot share` stops by itself after this long.
pub const SHARE_TIME_LIMIT: Duration = Duration::from_secs(30 * 60);
/// Wrong codes tolerated before the share refuses every request.
const MAX_WRONG_CODES: usize = 20;
/// Hex digits in the download code (48 random bits).
const CODE_LENGTH: usize = 12;

/// Write a consistent copy of the configured database to `out`, which must not exist.
pub async fn export(config: &RuntimeConfig, out: &Path) -> Result<SnapshotSummary, ServerError> {
    let database = Database::connect(config.database_url.as_str()).await?;
    database.snapshot_into(out).await?;
    database.close().await;
    Ok(inspect_snapshot(out).await?)
}

struct Shared {
    file: PathBuf,
    code: String,
    wrong_codes: AtomicUsize,
}

async fn download(State(shared): State<Arc<Shared>>, UrlPath(code): UrlPath<String>) -> Response {
    if shared.wrong_codes.load(Ordering::Relaxed) >= MAX_WRONG_CODES {
        return StatusCode::GONE.into_response();
    }
    if code != shared.code {
        shared.wrong_codes.fetch_add(1, Ordering::Relaxed);
        return StatusCode::NOT_FOUND.into_response();
    }
    let opened = tokio::fs::File::open(&shared.file).await;
    let Ok((file, length)) = (match opened {
        Ok(file) => file.metadata().await.map(|metadata| (file, metadata.len())),
        Err(error) => Err(error),
    }) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    tracing::info!(bytes = length, "snapshot download started");
    (
        [
            (header::CONTENT_TYPE, "application/vnd.sqlite3".to_owned()),
            (header::CONTENT_LENGTH, length.to_string()),
        ],
        Body::from_stream(ReaderStream::new(file)),
    )
        .into_response()
}

/// The address other machines on the local network reach this one at: the source address
/// of a route to a documentation-only IP (connecting a UDP socket sends nothing).
fn lan_address(bind: SocketAddr) -> IpAddr {
    if !bind.ip().is_unspecified() {
        return bind.ip();
    }
    UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .and_then(|socket| {
            socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9))?;
            socket.local_addr()
        })
        .map_or(IpAddr::V4(Ipv4Addr::LOCALHOST), |address| address.ip())
}

/// A snapshot file ready to serve, and the code that downloads it.
pub struct PreparedShare {
    file: PathBuf,
    pub code: String,
    pub summary: SnapshotSummary,
    pub bytes: u64,
}

/// Write a snapshot of the configured database under `data_dir/snapshots` and draw its code.
pub async fn prepare_share(
    config: &RuntimeConfig,
    data_dir: &Path,
) -> Result<PreparedShare, ServerError> {
    let directory = data_dir.join("snapshots");
    tokio::fs::create_dir_all(&directory).await?;
    let file = directory.join(format!("{}.sqlite", uuid::Uuid::new_v4().simple()));
    let summary = export(config, &file).await?;
    let bytes = tokio::fs::metadata(&file).await?.len();
    let code = uuid::Uuid::new_v4().simple().to_string()[..CODE_LENGTH].to_owned();
    Ok(PreparedShare {
        file,
        code,
        summary,
        bytes,
    })
}

/// Serve `prepared` on `listener` until `shutdown` resolves or [`SHARE_TIME_LIMIT`] passes,
/// then delete the snapshot file.
pub async fn serve_share(
    prepared: PreparedShare,
    listener: TcpListener,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> Result<(), ServerError> {
    let file = prepared.file.clone();
    let shared = Arc::new(Shared {
        file: prepared.file,
        code: prepared.code,
        wrong_codes: AtomicUsize::new(0),
    });
    let app = Router::new()
        .route("/snapshot/{code}", get(download))
        .with_state(shared);
    let stop = async move {
        tokio::select! {
            () = shutdown => {}
            () = tokio::time::sleep(SHARE_TIME_LIMIT) => {}
        }
    };
    let served = axum::serve(listener, app)
        .with_graceful_shutdown(stop)
        .await;
    tokio::fs::remove_file(&file).await?;
    Ok(served?)
}

/// `thesis-server snapshot share`: prepare a snapshot, print the address to enter in the app
/// and serve it on `bind`.
pub async fn share(
    config: &RuntimeConfig,
    data_dir: &Path,
    bind: SocketAddr,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> Result<(), ServerError> {
    let prepared = prepare_share(config, data_dir).await?;
    let listener = TcpListener::bind(bind).await?;
    let port = listener.local_addr()?.port();
    println!(
        "Snapshot: {} articles, schema {}, {} MB.",
        prepared.summary.articles,
        prepared.summary.latest_migration,
        prepared.bytes / 1_000_000
    );
    println!(
        "Enter this address in the app: http://{}:{port}/snapshot/{}",
        lan_address(bind),
        prepared.code
    );
    println!(
        "Stop with Ctrl-C; it stops by itself after {} minutes.",
        SHARE_TIME_LIMIT.as_secs() / 60
    );
    serve_share(prepared, listener, shutdown).await
}

async fn download_into(
    url: &str,
    partial: &Path,
    progress: &mut (impl FnMut(u64, Option<u64>) + Send),
) -> Result<SnapshotSummary, ServerError> {
    let response = reqwest::get(url).await?.error_for_status()?;
    let total = response.content_length();
    let mut file = tokio::fs::File::create(partial).await?;
    let mut body = response.bytes_stream();
    let mut written = 0_u64;
    while let Some(chunk) = body.next().await {
        let chunk = chunk?;
        file.write_all(&chunk).await?;
        written += chunk.len() as u64;
        progress(written, total);
    }
    file.sync_all().await?;
    drop(file);
    let summary = inspect_snapshot(partial).await?;
    let newest = newest_migration();
    if summary.latest_migration > newest {
        return Err(format!(
            "the snapshot has schema {} but this app knows only up to {newest}; update the app",
            summary.latest_migration
        )
        .into());
    }
    Ok(summary)
}

/// Download the snapshot at `url` and install it as the database at `database`, which must
/// not exist yet. `progress` gets the bytes received and the total when the server sent one.
/// The file is checked before it is moved into place; a failed download leaves nothing.
pub async fn install(
    url: &str,
    database: &Path,
    mut progress: impl FnMut(u64, Option<u64>) + Send,
) -> Result<SnapshotSummary, ServerError> {
    if tokio::fs::try_exists(database).await? {
        return Err(format!("{} already exists", database.display()).into());
    }
    let partial = database.with_extension("sqlite.download");
    match download_into(url, &partial, &mut progress).await {
        Ok(summary) => {
            tokio::fs::rename(&partial, database).await?;
            Ok(summary)
        }
        Err(error) => {
            let _ = tokio::fs::remove_file(&partial).await;
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{install, prepare_share, serve_share};
    use crate::RuntimeConfig;
    use std::collections::HashMap;
    use std::net::Ipv4Addr;
    use std::path::{Path, PathBuf};
    use thesis_db::{newest_migration, Database};

    fn config_for(database: &Path) -> RuntimeConfig {
        let settings =
            HashMap::from([("THESIS_RUST_DATABASE_URL", database.display().to_string())]);
        RuntimeConfig::from_lookup(|name| settings.get(name).cloned()).expect("settings")
    }

    fn scratch_dir() -> PathBuf {
        let directory = std::env::temp_dir().join(format!("snapshot-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&directory).expect("scratch directory");
        directory
    }

    #[tokio::test]
    async fn a_shared_snapshot_installs_once_with_its_code() {
        let directory = scratch_dir();
        let desktop = directory.join("desktop.sqlite");
        let database = Database::connect(desktop.to_str().expect("UTF-8"))
            .await
            .expect("database");
        database.migrate().await.expect("migrations");
        database.close().await;

        let prepared = prepare_share(&config_for(&desktop), &directory)
            .await
            .expect("snapshot");
        assert_eq!(prepared.summary.latest_migration, newest_migration());
        let code = prepared.code.clone();
        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .expect("port");
        let address = listener.local_addr().expect("address");
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let serving = tokio::spawn(serve_share(prepared, listener, async move {
            let _ = stopped.await;
        }));

        let phone = directory.join("phone.sqlite");
        let wrong = install(
            &format!("http://{address}/snapshot/x{code}"),
            &phone,
            |_, _| {},
        )
        .await;
        assert!(wrong.is_err(), "a wrong code downloads nothing");
        assert!(!phone.exists(), "a failed download leaves no database");

        let mut received = (0, None);
        let summary = install(
            &format!("http://{address}/snapshot/{code}"),
            &phone,
            |done, total| {
                received = (done, total);
            },
        )
        .await
        .expect("install");
        assert_eq!(summary.latest_migration, newest_migration());
        assert_eq!(received.1, Some(received.0), "the whole file arrived");
        let again = install(
            &format!("http://{address}/snapshot/{code}"),
            &phone,
            |_, _| {},
        )
        .await;
        assert!(again.is_err(), "an existing database is never replaced");

        let _ = stop.send(());
        serving.await.expect("share task").expect("share");
        let left = std::fs::read_dir(directory.join("snapshots"))
            .expect("snapshots")
            .count();
        assert_eq!(left, 0, "the shared file is deleted when sharing stops");
        std::fs::remove_dir_all(&directory).expect("cleanup");
    }
}
