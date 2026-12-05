use std::env;
use std::fmt;
use std::net::SocketAddr;
use std::time::Duration;

use crate::background::JobControl;
use crate::profile::Profile;

const DEFAULT_BIND_ADDRESS: &str = "127.0.0.1:8120";
const DEFAULT_SHUTDOWN_TIMEOUT_SECONDS: u64 = 30;
const DEFAULT_READINESS_INTERVAL_SECONDS: u64 = 5;
const MAX_SHUTDOWN_TIMEOUT_SECONDS: u64 = 300;
const MAX_READINESS_INTERVAL_SECONDS: u64 = 60;

/// SQLite database (`sqlite:` URL or file path), never included in debug output: the path
/// can name the user's home directory.
#[derive(Clone)]
pub struct DatabaseUrl(String);

impl DatabaseUrl {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for DatabaseUrl {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("[REDACTED]")
    }
}

/// Secret path prefix every route is served under (`THESIS_RUST_API_TOKEN`). The app makes a
/// new one each launch, so other processes on the device cannot use the loopback server.
/// Never included in debug output.
#[derive(Clone)]
pub struct ApiToken(String);

impl ApiToken {
    /// 32 to 128 characters from `A-Z a-z 0-9 - _`, so it is one URL path segment as is.
    pub fn parse(raw: &str) -> Option<Self> {
        let valid = (32..=128).contains(&raw.len())
            && raw
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_');
        valid.then(|| Self(raw.to_owned()))
    }

    /// A new random token: two version-4 UUIDs, 244 random bits.
    pub fn generate() -> Self {
        Self(format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        ))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ApiToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("[REDACTED]")
    }
}

/// Validated settings for the server.
#[derive(Clone)]
pub struct RuntimeConfig {
    pub(crate) database_url: DatabaseUrl,
    pub(crate) bind_address: SocketAddr,
    pub(crate) shutdown_timeout: Duration,
    pub(crate) readiness_interval: Duration,
    /// Whether RSS refresh and the jobs that fetch outside data run (`THESIS_RUST_INGESTION`,
    /// default on). Database-only and local-model jobs run either way.
    pub(crate) ingestion_enabled: bool,
    /// How much work runs at once (`THESIS_PROFILE`, `THESIS_JOB_SLOTS`).
    pub(crate) profile: Profile,
    pub(crate) api_token: Option<ApiToken>,
    /// Pauses job runs and serves on-demand refreshes for an embedding app.
    pub(crate) job_control: JobControl,
}

impl fmt::Debug for RuntimeConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RuntimeConfig")
            .field("database_url", &self.database_url)
            .field("bind_address", &self.bind_address)
            .field("shutdown_timeout", &self.shutdown_timeout)
            .field("readiness_interval", &self.readiness_interval)
            .field("ingestion_enabled", &self.ingestion_enabled)
            .field("profile", &self.profile)
            .field("api_token", &self.api_token)
            .field("job_control", &self.job_control)
            .finish()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeConfigError {
    MissingDatabaseUrl,
    InvalidDatabaseUrl,
    InvalidBindAddress,
    InvalidShutdownTimeout,
    InvalidReadinessInterval,
    InvalidProfile,
    InvalidJobSlots,
    InvalidApiToken,
}

impl fmt::Display for RuntimeConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::MissingDatabaseUrl => "set THESIS_RUST_DATABASE_URL or a database URL",
            Self::InvalidDatabaseUrl => "database URL must be a sqlite: URL or a SQLite file path",
            Self::InvalidBindAddress => "THESIS_RUST_BIND must be a socket address",
            Self::InvalidShutdownTimeout => {
                "THESIS_RUST_SHUTDOWN_TIMEOUT_SECONDS must be between 1 and 300"
            }
            Self::InvalidReadinessInterval => {
                "THESIS_RUST_READINESS_INTERVAL_SECONDS must be between 1 and 60"
            }
            Self::InvalidProfile => "THESIS_PROFILE must be desktop or phone",
            Self::InvalidJobSlots => "THESIS_JOB_SLOTS must be a whole number of at least 1",
            Self::InvalidApiToken => {
                "THESIS_RUST_API_TOKEN must be 32 to 128 letters, digits, - or _"
            }
        })
    }
}

impl std::error::Error for RuntimeConfigError {}

impl RuntimeConfig {
    /// Settings from the process environment.
    pub fn from_env() -> Result<Self, RuntimeConfigError> {
        Self::from_lookup(|name| env::var(name).ok())
    }

    /// Settings from `get`, which maps an environment variable name to its value. An embedding
    /// app passes its own values here instead of changing the process environment.
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, RuntimeConfigError> {
        let raw_database_url = get("THESIS_RUST_DATABASE_URL")
            .or_else(|| get("THESIS_DATABASE_URL"))
            .or_else(|| get("DATABASE_URL"))
            .ok_or(RuntimeConfigError::MissingDatabaseUrl)?;
        // Any other URL (a PostgreSQL one left in the environment, say) would otherwise be
        // opened as a file of that name.
        let other_scheme =
            raw_database_url.contains("://") && !raw_database_url.starts_with("sqlite:");
        if raw_database_url.trim().is_empty() || other_scheme {
            return Err(RuntimeConfigError::InvalidDatabaseUrl);
        }

        let bind_address = get("THESIS_RUST_BIND")
            .unwrap_or_else(|| DEFAULT_BIND_ADDRESS.to_owned())
            .parse::<SocketAddr>()
            .map_err(|_| RuntimeConfigError::InvalidBindAddress)?;
        let shutdown_seconds = parse_bounded_seconds(
            get("THESIS_RUST_SHUTDOWN_TIMEOUT_SECONDS"),
            DEFAULT_SHUTDOWN_TIMEOUT_SECONDS,
            MAX_SHUTDOWN_TIMEOUT_SECONDS,
        )
        .ok_or(RuntimeConfigError::InvalidShutdownTimeout)?;
        let readiness_seconds = parse_bounded_seconds(
            get("THESIS_RUST_READINESS_INTERVAL_SECONDS"),
            DEFAULT_READINESS_INTERVAL_SECONDS,
            MAX_READINESS_INTERVAL_SECONDS,
        )
        .ok_or(RuntimeConfigError::InvalidReadinessInterval)?;
        let profile = profile_from(get("THESIS_PROFILE"), get("THESIS_JOB_SLOTS"))?;
        let api_token = get("THESIS_RUST_API_TOKEN")
            .map(|raw| ApiToken::parse(&raw).ok_or(RuntimeConfigError::InvalidApiToken))
            .transpose()?;

        Ok(Self {
            database_url: DatabaseUrl(raw_database_url),
            bind_address,
            shutdown_timeout: Duration::from_secs(shutdown_seconds),
            readiness_interval: Duration::from_secs(readiness_seconds),
            ingestion_enabled: !matches!(
                get("THESIS_RUST_INGESTION").as_deref(),
                Some("0" | "false" | "False" | "")
            ),
            profile,
            api_token,
            job_control: JobControl::default(),
        })
    }

    /// Let `control` pause this server's job runs and ask it for a refresh.
    #[must_use]
    pub fn with_job_control(mut self, control: JobControl) -> Self {
        self.job_control = control;
        self
    }
}

fn profile_from(
    name: Option<String>,
    job_slots: Option<String>,
) -> Result<Profile, RuntimeConfigError> {
    let profile = match name {
        Some(name) => Profile::named(&name).ok_or(RuntimeConfigError::InvalidProfile)?,
        None => Profile::default(),
    };
    match job_slots {
        Some(slots) => match slots.trim().parse::<usize>() {
            Ok(slots) if slots >= 1 => Ok(profile.with_job_slots(slots)),
            _ => Err(RuntimeConfigError::InvalidJobSlots),
        },
        None => Ok(profile),
    }
}

fn parse_bounded_seconds(raw: Option<String>, default: u64, maximum: u64) -> Option<u64> {
    let Some(raw) = raw else {
        return Some(default);
    };
    let seconds = raw.parse::<u64>().ok()?;
    (1..=maximum).contains(&seconds).then_some(seconds)
}

#[cfg(test)]
mod tests {
    use super::{DatabaseUrl, RuntimeConfig, RuntimeConfigError};
    use crate::profile::Profile;

    fn config_with(database_url: &str) -> RuntimeConfig {
        RuntimeConfig::from_lookup(|name| match name {
            "THESIS_RUST_DATABASE_URL" => Some(database_url.to_owned()),
            _ => None,
        })
        .expect("runtime config")
    }

    #[test]
    fn config_redacts_database_credentials_from_debug_output() {
        let config = config_with("sqlite:///home/reader/secret-token/thesis.sqlite");
        let debug = format!("{config:?}");
        assert!(debug.contains("[REDACTED]"));
        assert!(!debug.contains("secret-token"));
        assert!(!debug.contains("reader"));
    }

    #[test]
    fn sqlite_urls_and_paths_are_accepted_and_other_schemes_refused() {
        for accepted in [
            "sqlite:///var/lib/thesis.sqlite",
            "sqlite://thesis.sqlite",
            "thesis.sqlite",
        ] {
            assert_eq!(config_with(accepted).database_url.as_str(), accepted);
        }
        for refused in [
            "postgresql://reader@db/thesis",
            "https://db.example/thesis",
            " ",
        ] {
            let result = RuntimeConfig::from_lookup(|name| {
                (name == "THESIS_RUST_DATABASE_URL").then(|| refused.to_owned())
            });
            assert!(
                matches!(result, Err(RuntimeConfigError::InvalidDatabaseUrl)),
                "{refused}"
            );
        }
    }

    #[test]
    fn rust_database_url_takes_precedence_over_python_fallbacks() {
        let config = RuntimeConfig::from_lookup(|name| match name {
            "THESIS_RUST_DATABASE_URL" => Some("rust.sqlite".to_owned()),
            "THESIS_DATABASE_URL" => Some("python.sqlite".to_owned()),
            _ => None,
        })
        .expect("runtime config");
        assert_eq!(config.database_url.as_str(), "rust.sqlite");
    }

    #[test]
    fn rejects_invalid_database_bind_and_unbounded_timeouts() {
        let missing_database = RuntimeConfig::from_lookup(|_| None);
        assert!(matches!(
            missing_database,
            Err(RuntimeConfigError::MissingDatabaseUrl)
        ));

        let invalid_database = RuntimeConfig::from_lookup(|name| match name {
            "THESIS_RUST_DATABASE_URL" => Some("https://db.example/thesis".to_owned()),
            _ => None,
        });
        assert!(matches!(
            invalid_database,
            Err(RuntimeConfigError::InvalidDatabaseUrl)
        ));

        let invalid_bind = RuntimeConfig::from_lookup(|name| match name {
            "THESIS_RUST_DATABASE_URL" => Some("thesis.sqlite".to_owned()),
            "THESIS_RUST_BIND" => Some("0.0.0.0".to_owned()),
            _ => None,
        });
        assert!(matches!(
            invalid_bind,
            Err(RuntimeConfigError::InvalidBindAddress)
        ));

        let unbounded_timeout = RuntimeConfig::from_lookup(|name| match name {
            "THESIS_RUST_DATABASE_URL" => Some("thesis.sqlite".to_owned()),
            "THESIS_RUST_SHUTDOWN_TIMEOUT_SECONDS" => Some("301".to_owned()),
            _ => None,
        });
        assert!(matches!(
            unbounded_timeout,
            Err(RuntimeConfigError::InvalidShutdownTimeout)
        ));
    }

    #[test]
    fn profile_comes_from_its_name_and_a_job_slot_override() {
        let config = |name: Option<&str>, slots: Option<&str>| {
            RuntimeConfig::from_lookup(|key| match key {
                "THESIS_RUST_DATABASE_URL" => Some("thesis.sqlite".to_owned()),
                "THESIS_PROFILE" => name.map(str::to_owned),
                "THESIS_JOB_SLOTS" => slots.map(str::to_owned),
                _ => None,
            })
        };
        assert_eq!(
            config(None, None).expect("default").profile,
            Profile::DESKTOP
        );
        assert_eq!(
            config(Some("phone"), None).expect("phone").profile,
            Profile::PHONE
        );
        assert_eq!(
            config(None, Some("3")).expect("slots").profile,
            Profile::DESKTOP.with_job_slots(3)
        );
        assert!(matches!(
            config(Some("watch"), None),
            Err(RuntimeConfigError::InvalidProfile)
        ));
        for slots in ["0", "two", "-1"] {
            assert!(matches!(
                config(None, Some(slots)),
                Err(RuntimeConfigError::InvalidJobSlots)
            ));
        }
    }

    #[test]
    fn database_url_debug_is_redacted_without_a_runtime_config() {
        let url = DatabaseUrl("/home/reader/secret/thesis.sqlite".to_owned());
        assert_eq!(format!("{url:?}"), "[REDACTED]");
    }

    #[test]
    fn the_api_token_is_validated_and_never_printed() {
        let token = super::ApiToken::generate();
        assert_eq!(token.as_str().len(), 64);
        let config = RuntimeConfig::from_lookup(|name| match name {
            "THESIS_RUST_DATABASE_URL" => Some("thesis.sqlite".to_owned()),
            "THESIS_RUST_API_TOKEN" => Some(token.as_str().to_owned()),
            _ => None,
        })
        .expect("runtime config");
        assert_eq!(
            config.api_token.as_ref().map(super::ApiToken::as_str),
            Some(token.as_str())
        );
        assert!(!format!("{config:?}").contains(token.as_str()));
        for refused in [
            "short",
            "has/slash/0123456789abcdef0123456789",
            &"a".repeat(129),
        ] {
            let error = RuntimeConfig::from_lookup(|name| match name {
                "THESIS_RUST_DATABASE_URL" => Some("thesis.sqlite".to_owned()),
                "THESIS_RUST_API_TOKEN" => Some(refused.to_owned()),
                _ => None,
            })
            .err();
            assert_eq!(
                error,
                Some(RuntimeConfigError::InvalidApiToken),
                "{refused}"
            );
        }
    }
}
