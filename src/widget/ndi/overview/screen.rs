use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Stdout, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Once, TryLockError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode};
use crossterm::{cursor, execute};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;

use super::look::{Depth, Look};
use super::{Feed, PUBLISH_EVERY, view};
use crate::term;
use crate::widget::shared;

const THREAD: &str = "rhylo-overview";
const GATE_WAIT: Duration = Duration::from_millis(250);
const CLOSE_WAIT: Duration = Duration::from_secs(1);
const KEPT_OUTPUT: u64 = 64 * 1024;

static LIVE: AtomicBool = AtomicBool::new(false);
static GATE: Mutex<()> = Mutex::new(());
static ERRORS: Mutex<Option<Errors>> = Mutex::new(None);
static HOOK: Once = Once::new();

struct Errors {
    terminal: OwnedFd,
    kept: File,
}

impl Errors {
    fn hold() -> Option<Self> {
        unsafe {
            if libc::isatty(libc::STDERR_FILENO) == 0 {
                return None;
            }
            let terminal = libc::fcntl(libc::STDERR_FILENO, libc::F_DUPFD_CLOEXEC, 3);
            if terminal < 0 {
                return None;
            }
            let terminal = OwnedFd::from_raw_fd(terminal);
            let kept = libc::memfd_create(c"rhylo-stderr".as_ptr(), libc::MFD_CLOEXEC);
            if kept < 0 {
                return None;
            }
            let kept = File::from_raw_fd(kept);
            (libc::dup2(kept.as_raw_fd(), libc::STDERR_FILENO) >= 0).then_some(Self { terminal, kept })
        }
    }

    fn release(mut self) {
        if unsafe { libc::dup2(self.terminal.as_raw_fd(), libc::STDERR_FILENO) } < 0 {
            return;
        }
        let mut text = Vec::new();
        let length = self.kept.metadata().map_or(0, |m| m.len());
        let _ = self.kept.seek(SeekFrom::Start(length.saturating_sub(KEPT_OUTPUT)));
        let _ = self.kept.read_to_end(&mut text);
        let _ = io::stderr().write_all(&text);
    }
}

fn enter() -> io::Result<Terminal<CrosstermBackend<Stdout>>> {
    HOOK.call_once(restore_on_panic);
    LIVE.store(true, Ordering::SeqCst);
    enable_raw_mode()?;
    execute!(io::stdout(), EnterAlternateScreen, cursor::Hide)?;
    if let Ok(mut errors) = ERRORS.lock() {
        *errors = Errors::hold();
    }
    Terminal::new(CrosstermBackend::new(io::stdout()))
}

fn leave() {
    if !LIVE.swap(false, Ordering::SeqCst) {
        return;
    }
    let _ = disable_raw_mode();
    term::forget_backdrop();
    let _ = execute!(io::stdout(), LeaveAlternateScreen, cursor::Show);
    if let Ok(mut errors) = ERRORS.try_lock()
        && let Some(errors) = errors.take()
    {
        errors.release();
    }
    crate::logs::silence_stdout(false);
}

fn leave_between_frames() {
    let until = Instant::now() + GATE_WAIT;
    let _gate = loop {
        match GATE.try_lock() {
            Ok(gate) => break Some(gate),
            Err(TryLockError::Poisoned(gate)) => break Some(gate.into_inner()),
            Err(TryLockError::WouldBlock) if Instant::now() >= until => break None,
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(5)),
        }
    };
    leave();
}

fn restore_on_panic() {
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if matches!(std::thread::current().name(), Some("main" | THREAD)) {
            leave_between_frames();
        }
        report(info);
    }));
}

#[derive(Debug, PartialEq)]
enum Action {
    Stop,
    Reset,
    Redraw,
    None,
}

fn action(event: &Event) -> Action {
    match event {
        Event::Resize(..) => Action::Redraw,
        Event::Key(KeyEvent { kind: KeyEventKind::Release, .. }) => Action::None,
        Event::Key(k) if k.modifiers.contains(KeyModifiers::CONTROL) => match k.code {
            KeyCode::Char('c') => Action::Stop,
            _ => Action::None,
        },
        Event::Key(k) => match k.code {
            KeyCode::Char('q' | 'Q') => Action::Stop,
            KeyCode::Char('r' | 'R') => Action::Reset,
            _ => Action::None,
        },
        _ => Action::None,
    }
}

fn show(feed: &Feed, closing: &AtomicBool) -> io::Result<()> {
    let caps = term::probe();
    feed.set_terminal(caps.background);
    let depth = Depth::detect();
    if closing.load(Ordering::Relaxed) {
        return Ok(());
    }
    let mut terminal = enter()?;
    let mut backdrop = term::Backdrop::default();
    while !closing.load(Ordering::Relaxed) {
        if let (Some(snapshot), Some(theme)) = (feed.latest(), feed.theme()) {
            let look = Look::new(theme, depth);
            let _gate = GATE.lock();
            if !LIVE.load(Ordering::SeqCst) {
                return Ok(());
            }
            backdrop.sync(&mut io::stdout(), look.backdrop())?;
            terminal.draw(|f| view::draw(f, &snapshot, &look, Instant::now()))?;
        }
        let next = Instant::now() + PUBLISH_EVERY;
        while event::poll(next.saturating_duration_since(Instant::now()))? {
            match action(&event::read()?) {
                Action::Stop => {
                    shared::stop();
                    return Ok(());
                }
                Action::Reset => feed.reset_counters(),
                Action::Redraw => break,
                Action::None => {}
            }
        }
    }
    Ok(())
}

pub struct Screen {
    closing: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Screen {
    pub fn available() -> bool {
        let dumb = std::env::var("TERM").map_or(true, |t| t.is_empty() || t == "dumb");
        !dumb
            && unsafe {
                libc::isatty(libc::STDIN_FILENO) == 1
                    && libc::isatty(libc::STDOUT_FILENO) == 1
                    && libc::tcgetpgrp(libc::STDIN_FILENO) == libc::getpgrp()
            }
    }

    pub fn open(feed: Feed) -> Option<Self> {
        let closing = Arc::new(AtomicBool::new(false));
        let closed = closing.clone();
        let thread = std::thread::Builder::new()
            .name(THREAD.into())
            .spawn(move || {
                crate::logs::silence_stdout(true);
                let result = show(&feed, &closed);
                leave_between_frames();
                crate::logs::silence_stdout(false);
                if let Err(e) = result {
                    log::warn!("the overview in the terminal stopped: {e}");
                    eprintln!("rhylo: the overview stopped, the stream goes on: {e}");
                }
            })
            .ok()?;
        Some(Self { closing, thread: Some(thread) })
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        self.closing.store(true, Ordering::Relaxed);
        let Some(thread) = self.thread.take() else { return };
        let until = Instant::now() + CLOSE_WAIT;
        while !thread.is_finished() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        if thread.is_finished() {
            let _ = thread.join();
        } else {
            let _ = disable_raw_mode();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: char, modifiers: KeyModifiers) -> Event {
        Event::Key(KeyEvent::new(KeyCode::Char(code), modifiers))
    }

    #[test]
    fn only_the_agreed_keys_do_something() {
        assert_eq!(action(&key('q', KeyModifiers::NONE)), Action::Stop);
        assert_eq!(action(&key('c', KeyModifiers::CONTROL)), Action::Stop);
        assert_eq!(action(&key('r', KeyModifiers::NONE)), Action::Reset);
        assert_eq!(action(&key('r', KeyModifiers::CONTROL)), Action::None);
        assert_eq!(action(&key('c', KeyModifiers::NONE)), Action::None);
        assert_eq!(action(&key(' ', KeyModifiers::NONE)), Action::None);
        assert_eq!(action(&Event::Key(KeyEvent::from(KeyCode::Esc))), Action::None);
        assert_eq!(action(&Event::Resize(80, 24)), Action::Redraw);
    }
}
