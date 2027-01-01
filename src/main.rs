#![cfg_attr(windows, windows_subsystem = "windows", allow(dead_code))]

mod anim;
mod app;
mod cli;
mod clipboard;
mod config;
mod covers;
mod demo;
mod desktop;
mod dev;
mod front;
mod ipc;
mod launch;
mod library;
mod logs;
mod lyrics;
mod migrate;
mod now_playing;
mod origin;
mod overrides;
mod player;
#[cfg(not(windows))]
mod portal;
mod providers;
mod release_notes;
mod render;
mod setting_keys;
#[cfg(any(windows, test))]
mod setup;
mod spicy_bridge;
mod state;
mod term;
mod theme;
mod title;
mod tools;
mod tui;
mod ui;
mod update;
#[cfg(not(windows))]
mod widget;
#[cfg(windows)]
mod win;

use anyhow::Result;
use clap::{CommandFactory, Parser};

fn setup_base(global: &cli::GlobalArgs) {
    if global.base_directory.is_some() && global.temp_base_directory {
        cli::Cli::command()
            .error(
                clap::error::ErrorKind::ArgumentConflict,
                "use only one of --base-directory and --temp-base-directory",
            )
            .exit();
    }
    let base = match (&global.base_directory, global.temp_base_directory) {
        (Some(dir), _) => Some(config::prepare_base_dir(&library::expand_path(dir))),
        (None, true) => Some(config::create_temp_base_dir()),
        (None, false) => None,
    };
    match base {
        Some(Ok(dir)) => config::set_base_dir(dir),
        Some(Err(e)) => cli::fail(format!("{e:#}")),
        None => {}
    }
    if let Some(file) = &global.config {
        config::set_config_file(file_arg("--config", file));
    }
    if let Some(file) = &global.state_file {
        config::set_state_file(file_arg("--state-file", file));
    }
    if let Some(dir) = &global.cache_dir {
        config::set_cache_dir(dir_arg("--cache-dir", dir));
    }
    if let Some(dir) = &global.library_dir {
        config::set_library_dir(dir_arg("--library-dir", dir));
    }
    if let Some(file) = &global.socket {
        config::set_socket(file_arg("--socket", file));
    }
    if let Some(file) = &global.log_file {
        config::set_log_file(file_arg("--log-file", file));
    }
    if let Some(on) = global.log_stdout {
        config::set_log_stdout(on);
    }
}

fn log_app(name: String) {
    let mut cfg = config::Config::load().unwrap_or_default();
    overrides::apply(&mut cfg);
    let spicy = &cfg.providers.spicy_lyrics;
    logs::hide(&spicy.api_key);
    logs::hide(&spicy.effective_key());
    let options = logs::Options {
        name,
        level: cfg.logs.level.filter(),
        keep: cfg.logs.keep(),
        target: config::log_file().map_or(logs::Target::Folder, logs::Target::File),
        echo: if config::log_stdout().unwrap_or(true) { logs::Echo::Stdout } else { logs::Echo::Off },
    };
    if let Err(e) = logs::init(options) {
        cli::fail(e);
    }
}

fn log_command(global: &cli::GlobalArgs) {
    let (file, stdout) = (config::log_file(), config::log_stdout().unwrap_or(false));
    if global.log_level.is_none() && file.is_none() && !stdout {
        return;
    }
    let options = logs::Options {
        name: "command".into(),
        level: global.log_level.unwrap_or(config::LogLevel::Info).filter(),
        keep: None,
        echo: match (stdout, global.log_level) {
            (true, _) => logs::Echo::Stdout,
            (false, Some(_)) => logs::Echo::Stderr,
            (false, None) => logs::Echo::Off,
        },
        target: file.map_or(logs::Target::Nowhere, logs::Target::File),
    };
    if let Err(e) = logs::init(options) {
        cli::fail(e);
    }
}

fn dir_arg(flag: &str, value: &str) -> std::path::PathBuf {
    let path = library::expand_path(value);
    if path.exists() && !path.is_dir() {
        cli::fail(format!("{flag} needs a folder, {} is a file", path.display()));
    }
    path
}

fn file_arg(flag: &str, value: &str) -> std::path::PathBuf {
    let path = library::expand_path(value);
    if path.is_dir() {
        cli::fail(format!("{flag} needs a file, {} is a folder", path.display()));
    }
    path
}

#[cfg(not(windows))]
fn main() -> Result<()> {
    start()
}

#[cfg(windows)]
fn main() {
    if std::env::args_os().len() > 1 {
        win::console::attach();
    }
    win::identify();
    win::report_panics();
    let result = match setup::launch() {
        Some(launch) => tokio::runtime::Runtime::new().map_err(Into::into).and_then(|runtime| {
            let _guard = runtime.enter();
            launch.run().map(|code| std::process::exit(code))
        }),
        None => start(),
    };
    if let Err(e) = result {
        cli::fail(format!("{e:#}"));
    }
}

#[cfg(windows)]
fn unsupported(what: &str) -> ! {
    cli::fail(format!("{what} isn't supported on Windows yet. Run rhylo without a command to open the window."))
}

fn start() -> Result<()> {
    let mut args = cli::Cli::parse_from(dev::take_flag(std::env::args_os()));
    let (command, launch) = args.split();
    if matches!(command, Some(cli::Entry::Command(_))) && launch.any() {
        cli::Cli::command()
            .error(
                clap::error::ErrorKind::ArgumentConflict,
                "temporary settings only apply when starting the app, not to commands",
            )
            .exit();
    }
    if matches!(command, Some(cli::Entry::Tui)) && args.global.log_stdout == Some(true) {
        cli::Cli::command()
            .error(clap::error::ErrorKind::ArgumentConflict, "rhylo tui draws on the terminal, so its log can't be printed there")
            .exit();
    }
    let level = args.global.log_level.filter(|_| !matches!(command, Some(cli::Entry::Command(_))));
    let level = level.map(|l| overrides::make("logs.level", l.name(), "--log-level")).transpose();
    match launch.overrides().and_then(|mut list| {
        list.extend(level?);
        Ok(list)
    }) {
        Ok(list) => overrides::set(list),
        Err(e) => {
            cli::Cli::command().error(clap::error::ErrorKind::InvalidValue, e).exit();
        }
    }
    if matches!(command, Some(cli::Entry::SpicyBridge)) {
        std::process::exit(spicy_bridge::run());
    }
    #[cfg(windows)]
    match command {
        Some(cli::Entry::Tui) => unsupported("rhylo tui"),
        Some(cli::Entry::Widget(_)) => unsupported("rhylo widget"),
        _ => {}
    }
    setup_base(&args.global);
    let result = enter(command, &args.global);
    if let Err(e) = &result {
        log::error!("{e:#}");
    }
    logs::flush();
    result
}

fn enter(command: Option<cli::Entry>, global: &cli::GlobalArgs) -> Result<()> {
    let runtime = tokio::runtime::Runtime::new()?;
    match command {
        Some(cli::Entry::Command(command)) => {
            log_command(global);
            #[cfg(unix)]
            unsafe {
                libc::signal(libc::SIGPIPE, libc::SIG_DFL);
            }
            let code = runtime.block_on(cli::run(*command));
            logs::quit(code)
        }
        Some(cli::Entry::Tui) => {
            logs::silence_stdout(true);
            log_app("tui".into());
            let launch = launch::prepare(global.temp_base_directory, migrate::detect());
            runtime.block_on(tui::run(launch))
        }
        Some(cli::Entry::SpicyBridge) => Ok(()),
        #[cfg(windows)]
        Some(cli::Entry::Widget(_)) => Ok(()),
        #[cfg(not(windows))]
        Some(cli::Entry::Widget(widget)) => {
            let options = widget.options().unwrap_or_else(|e| cli::Cli::command().error(clap::error::ErrorKind::InvalidValue, e).exit());
            log_app(format!("widget-{}", options.name));
            let launch = launch::prepare(global.temp_base_directory, None);
            widget::run(options, launch, &runtime)
        }
        None => {
            log_app("window".into());
            let launch = launch::prepare(global.temp_base_directory, migrate::detect());
            desktop::run(launch, &runtime)
        }
    }
}
