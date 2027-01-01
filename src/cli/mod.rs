mod library;
mod logs;
mod now_playing;
mod paths;
pub mod providers;
mod settings;
mod update;
pub mod widget;

use clap::{Args, Parser, Subcommand};

use crate::config::{Config, LogLevel};

#[derive(Parser, Debug)]
#[command(
    name = "rhylo",
    version,
    about = "Synced lyrics for whatever is playing, in a window or in your terminal",
    after_help = "Without a command, Rhylo opens a window with the lyrics of the playing song; rhylo tui shows them in this terminal.\nEverything else is configured inside the app (press Esc)."
)]
pub struct Cli {
    #[command(flatten)]
    pub global: GlobalArgs,
    #[command(flatten)]
    pub launch: LaunchArgs,
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Args, Debug, Default)]
#[command(next_help_heading = "Temporary settings (locked in the app, never saved)")]
pub struct LaunchArgs {
    #[arg(
        long = "set",
        value_name = "KEY=VALUE",
        allow_hyphen_values = true,
        help = "Start with a setting changed just for this session, e.g. --set appearance.style=flow (see rhylo settings list); repeat it for more"
    )]
    pub set: Vec<String>,
    #[arg(long, value_name = "cell|pixel", help = "Use this renderer for this session")]
    pub renderer: Option<String>,
    #[arg(long, value_name = "rise|flow", help = "Use this animation style for this session")]
    pub style: Option<String>,
    #[arg(long, value_name = "rhylo|spicy-lyrics", help = "Use this look preset for this session")]
    pub preset: Option<String>,
    #[arg(long, value_name = "NAME", value_parser = non_empty, help = "Only follow this player for this session: a process name, MPRIS bus name or player identity")]
    pub player: Option<String>,
    #[arg(long, value_name = "MS", allow_negative_numbers = true, help = "Use this global sync offset in milliseconds for this session; positive shows lines earlier")]
    pub offset: Option<i64>,
    #[arg(long, help = "Keep Rhylo read-only for this session: no play, pause, seek or skip")]
    pub no_controls: bool,
}

impl LaunchArgs {
    fn shortcuts(&self) -> Vec<(&'static str, &'static str, String)> {
        let mut out = Vec::new();
        if let Some(v) = &self.preset {
            out.push(("--preset", crate::ui::settings::PRESET_KEY, v.clone()));
        }
        if let Some(v) = &self.renderer {
            out.push(("--renderer", "appearance.renderer", v.clone()));
        }
        if let Some(v) = &self.style {
            out.push(("--style", "appearance.style", v.clone()));
        }
        if let Some(v) = &self.player {
            out.push(("--player", "player.mode", "fixed".into()));
            out.push(("--player", "player.target", v.clone()));
        }
        if let Some(v) = self.offset {
            out.push(("--offset", "sync.offsetMs", v.to_string()));
        }
        if self.no_controls {
            out.push(("--no-controls", "controls.enabled", "off".into()));
        }
        out
    }

    pub fn overrides(&self) -> Result<Vec<crate::overrides::Override>, String> {
        let mut list = Vec::new();
        for (flag, key, value) in self.shortcuts() {
            list.push(crate::overrides::make(key, &value, flag)?);
        }
        for s in &self.set {
            list.push(crate::overrides::parse(s, "--set")?);
        }
        Ok(list)
    }

    pub fn any(&self) -> bool {
        !self.set.is_empty() || !self.shortcuts().is_empty()
    }
}

#[derive(Args, Debug, Default, Clone)]
#[command(next_help_heading = "Global options")]
pub struct GlobalArgs {
    #[arg(
        long,
        global = true,
        value_name = "DIR",
        value_parser = non_empty,
        help = "Use DIR as the home folder for Rhylo's files ($BASE/.config/rhylo, $BASE/.cache/rhylo, ...); created if missing"
    )]
    pub base_directory: Option<String>,
    #[arg(long, global = true, help = "Same as --base-directory, in a new randomly named temporary folder")]
    pub temp_base_directory: bool,
    #[arg(long, global = true, value_name = "FILE", value_parser = non_empty, help = "Read and save the settings in FILE instead of config.json")]
    pub config: Option<String>,
    #[arg(long, global = true, value_name = "FILE", value_parser = non_empty, help = "Keep per-track offsets, chosen syncs and the tour status in FILE instead of state.json")]
    pub state_file: Option<String>,
    #[arg(long, global = true, value_name = "DIR", value_parser = non_empty, help = "Keep cached lyrics and lookups in DIR")]
    pub cache_dir: Option<String>,
    #[arg(long, global = true, value_name = "DIR", value_parser = non_empty, help = "Use DIR as the local library (index.json and the saved syncs)")]
    pub library_dir: Option<String>,
    #[arg(long, global = true, value_name = "FILE", value_parser = non_empty, help = "Socket the running app listens on, used by now-playing and to tell the app about changes")]
    pub socket: Option<String>,
    #[arg(
        long,
        global = true,
        value_name = "LEVEL",
        value_parser = log_level,
        help = "How much to log in this session: off, error, warn, info, debug or trace. Commands print their log to stderr, and only with this flag"
    )]
    pub log_level: Option<LogLevel>,
    #[arg(long, global = true, value_name = "on|off", value_parser = on_off, help = "Print the log to stdout as well; on for the window and widgets, off for commands")]
    pub log_stdout: Option<bool>,
    #[arg(long, global = true, value_name = "FILE", value_parser = non_empty, help = "Write this session's log to FILE instead of a new file in the log folder; an older Rhylo log in FILE is replaced")]
    pub log_file: Option<String>,
}

fn log_level(s: &str) -> Result<LogLevel, String> {
    let want = s.trim().to_lowercase();
    LogLevel::ALL.into_iter().find(|l| l.name() == want).ok_or_else(|| "use off, error, warn, info, debug or trace".into())
}

fn on_off(s: &str) -> Result<bool, String> {
    crate::setting_keys::parse_bool(s).ok_or_else(|| "use on or off".into())
}

impl Cli {
    pub fn split(&mut self) -> (Option<Entry>, LaunchArgs) {
        let mut launch = std::mem::take(&mut self.launch);
        let entry = self.command.take().map(|command| match command {
            Command::Tui(tui) => {
                launch.merge(tui.launch);
                Entry::Tui
            }
            Command::Widget(mut widget) => {
                launch.merge(widget.session.launch());
                Entry::Widget(widget)
            }
            Command::SpicyBridge => Entry::SpicyBridge,
            other => Entry::Command(Box::new(other)),
        });
        (entry, launch)
    }
}

impl LaunchArgs {
    fn merge(&mut self, other: LaunchArgs) {
        self.set.extend(other.set);
        self.renderer = other.renderer.or(self.renderer.take());
        self.style = other.style.or(self.style.take());
        self.preset = other.preset.or(self.preset.take());
        self.player = other.player.or(self.player.take());
        self.offset = other.offset.or(self.offset);
        self.no_controls |= other.no_controls;
    }
}

pub enum Entry {
    Tui,
    Widget(Box<widget::WidgetArgs>),
    SpicyBridge,
    Command(Box<Command>),
}

#[derive(Args, Debug, Default)]
pub struct TuiArgs {
    #[command(flatten)]
    pub launch: LaunchArgs,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    #[command(about = "Show the lyrics in this terminal instead of a window")]
    Tui(TuiArgs),
    #[command(
        about = "Show the lyrics, or the whole player, on a layer-shell surface for Wayland bars and shells such as Quickshell",
        after_help = "The widget follows the player and fetches lyrics on its own, with your config, cache, library, chosen syncs and offsets. Without flags it shows only the lyrics; --full shows everything Rhylo's fullscreen window does, and each part can be turned on or off by itself. It is display only unless you add --interactive: clicks go through it and it never controls playback.\nSettings stack up: config.json (live reloaded), then the widget's defaults (lyrics only, no background, or the --full view), then these flags and --set, then changes sent over its socket. Nothing is saved.\nSee CLI.md for the socket commands and QML.md for using it from Quickshell."
    )]
    Widget(Box<widget::WidgetArgs>),
    #[command(about = "Show where Rhylo keeps its files")]
    Paths(paths::PathsArgs),
    #[command(about = "Read and change the settings (everything except the lyrics providers)")]
    Settings(settings::SettingsArgs),
    #[command(about = "Order, turn on/off and configure the lyrics providers")]
    Providers(providers::ProvidersArgs),
    #[command(about = "Show what the running Rhylo is playing and where it is in the lyrics")]
    NowPlaying(now_playing::NowPlayingArgs),
    #[command(about = "Add, list, change and remove the syncs in the local library")]
    Library(library::LibraryArgs),
    #[command(
        about = "List, print and delete Rhylo's log files",
        after_help = "Every launch of the window, rhylo tui and each widget writes a log of its own. How much they log and how long they are kept is set by logs.level and logs.keepDays (Settings → About)."
    )]
    Logs(logs::LogsArgs),
    #[command(about = "Check for a new release and install it")]
    Update(update::UpdateArgs),
    #[command(hide = true)]
    SpicyBridge,
}

pub fn non_empty(s: &str) -> Result<String, String> {
    if s.trim().is_empty() {
        Err("needs a value".into())
    } else {
        Ok(s.to_string())
    }
}

pub fn fail(msg: impl std::fmt::Display) -> ! {
    log::error!("{msg}");
    crate::logs::flush();
    #[cfg(windows)]
    if !crate::win::console::attached() && !crate::win::console::has_stderr() {
        crate::win::alert(&msg.to_string());
        std::process::exit(1);
    }
    eprintln!("rhylo: {msg}");
    std::process::exit(1);
}

pub fn printable(s: &str) -> String {
    s.chars()
        .filter_map(|c| match c {
            '\t' | '\n' | '\r' => Some(' '),
            c if c.is_control() => None,
            c => Some(c),
        })
        .collect()
}

pub fn load_config() -> Config {
    Config::load().unwrap_or_else(|e| fail(format!("{e:#}")))
}

pub fn save_config(cfg: &Config) {
    if let Err(e) = cfg.save() {
        fail(format!("could not save {}: {e:#}", Config::path().display()));
    }
    let _ = tell_app(&crate::ipc::Request::ReloadConfig);
}

pub fn tell_app(request: &crate::ipc::Request) -> bool {
    match crate::ipc::call_blocking(request) {
        Ok(_) => true,
        Err(e) => {
            if e != crate::ipc::NOT_RUNNING {
                eprintln!("rhylo: saved, but the running app could not take the change: {e}");
            }
            false
        }
    }
}

pub fn library_changed(change: crate::ipc::LibraryChange) {
    if tell_app(&crate::ipc::Request::LibraryChanged(change.clone())) {
        return;
    }
    let mut state = crate::state::State::load();
    if change.forget_choices(&mut state.choices) {
        state.save();
    }
}

pub fn stdin_piped() -> bool {
    !std::io::IsTerminal::is_terminal(&std::io::stdin())
}

pub fn read_stdin() -> String {
    let mut text = String::new();
    if let Err(e) = std::io::Read::read_to_string(&mut std::io::stdin(), &mut text) {
        fail(format!("could not read stdin: {e}"));
    }
    text
}

pub fn confirm(question: &str) -> bool {
    use std::io::Write;
    print!("{question} [y/N] ");
    let _ = std::io::stdout().flush();
    let mut answer = String::new();
    if std::io::stdin().read_line(&mut answer).is_err() {
        return false;
    }
    matches!(answer.trim().to_lowercase().as_str(), "y" | "yes")
}

pub fn read_list(values: Vec<String>, what: &str) -> Vec<String> {
    if !values.is_empty() && values != ["-"] {
        return values;
    }
    if !stdin_piped() {
        fail(format!("give at least one {what}, as arguments or one per line on stdin"));
    }
    let list: Vec<String> = read_stdin()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect();
    if list.is_empty() {
        fail(format!("stdin had no {what}"));
    }
    list
}

pub fn read_value(value: Option<String>, what: &str) -> String {
    match value {
        Some(v) if v != "-" => v,
        _ if stdin_piped() => read_stdin().trim_end_matches(['\n', '\r']).to_string(),
        _ => fail(format!("{what} needs a value, as an argument or on stdin")),
    }
}

pub async fn run(command: Command) -> i32 {
    match command {
        Command::Tui(_) | Command::Widget(_) | Command::SpicyBridge => 2,
        Command::Paths(args) => paths::run(args),
        Command::Settings(args) => settings::run(args),
        Command::Providers(args) => providers::run(args),
        Command::NowPlaying(args) => now_playing::run(args).await,
        Command::Library(args) => library::run(args).await,
        Command::Logs(args) => logs::run(args),
        Command::Update(args) => update::run(args).await,
    }
}
