// Entry point. Wires the Slint UI to the config store, system sampler and
// SSH session manager.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod allocator;

#[global_allocator]
static GLOBAL: allocator::Allocator = allocator::Allocator;
#[cfg(not(feature = "headless"))]
mod app;
mod automation;
mod cli;
mod config;
mod i18n;
#[cfg(not(feature = "headless"))]
mod layout;
mod logging;
#[cfg(any(test, not(feature = "headless")))]
mod session_test;
mod mcp;
#[cfg(not(feature = "headless"))]
mod rdp;
#[cfg(not(feature = "headless"))]
mod rdp_h264;
#[cfg(not(feature = "headless"))]
mod rdp_live;
#[cfg(not(feature = "headless"))]
mod rdp_share;
#[cfg(not(feature = "headless"))]
mod rdp_clip;
#[cfg(not(feature = "headless"))]
mod resource;
#[cfg(not(feature = "headless"))]
mod session;
mod sftp;
mod ssh;
#[cfg(not(feature = "headless"))]
mod terminal;
#[cfg(feature = "headless")]
#[path = "terminal/headless.rs"]
mod terminal;
mod tunnel;
#[cfg(not(feature = "headless"))]
mod ui;
#[cfg(not(feature = "headless"))]
mod update;
#[cfg(not(feature = "headless"))]
mod wallpaper;
#[cfg(not(feature = "headless"))]
mod webdav;

enum StartMode {
    Mcp,
    Cli,
    App,
    Version,
}

impl StartMode {
    fn detect(args: &[String]) -> Self {
        match args.get(1).map(String::as_str) {
            Some("mcp") if args.get(2).is_some_and(|arg| arg == "serve") => Self::Mcp,
            Some("cli") => Self::Cli,
            _ if args.iter().any(|arg| arg == "--version" || arg == "-V") => Self::Version,
            _ => Self::App,
        }
    }
}

fn main() -> anyhow::Result<()> {
    let mut args: Vec<String> = std::env::args().collect();
    // Started by a one-click update: let the previous process exit first (#390).
    #[cfg(not(feature = "headless"))]
    update::inplace::wait_for_previous(&mut args);
    if args.iter().any(|arg| arg == "--http-config") {
        anyhow::ensure!(args.iter().any(|arg| arg == "--data-dir") || std::env::var_os("MEATSHELL_DATA_DIR").is_some(),
            "HTTP service requires an explicitly selected --data-dir or MEATSHELL_DATA_DIR profile");
    }
    config::configure_profile(&mut args)?;
    if args.iter().any(|arg| arg == "--config-info") {
        let store = config::ConfigStore::load()?;
        println!(
            "{}",
            serde_json::json!({
                "executable": std::env::current_exe()?,
                "version": env!("CARGO_PKG_VERSION"),
                "data_dir": config::data_dir(),
                "session_count": store.sessions().len(),
            })
        );
        return Ok(());
    }

    let mode = StartMode::detect(&args);
    if matches!(mode, StartMode::Version) {
        println!("meatshell {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    init_tracing();

    match mode {
        StartMode::Mcp => mcp::run(&args),
        StartMode::Cli => cli::run(&args),
        #[cfg(feature = "headless")]
        StartMode::App => {
            anyhow::bail!("headless build: use meatshell cli help or meatshell mcp serve")
        }
        #[cfg(not(feature = "headless"))]
        StartMode::App => {
            // macOS defaults to Slint's CPU renderer. FemtoVG and Skia remain available
            // in Settings -> Interface -> Rendering for users who prefer GPU rendering.
            //
            // History: 0.4.10 force-set SLINT_BACKEND=winit-skia to work around femtovg's
            // CoreText font lookup failing on macOS 26 / Tahoe (all text vanished, #108).
            // That fix shipped without on-device verification and turned out to *break* a
            // different set of Macs (Apple Silicon M5 / 26.5): Skia couldn't resolve the
            // "PingFang SC" UI font and all text vanished there instead (#129). Icons
            // survived in both cases because Material Icons is an embedded font.
            //
            // Neither GPU renderer works for every macOS machine, so software rendering
            // is the compatibility default. Users can select FemtoVG or Skia under
            // Settings -> Interface -> Rendering. The
            // SLINT_BACKEND=winit-skia diagnostic override remains available and takes
            // precedence over the saved setting. The renderer-skia feature is compiled in
            // on macOS (see Cargo.toml), so switching does not require a rebuild.

            // ── IME policy ───────────────────────────────────────────────────────────
            // NOTE: We deliberately DO **NOT** call `ImmDisableIME` here.
            //
            // An earlier version disabled the IME for the whole Slint event-loop thread
            // to work around a vim `:q!` glitch (Chinese IMEs intercept letter keys and,
            // on a Shift press, discard the in-flight pinyin).  But disabling the IME
            // also makes 中文输入 completely impossible — there is no composition window
            // at all, which is exactly the "无法输入任何中文" bug.
            //
            // Chinese input now flows through the hidden `ime-input` TextInput in
            // terminal_view.slint: composition happens there, and committed text is
            // forwarded to the PTY via the `edited` callback.  The vim/Shift side-effects
            // are handled instead by the C0-marker + 3-layer Backspace filters in
            // `app::on_send_key`, so we no longer need (and must not use) ImmDisableIME.
            {
                // No subcommand means "launch the GUI", but the `cli` and `mcp serve`
                // entry points are obscure enough that most users (and agents) would
                // never guess they exist without reading the docs. When we were started
                // from an interactive terminal, point them at those entry points once,
                // on stderr so we never pollute stdout (CLI/MCP payloads or a caller's
                // pipe). Double-clicked launches have no attached terminal, so
                // `is_terminal()` is false and the hint stays silent.
                use std::io::IsTerminal;
                if std::io::stderr().is_terminal() {
                    eprintln!(
                        "MeatShell: launching the desktop GUI.\n  \
                         CLI (scripts/agents):  meatshell cli help\n  \
                         MCP server:            meatshell mcp serve"
                    );
                }
            }
            let intent = app::launch::parse(&args);
            app::run(intent)
        }
        StartMode::Version => unreachable!("handled above"),
    }
}

/// Set up tracing: stderr (honours RUST_LOG, default info) **plus** a capped
/// `error.log` file at WARN and above so users can send diagnostics — e.g. a
/// bastion disconnect reason — without setting RUST_LOG (#86).
fn init_tracing() {
    use tracing_subscriber::prelude::*;
    use tracing_subscriber::{fmt, EnvFilter};

    // Third-party noise routed through `log` → tracing: ICU4X data-error warnings
    // (icu_provider dependency) and fontdb's "malformed font" warning for fonts it
    // can't parse but harmlessly skips (e.g. Windows' mstmc.ttf). Silence on every
    // layer; keep fontdb at `error` so genuine failures still surface.
    fn quiet_noise(mut f: EnvFilter) -> EnvFilter {
        for d in [
            "icu_provider=off",
            "icu_segmenter=off",
            "icu_normalizer=off",
            "fontdb=error",
        ] {
            if let Ok(dir) = d.parse() {
                f = f.add_directive(dir);
            }
        }
        f
    }

    let env_filter =
        quiet_noise(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")));
    let stderr_layer = fmt::layer()
        .with_writer(std::io::stderr)
        .with_filter(env_filter);

    // One file, capped at 50 MiB, auto-overwriting when full (5 MiB was too
    // small to diagnose anything useful).
    let file_layer = logging::path()
        .and_then(|p| logging::CappedFile::open(p, 50 * 1024 * 1024).ok())
        .map(|cf| {
            fmt::layer()
                .with_ansi(false)
                .with_writer(logging::CappedWriter::new(cf))
                .with_filter(quiet_noise(EnvFilter::new("warn")))
        });

    tracing_subscriber::registry()
        .with(stderr_layer)
        .with(file_layer)
        .init();

    install_panic_logger();
}

/// Release builds use `panic = "abort"` and run without a console, so a panic
/// used to kill the app without a trace: the default hook only prints to
/// stderr (#544). Log the message, location and thread to `error.log` first,
/// then fall through to the default hook. The file writer is unbuffered, so the
/// line is on disk before the process aborts.
fn install_panic_logger() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let msg = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "<non-string panic payload>".to_string());
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "<unknown>".to_string());
        let thread = std::thread::current();
        let thread = thread.name().unwrap_or("<unnamed>");
        let version = env!("CARGO_PKG_VERSION");
        // Symbols are stripped in release, so a backtrace there is just raw
        // addresses; only spend the lines on it in debug builds.
        if cfg!(debug_assertions) {
            let bt = std::backtrace::Backtrace::force_capture();
            tracing::error!(%location, thread, version, "panic: {msg}\n{bt}");
        } else {
            tracing::error!(%location, thread, version, "panic: {msg}");
        }
        default_hook(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_start_mode() {
        let mcp = vec![
            "meatshell".to_string(),
            "mcp".to_string(),
            "serve".to_string(),
        ];
        assert!(matches!(StartMode::detect(&mcp), StartMode::Mcp));

        let cli = vec![
            "meatshell".to_string(),
            "cli".to_string(),
            "sessions".to_string(),
        ];
        assert!(matches!(StartMode::detect(&cli), StartMode::Cli));

        let version = vec!["meatshell".to_string(), "--version".to_string()];
        assert!(matches!(StartMode::detect(&version), StartMode::Version));

        let app = vec!["meatshell".to_string()];
        assert!(matches!(StartMode::detect(&app), StartMode::App));
    }
}
