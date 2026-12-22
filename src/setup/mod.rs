#[cfg(windows)]
pub mod apply;
pub mod payload;
pub mod plan;
pub mod swap;

#[cfg(windows)]
pub use self::entry::launch;

#[cfg(windows)]
mod entry {
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use anyhow::Result;
    use clap::Parser;

    use super::apply::{self, Source};
    use super::plan::{Found, Plan, Report, Scope, Task};
    use crate::desktop::installer::view::View;
    use crate::desktop::installer::window;
    use crate::win::system;

    const WAIT: Duration = Duration::from_secs(10);

    #[derive(Parser, Debug)]
    #[command(name = "rhylo", version, about = "Install Rhylo")]
    pub struct Args {
        #[arg(short, long, help = "Install without showing the installer")]
        silent: bool,
        #[arg(long, value_enum, help = "Install for the current user, or for everyone on this PC [default: the existing installation, else user]")]
        scope: Option<Scope>,
        #[arg(long, value_name = "DIR", help = "Install into this folder")]
        dir: Option<PathBuf>,
        #[arg(long, help = "Don't add a desktop shortcut")]
        no_desktop_shortcut: bool,
        #[arg(long, help = "With uninstall: also delete the settings, library and cache")]
        delete_data: bool,
        #[arg(long, hide = true)]
        update: bool,
        #[arg(long, hide = true, conflicts_with = "update")]
        portable: bool,
        #[arg(long, hide = true, value_name = "PIPE")]
        worker: Option<String>,
        #[arg(long, hide = true, value_name = "PID")]
        after: Option<u32>,
        #[arg(hide = true, value_parser = ["uninstall"])]
        action: Option<String>,
    }

    pub enum Launch {
        Setup(Source, Args),
        Remove(Args),
    }

    pub fn launch() -> Option<Launch> {
        let removing = std::env::args_os().nth(1).is_some_and(|a| a == "uninstall");
        if removing {
            return Some(Launch::Remove(Args::parse()));
        }
        apply::source().map(|source| Launch::Setup(source, Args::parse()))
    }

    impl Args {
        fn found(&self) -> Option<Found> {
            match self.scope {
                Some(scope) => apply::found_in(scope),
                None => apply::found(),
            }
        }

        fn plan(&self, removing: bool) -> Plan {
            let found = self.found();
            let scope = self.scope.or(found.as_ref().map(|f| f.scope)).unwrap_or(Scope::User);
            let task = match () {
                _ if removing => Task::Remove { data: self.delete_data },
                _ if self.portable => Task::Portable,
                _ if self.update || (found.is_some() && self.dir.is_none()) => Task::Update,
                _ => Task::Install,
            };
            let dir = self.dir.clone().or(found.map(|f| f.dir)).unwrap_or_else(|| apply::default_dir(scope));
            Plan {
                task,
                scope,
                dir: std::path::absolute(&dir).unwrap_or(dir),
                desktop: !self.no_desktop_shortcut,
            }
        }
    }

    impl Launch {
        pub fn run(self) -> Result<i32> {
            match self {
                Launch::Setup(source, args) => setup(source, &args),
                Launch::Remove(args) => remove(&args),
            }
        }
    }

    fn quietly(plan: &Plan, source: Option<&Source>) -> i32 {
        match apply::execute(plan, source, &mut |_| {}) {
            Report::Done => 0,
            Report::Declined => {
                eprintln!("rhylo: Windows' permission prompt was dismissed");
                2
            }
            Report::Failed(e) => {
                eprintln!("rhylo: {e}");
                1
            }
            Report::Progress(_) => 1,
        }
    }

    fn setup(source: Source, args: &Args) -> Result<i32> {
        if let Some(pipe) = &args.worker {
            return Ok(apply::worker(&args.plan(false), Some(&source), pipe));
        }
        if args.silent {
            return Ok(quietly(&args.plan(false), Some(&source)));
        }
        let defaults = [Scope::User, Scope::Machine].map(apply::default_dir);
        let mut view = View::new(args.found(), defaults, apply::size(source.payload.total()));
        if view.found.is_none() {
            let plan = args.plan(false);
            (view.scope, view.dir, view.desktop) = (plan.scope, plan.dir, plan.desktop);
        }
        window::run(view, Some(source))?;
        Ok(0)
    }

    fn remove(args: &Args) -> Result<i32> {
        if let Some(pipe) = &args.worker {
            return Ok(apply::worker(&args.plan(true), None, pipe));
        }
        let exe = std::env::current_exe()?;
        if args.after.is_none() {
            return hand_over(args, &exe);
        }
        args.after.map(|id| system::wait_for(id, WAIT));
        let plan = args.plan(true);
        let code = if args.silent {
            quietly(&plan, None)
        } else {
            let found = Found { version: env!("CARGO_PKG_VERSION").into(), scope: plan.scope, dir: plan.dir };
            window::run(View::removal(found), None)?;
            0
        };
        if let Some(own) = exe.parent().filter(|d| d.starts_with(std::env::temp_dir())) {
            system::remove_later(own);
        }
        Ok(code)
    }

    fn hand_over(args: &Args, exe: &Path) -> Result<i32> {
        let home = exe.parent().map(Path::to_path_buf).unwrap_or_default();
        let known = [Scope::User, Scope::Machine].into_iter().filter_map(apply::found_in).find(|f| f.dir == home);
        let Some(found) = known else {
            crate::cli::fail(format!("this copy of Rhylo in {} wasn't put there by the installer, delete its folder to remove it", home.display()))
        };
        let dir = std::env::temp_dir().join(format!("rhylo-remove-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let copy = dir.join("rhylo-remove.exe");
        std::fs::copy(exe, &copy)?;
        let mut rest: Vec<OsString> = vec!["uninstall".into(), "--scope".into(), found.scope.name().into(), "--dir".into(), found.dir.into_os_string()];
        rest.extend(["--after".into(), std::process::id().to_string().into()]);
        if args.silent {
            rest.push("--silent".into());
        }
        if args.delete_data {
            rest.push("--delete-data".into());
        }
        crate::tools::command(copy).args(rest).current_dir(std::env::temp_dir()).spawn()?;
        Ok(0)
    }
}
