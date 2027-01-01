use std::time::SystemTime;

use tokio::sync::mpsc;

use crate::app::{App, AppMsg};
use crate::config::{self, Config};
use crate::ipc::{self, Incoming, Server};
use crate::player::{self, PlayerEvent};
use crate::term::TermCaps;

pub struct Launch {
    pub cfg: Config,
    pub stamp: Option<(SystemTime, u64)>,
    pub fresh: bool,
    pub temp: bool,
    pub legacy: Option<crate::migrate::Found>,
}

pub fn prepare(temp: bool, legacy: Option<crate::migrate::Found>) -> Launch {
    let fresh = !Config::path().exists();
    let stamp = Config::stamp();
    let cfg = match Config::load() {
        Ok(c) => {
            log::info!("{}", if fresh { "there is no config file yet, starting with the defaults" } else { "config loaded" });
            c
        }
        Err(e) => crate::cli::fail(format!("{e:#}\nFix or delete the file to start with defaults.")),
    };
    Launch {
        cfg,
        stamp,
        fresh,
        temp,
        legacy,
    }
}

impl Launch {
    pub fn effective(&self) -> Config {
        let mut cfg = self.cfg.clone();
        crate::overrides::apply(&mut cfg);
        cfg
    }
}

pub struct Channels {
    pub player_rx: mpsc::UnboundedReceiver<PlayerEvent>,
    pub msg_rx: mpsc::UnboundedReceiver<AppMsg>,
    pub ipc_rx: mpsc::UnboundedReceiver<Incoming>,
}

pub struct Core {
    pub app: App,
    pub server: Option<Server>,
    pub temp: bool,
}

pub fn start(launch: Launch, caps: TermCaps) -> (Core, Channels) {
    let effective = launch.effective();
    let (player_tx, player_rx) = player::spawn(effective.player.clone());
    let (msg_tx, msg_rx) = mpsc::unbounded_channel();
    let (ipc_tx, ipc_rx) = mpsc::unbounded_channel();
    let server = ipc::serve(config::socket_path(), ipc_tx);
    let mut app = App::new(launch.cfg, launch.stamp, caps, player_tx, msg_tx);
    app.legacy = launch.legacy;
    app.maybe_onboard(launch.fresh);
    app.enable_update_checks();
    let core = Core {
        app,
        server,
        temp: launch.temp,
    };
    (core, Channels { player_rx, msg_rx, ipc_rx })
}

impl Core {
    pub fn finish(mut self, front: &[&str]) {
        drop(self.server.take());
        log::info!("quitting");
        crate::logs::flush();
        if self.temp
            && let Some(dir) = config::base_dir()
        {
            eprintln!("rhylo: the temporary base directory is {}", dir.display());
        }
        if let Some(path) = self.app.restart_into.take() {
            let e = crate::update::restart(&path, front);
            crate::cli::fail(format!("could not start {}: {e}", path.display()));
        }
    }
}
