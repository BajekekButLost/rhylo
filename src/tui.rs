use std::io::Write;
use std::time::{Duration, Instant};

use anyhow::Result;
use crossterm::clipboard::CopyToClipboard;
use crossterm::event::{DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture, EventStream};
use crossterm::execute;
use futures::StreamExt;
use ratatui::DefaultTerminal;

use crate::app::App;
use crate::launch::{self, Channels, Launch};
use crate::ui::draw::{self, Graphics};
use crate::{render, term};

const IDLE_FRAME: Duration = Duration::from_millis(250);

pub async fn run(launch: Launch) -> Result<()> {
    let mut mouse = launch.effective().appearance.mouse;
    let caps = term::probe();
    let mut terminal = ratatui::init();
    term::reset_backdrop_on_panic();
    let _ = execute!(std::io::stdout(), EnableBracketedPaste);
    if mouse {
        let _ = execute!(std::io::stdout(), EnableMouseCapture);
    }

    let (mut core, channels) = launch::start(launch, caps);
    let mut gfx = Graphics::default();
    let mut backdrop = term::Backdrop::default();
    let result = event_loop(&mut terminal, &mut core.app, &mut gfx, &mut backdrop, channels, &mut mouse).await;

    let mut out = std::io::stdout();
    let _ = gfx.clear(&mut out);
    let _ = backdrop.reset(&mut out);
    let _ = out.flush();
    term::kitty::cleanup_temp_files();
    if mouse {
        let _ = execute!(out, DisableMouseCapture);
    }
    let _ = execute!(out, DisableBracketedPaste);
    ratatui::restore();
    if result.is_err() {
        core.app.restart_into = None;
    }
    core.finish(&["tui"]);
    result
}

async fn event_loop(
    terminal: &mut DefaultTerminal,
    app: &mut App,
    gfx: &mut Graphics,
    backdrop: &mut term::Backdrop,
    channels: Channels,
    mouse: &mut bool,
) -> Result<()> {
    let Channels {
        mut player_rx,
        mut msg_rx,
        mut ipc_rx,
    } = channels;
    let mut events = EventStream::new();
    let mut next_frame = tokio::time::Instant::now();
    let mut last_area = None;
    loop {
        tokio::select! {
            _ = tokio::time::sleep_until(next_frame) => {}
            ev = events.next() => match ev {
                Some(Ok(ev)) => app.on_event(ev),
                Some(Err(_)) | None => return Ok(()),
            },
            Some(ev) = player_rx.recv() => app.on_player(ev),
            Some(m) = msg_rx.recv() => app.on_msg(m),
            Some(m) = ipc_rx.recv() => app.on_ipc(m),
        }
        let now = Instant::now();
        app.tick(now);
        if app.quit {
            return Ok(());
        }
        if let Some(text) = app.clipboard_out.take() {
            app.copy_in_terminal(text);
        }
        if let Some(text) = app.terminal_copy.take()
            && let Err(e) = execute!(std::io::stdout(), CopyToClipboard::to_clipboard_from(text))
        {
            log::warn!("could not hand the text to the terminal: {e}");
        }
        if app.cfg.appearance.mouse != *mouse {
            *mouse = app.cfg.appearance.mouse;
            if *mouse {
                let _ = execute!(std::io::stdout(), EnableMouseCapture);
            } else {
                let _ = execute!(std::io::stdout(), DisableMouseCapture);
            }
        }
        let tnow = tokio::time::Instant::now();
        if tnow < next_frame && !app.dirty {
            continue;
        }
        let animating = app.needs_animation();
        let dt = app.begin_frame(now);
        let mut output = None;
        let area = terminal
            .draw(|f| {
                output = Some(draw::draw(f, app, now, dt));
            })?
            .area;
        let resized = last_area.replace(area).is_some_and(|a| a != area);
        app.dirty = false;
        let pixel = output.as_ref().is_some_and(|o| o.pixel);
        if let Some(out) = output {
            let mut stdout = std::io::stdout().lock();
            backdrop.sync(&mut stdout, app.theme.backdrop())?;
            if resized {
                gfx.screen_cleared(&mut stdout)?;
            }
            if out.pixel {
                if let Some(p) = app.pixel.as_ref() {
                    let size = terminal.size()?;
                    let bleed = render::pixel::BLEED_CELLS;
                    gfx.send_pixel(&mut stdout, &p.canvas, size.width + bleed, size.height + bleed, app.caps.remote)?;
                }
            } else {
                gfx.clear_pixel(&mut stdout)?;
            }
            gfx.sync_art(&mut stdout, app, out.art)?;
            draw::write_links(&mut stdout, &out.links)?;
            stdout.flush()?;
        }
        let fps = if pixel {
            let cap = if app.caps.remote { 8 } else { 60 };
            app.cfg.appearance.pixel_fps.clamp(5, cap) as f64
        } else {
            app.cfg.appearance.fps.clamp(15, 240) as f64
        };
        let frame = Duration::from_secs_f64(1.0 / fps);
        next_frame = tnow + if animating || app.needs_animation() { frame } else { IDLE_FRAME };
    }
}
