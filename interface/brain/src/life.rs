//! From the start to the end of the brain.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use jarvis_base::broken;
use jarvis_base::ending::stop_all;
use jarvis_base::only;
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;

use crate::{NOT_STARTED, house};

/// For one part, and for all of them together: a part that hangs must not keep JARVIS from ending.
const PART: Duration = Duration::from_secs(10);
const ALL: Duration = Duration::from_secs(30);
/// More would only wait: the work is waiting for other programs and the internet.
const THREADS: usize = 2;

/// Something broke in a way nobody expected. What was half done is not known,
/// so JARVIS saves, ends and says so with exit code 1 (system/crashPolicy.ts).
static BROKEN: AtomicBool = AtomicBool::new(false);
static END: OnceLock<Stop> = OnceLock::new();

/// What a run of the brain is for.
#[derive(Clone, Copy)]
pub enum For<'a> {
    /// Starts, waits so long, and ends. It touches nothing.
    ATry(Duration),
    /// All of JARVIS, in this folder.
    Jarvis(&'a Path),
}

/// Returns the exit code.
pub fn live(data: &Path, settings: &Settings, what: For<'_>) -> u8 {
    let start = Instant::now();
    let _only = match only::claim(data) {
        Ok(only) => only,
        Err(fault) => {
            tracing::error!("Not started: {fault}.");
            return NOT_STARTED;
        }
    };
    if matches!(what, For::ATry(_)) && only::is_taken(voice_port(settings)) {
        tracing::info!("The old brain is running. This one only starts and stops, and touches nothing.");
    }
    let stop = END.get_or_init(Stop::new).clone();
    std::panic::set_hook(Box::new(|broken| {
        let Some(why) = broken::happened(broken) else {
            // The call of a tool failed, and says so itself.
            return;
        };
        BROKEN.store(true, Ordering::SeqCst);
        tracing::error!("Something broke: {why}. JARVIS saves and ends.");
        if let Some(end) = END.get() {
            end.stop("something broke");
        }
    }));
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(THREADS)
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(e) => {
            tracing::error!("Not started: {e}.");
            return NOT_STARTED;
        }
    };
    let failed = runtime.block_on(async {
        tokio::spawn(wait_for_the_end(stop.clone()));
        let steps = match what {
            For::ATry(_) => Vec::new(),
            For::Jarvis(jarvis) => match house::build(jarvis, data, settings.clone(), &stop).await {
                Ok(built) => built.begin().await,
                Err(why) => {
                    tracing::error!("Not started: {why}.");
                    return Err(());
                }
            },
        };
        tracing::info!("Ready after {} ms.", start.elapsed().as_millis());
        // Only in a program built for tests.
        #[cfg(debug_assertions)]
        if settings.is_on("JARVIS_TEST_BREAK") {
            tokio::spawn(async { panic!("a test, with password=hunter22") });
        }
        if let For::ATry(limit) = what {
            let _ = tokio::time::timeout(limit, stop.stopped()).await;
            stop.stop("the try is over");
        }
        stop.stopped().await;

        tracing::info!("Ending ({}).", stop.why());
        end_anyway_after(ALL);
        Ok(stop_all(steps, PART).await)
    });
    runtime.shutdown_timeout(Duration::from_secs(1));
    let Ok(failed) = failed else {
        return NOT_STARTED;
    };

    if BROKEN.load(Ordering::SeqCst) {
        tracing::error!("Ended after a mistake (exit code 1).");
        return 1;
    }
    if failed.is_empty() {
        tracing::info!("Ended cleanly after {} ms.", start.elapsed().as_millis());
    } else {
        let names: Vec<&str> = failed.iter().map(|one| one.name).collect();
        tracing::warn!("Ended, but this did not stop cleanly: {}.", names.join(", "));
    }
    0
}

fn voice_port(settings: &Settings) -> SocketAddr {
    let port = settings.whole("BRIDGE_PORT", 9000, 1024, 65535);
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), u16::try_from(port).unwrap_or(9000))
}

fn end_anyway_after(limit: Duration) {
    let _ = std::thread::Builder::new().name("jarvis-end".into()).spawn(move || {
        std::thread::sleep(limit);
        std::process::exit(1);
    });
}

#[cfg(windows)]
async fn wait_for_the_end(stop: Stop) {
    use tokio::signal::windows;
    let (Ok(mut c), Ok(mut brk), Ok(mut close), Ok(mut off), Ok(mut down)) = (
        windows::ctrl_c(),
        windows::ctrl_break(),
        windows::ctrl_close(),
        windows::ctrl_logoff(),
        windows::ctrl_shutdown(),
    ) else {
        tracing::warn!("Ctrl+C cannot be noticed.");
        return;
    };
    let why = tokio::select! {
        _ = c.recv() => "Ctrl+C",
        _ = brk.recv() => "Ctrl+Break",
        _ = close.recv() => "the window was closed",
        _ = off.recv() => "the owner signs out",
        _ = down.recv() => "Windows shuts down",
    };
    stop.stop(why);
}

#[cfg(unix)]
async fn wait_for_the_end(stop: Stop) {
    use tokio::signal::unix::{SignalKind, signal};
    let (Ok(mut int), Ok(mut term)) = (signal(SignalKind::interrupt()), signal(SignalKind::terminate())) else {
        tracing::warn!("Ctrl+C cannot be noticed.");
        return;
    };
    let why = tokio::select! {
        _ = int.recv() => "Ctrl+C",
        _ = term.recv() => "SIGTERM",
    };
    stop.stop(why);
}
