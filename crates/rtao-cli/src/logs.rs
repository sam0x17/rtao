// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/logs.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
//! Application logging on stderr with Python's verbosity ladder.
//!
//! Library diagnostics never become CLI data. A reloadable filter avoids
//! stacked handlers on repeated initialization, and raw websocket frame DEBUG
//! events remain opt-in even when ordinary SDK DEBUG diagnostics are enabled.

use std::cell::Cell;
use std::fmt;
use std::future::Future;
use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use tracing::dispatcher::{self, DefaultGuard, Dispatch};
use tracing::{Level, Metadata, Subscriber};
use tracing_subscriber::fmt::{FmtContext, FormatEvent, FormatFields, format::Writer};
use tracing_subscriber::layer::{Context, SubscriberExt};
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::{Layer, Registry, reload};

use crate::output::{OutputSink, ProcessSink, Stream};

/// The upstream environment override, also recognized by rtao.
pub const ENV_VAR: &str = "BITTENSOR_LOG";

/// Diagnostic filtering derived from flags and the optional environment value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogPolicy {
    verbosity: u8,
    quiet: bool,
}

impl LogPolicy {
    /// Resolve exactly the Python environment override ladder.
    ///
    /// Whitespace and ASCII casing are ignored; unknown values leave flags
    /// intact. Explicit positive verbosity takes precedence over `--quiet`,
    /// matching `setup_logging`'s `if verbosity <= 0` branch.
    pub fn resolve(verbosity: u8, quiet: bool, environment: Option<&str>) -> Self {
        match environment
            .map(crate::prompt::python_strip)
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("error") => Self {
                verbosity: 0,
                quiet: true,
            },
            Some("warning") => Self {
                verbosity: 0,
                quiet: false,
            },
            Some("info") => Self {
                verbosity: 1,
                quiet: false,
            },
            Some("debug") => Self {
                verbosity: 2,
                quiet: false,
            },
            Some("trace") => Self {
                verbosity: 3,
                quiet: false,
            },
            _ => Self { verbosity, quiet },
        }
    }

    /// Effective inherited SDK level.
    pub fn level(self) -> Level {
        match self.verbosity {
            0 if self.quiet => Level::ERROR,
            0 => Level::WARN,
            1 => Level::INFO,
            _ => Level::DEBUG,
        }
    }

    /// Whether raw websocket frame DEBUG diagnostics are enabled.
    pub fn raw_frames(self) -> bool {
        self.verbosity >= 3
    }

    /// Whether verbose source-location diagnostics are requested.
    pub fn source_locations(self) -> bool {
        self.verbosity >= 2
    }

    /// Select SDK and opted-in websocket diagnostics without ambient root logs.
    pub fn enabled(self, target: &str, level: &Level) -> bool {
        if target == "rtao::rpc::raw"
            || target == "bittensor.transport.raw_websocket"
            || target.starts_with("bittensor.transport.raw_websocket.")
        {
            return *level
                <= if self.raw_frames() {
                    Level::DEBUG
                } else {
                    Level::INFO
                };
        }
        if target == "websockets"
            || target.starts_with("websockets.")
            || target.starts_with("websockets::")
        {
            return self.raw_frames() && *level <= Level::DEBUG;
        }
        let sdk = target == "rtao"
            || target.starts_with("rtao::")
            || target.starts_with("rtao_")
            || target == "bittensor"
            || target.starts_with("bittensor.");
        sdk && *level <= self.level()
    }
}

#[derive(Clone, Copy, Debug)]
struct DiagnosticFilter(LogPolicy);

impl<S: Subscriber> Layer<S> for DiagnosticFilter {
    fn enabled(&self, metadata: &Metadata<'_>, _context: Context<'_, S>) -> bool {
        self.0.enabled(metadata.target(), metadata.level())
    }

    fn register_callsite(
        &self,
        _metadata: &'static Metadata<'static>,
    ) -> tracing::subscriber::Interest {
        // The reload handle invalidates cached filtering when flags change.
        // Dynamic interest also admits event-specific target/level checks.
        tracing::subscriber::Interest::sometimes()
    }

    fn max_level_hint(&self) -> Option<tracing::metadata::LevelFilter> {
        Some(tracing::metadata::LevelFilter::DEBUG)
    }
}

/// Reload controller for an installed subscriber.
#[derive(Clone)]
pub struct LoggingController {
    filter: reload::Handle<DiagnosticFilter, Registry>,
    source_locations: Arc<AtomicBool>,
}

impl LoggingController {
    /// Replace filtering, without adding another subscriber or writer.
    pub fn configure(&self, policy: LogPolicy) -> Result<(), LoggingError> {
        self.filter
            .reload(DiagnosticFilter(policy))
            .map_err(|error| LoggingError(error.to_string()))?;
        self.source_locations
            .store(policy.source_locations(), Ordering::Relaxed);
        Ok(())
    }
}

struct DiagnosticFormat(Arc<AtomicBool>);

impl<S, N> FormatEvent<S, N> for DiagnosticFormat
where
    S: Subscriber + for<'lookup> LookupSpan<'lookup>,
    N: for<'writer> FormatFields<'writer> + 'static,
{
    fn format_event(
        &self,
        context: &FmtContext<'_, S, N>,
        writer: Writer<'_>,
        event: &tracing::Event<'_>,
    ) -> fmt::Result {
        let locations = self.0.load(Ordering::Relaxed);
        tracing_subscriber::fmt::format()
            .without_time()
            .with_target(false)
            .with_file(locations)
            .with_line_number(locations)
            .format_event(context, writer, event)
    }
}

/// CLI logging setup failed or a previously installed subscriber disappeared.
#[derive(Clone, Debug)]
pub struct LoggingError(String);

impl fmt::Display for LoggingError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for LoggingError {}

#[derive(Clone)]
struct SinkWriter(Arc<dyn OutputSink>);

impl Write for SinkWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.write(Stream::Stderr, bytes)?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Build a scoped subscriber with injected stderr; no global state changes.
///
/// Keep the returned controller alive if filtering will be reconfigured. This
/// API also lets embedding callers install logging in their own tracing scope.
pub fn subscriber(
    policy: LogPolicy,
    sink: Arc<dyn OutputSink>,
) -> (impl Subscriber + Send + Sync, LoggingController) {
    let (filter, handle) = reload::Layer::new(DiagnosticFilter(policy));
    let source_locations = Arc::new(AtomicBool::new(policy.source_locations()));
    let format = tracing_subscriber::fmt::layer()
        .with_ansi(false)
        .event_format(DiagnosticFormat(source_locations.clone()))
        .with_writer(move || SinkWriter(sink.clone()));
    (
        Registry::default().with(filter).with(format),
        LoggingController {
            filter: handle,
            source_locations,
        },
    )
}

thread_local! {
    static CLI_WORKER_LOGGING: Cell<Option<DefaultGuard>> = const { Cell::new(None) };
}

/// Scope diagnostics to the caller and the invocation's Tokio workers.
/// The transport and head watchers spawn their own tasks, so scoping only
/// the foreground future would lose their diagnostics.
pub(crate) fn run_invocation<T>(
    dispatch: Dispatch,
    invocation: impl Future<Output = T>,
) -> io::Result<T> {
    let worker_dispatch = dispatch.clone();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .on_thread_start(move || {
            CLI_WORKER_LOGGING.set(Some(dispatcher::set_default(&worker_dispatch)));
        })
        .on_thread_stop(|| CLI_WORKER_LOGGING.set(None))
        .build()?;
    Ok(dispatcher::with_default(&dispatch, move || {
        let result = runtime.block_on(invocation);
        drop(runtime);
        result
    }))
}

static INSTALLED: OnceLock<Mutex<Option<LoggingController>>> = OnceLock::new();

/// Set up process logging exactly once; later calls replace the effective policy.
///
/// Existing host tracing subscribers are preserved: conflicting first setup
/// returns an error instead of silently replacing or duplicating host logging.
pub fn setup_logging(verbosity: u8, quiet: bool) -> Result<(), LoggingError> {
    let environment = std::env::var(ENV_VAR).ok();
    let policy = LogPolicy::resolve(verbosity, quiet, environment.as_deref());
    let lock = INSTALLED.get_or_init(|| Mutex::new(None));
    let mut installed = lock
        .lock()
        .map_err(|_| LoggingError("CLI logging initialization poisoned".into()))?;
    if let Some(controller) = installed.as_ref() {
        return controller.configure(policy);
    }
    let (subscriber, controller) = subscriber(policy, Arc::new(ProcessSink));
    tracing::subscriber::set_global_default(subscriber)
        .map_err(|error| LoggingError(error.to_string()))?;
    *installed = Some(controller);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::output::MemorySink;

    #[test]
    fn invocation_logs_foreground_and_worker_diagnostics_and_restores_host()
    -> Result<(), Box<dyn std::error::Error>> {
        let host_sink = MemorySink::default();
        let cli_sink = MemorySink::default();
        let (host, _) = subscriber(
            LogPolicy::resolve(1, false, None),
            Arc::new(host_sink.clone()),
        );
        let (cli, controller) = subscriber(
            LogPolicy::resolve(3, false, None),
            Arc::new(cli_sink.clone()),
        );
        tracing::subscriber::with_default(host, || -> Result<(), Box<dyn std::error::Error>> {
            tracing::info!(target: "rtao::test", "host before invocation");
            run_invocation(Dispatch::new(cli), async {
                tracing::info!(target: "rtao::test", "foreground diagnostic");
                tokio::spawn(async {
                    tracing::debug!(target: "rtao::rpc::raw", "transport diagnostic");
                })
                .await?;
                tokio::task::spawn_blocking(|| {
                    tracing::info!(target: "rtao::test", "blocking worker diagnostic");
                })
                .await?;
                controller.configure(LogPolicy::resolve(0, true, None))?;
                tokio::spawn(async {
                    tracing::debug!(target: "rtao::rpc::raw", "suppressed after reload");
                })
                .await?;
                Ok::<_, Box<dyn std::error::Error>>(())
            })??;
            tracing::info!(target: "rtao::test", "host after invocation");
            Ok(())
        })?;

        let host_text = host_sink.text(Stream::Stderr)?;
        let cli_text = cli_sink.text(Stream::Stderr)?;
        assert!(host_text.contains("host before invocation"));
        assert!(host_text.contains("host after invocation"));
        for diagnostic in [
            "foreground diagnostic",
            "transport diagnostic",
            "blocking worker diagnostic",
        ] {
            assert!(cli_text.contains(diagnostic), "{cli_text}");
            assert!(!host_text.contains(diagnostic), "{host_text}");
        }
        assert!(!cli_text.contains("host "), "{cli_text}");
        assert!(!cli_text.contains("suppressed after reload"), "{cli_text}");
        assert!(cli_sink.text(Stream::Stdout)?.is_empty());
        Ok(())
    }
}
