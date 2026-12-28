mod app;
mod dice_scene;
mod theme;
mod ui;
mod widgets;

#[cfg(feature = "headless")]
mod headless;

use std::io;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use crossterm::{
    event::{DisableMouseCapture, EnableMouseCapture},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{Terminal, backend::CrosstermBackend};

use adventure_sheet_core::{client, models, utils};
use app::App;
use app::ui_state::Screen;
use ui::dice_screen::DiceScreen;
use ui::fx::Fx;

/// How often to look for data that is loading in the background.
const REFRESH_POLL: Duration = Duration::from_millis(100);

/// How long a key press may wait for the next frame.
const ANSWER: Duration = Duration::from_millis(16);

const HELP: &str = "\
Character sheets for fifth edition games, in the terminal.
The app needs an Adventure Sheets server and asks for its address.

Usage: cli-adventure-sheet [--help | --version]

Environment:
  CAD_API_URL  server address for this run, instead of the saved one
  CAD_DICE     how to draw the dice, instead of choosing by terminal and GPU:
               image, blocks, or simple (without the GPU)";

fn main() -> Result<ExitCode, Box<dyn std::error::Error>> {
    match std::env::args().nth(1).as_deref() {
        Some("--version" | "-V") => {
            println!("cli-adventure-sheet {}", env!("CARGO_PKG_VERSION"));
            return Ok(ExitCode::SUCCESS);
        }
        Some("--help" | "-h") => {
            println!("{HELP}");
            if let Some(dir) = utils::logs::log_dir() {
                println!("\nLogs are kept in {}.", dir.display());
            }
            return Ok(ExitCode::SUCCESS);
        }
        Some(dice_scene::process::ARGUMENT) => {
            return Ok(dice_scene::process::main(std::env::args().skip(2)));
        }
        _ => {}
    }

    // Headless scenario entry point (`--headless <file>`), active only with
    // the `headless` cargo feature. It runs BEFORE raw mode, tracing
    // and the tokio runtime are set up: the driver owns its
    // own runtime, and `Handle::block_on` panics inside one, so it runs on
    // a fresh OS thread. Any other first argument leaves main() untouched.
    #[cfg(feature = "headless")]
    {
        if std::env::args().nth(1).as_deref() == Some("--headless") {
            let args: Vec<String> = std::env::args().skip(1).collect();
            let code = std::thread::spawn(move || headless::cli::run(args))
                .join()
                .expect("headless: cli thread");
            std::process::exit(code);
        }
    }

    let server = match app::server::at_startup() {
        Ok(server) => server,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };

    // Trace to a file only, because stdout belongs to the TUI. The app also runs
    // when the file cannot be opened.
    let _guard = utils::logs::open("tui.log").ok().map(|file| {
        let (non_blocking, guard) = tracing_appender::non_blocking(file);
        tracing_subscriber::fmt()
            .with_writer(non_blocking)
            .with_ansi(false)
            .init();
        guard
    });

    // Create a tokio runtime for async API calls (separate from the main thread)
    let rt = tokio::runtime::Runtime::new()?;

    // Without a saved copy this waits for the server, which takes a while if
    // it was asleep, so do it while this message is still visible.
    println!("Loading. The first start can take a minute if the server was asleep.");
    let mut app = App::start(server, rt.handle().clone());

    // Setup terminal
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    restore_terminal_on_panic();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    app.dice_screen = DiceScreen::from_env();
    app.fx = Fx::from_settings();

    // Run loop
    let result = run_loop(&mut terminal, &mut app);

    // Restore terminal
    app.dice_screen.close(terminal.backend_mut())?;
    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        DisableMouseCapture,
        LeaveAlternateScreen
    )?;
    terminal.show_cursor()?;

    if let Err(e) = result {
        eprintln!("Error: {e}");
    }

    Ok(ExitCode::SUCCESS)
}

/// A crash of the app would otherwise leave a shell that shows no typed text
/// and prints codes for every mouse movement. Other threads can fail without
/// ending the app.
fn restore_terminal_on_panic() {
    let main = std::thread::current().id();
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if std::thread::current().id() == main {
            let _ = execute!(io::stdout(), DisableMouseCapture, LeaveAlternateScreen);
            let _ = disable_raw_mode();
        }
        report(info);
    }));
}

fn run_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut last_frame = Instant::now();
    while !app.should_quit {
        app.poll_refreshes();
        terminal.draw(|frame| app.render(frame))?;
        app.dice_screen.flush(terminal.backend_mut())?;
        app.dice_screen.rest();

        // When to draw again even without a key press or mouse event.
        let moving = app.dice_animating();
        let dice = (moving || app.dice_screen.pending()).then(|| app.dice_screen.frame());
        let refresh = app.refreshing().then_some(REFRESH_POLL);
        let Some(wait) = [dice, app.fx.wait(), refresh, app.dice_screen.until_rest()]
            .into_iter()
            .flatten()
            .min()
        else {
            app.handle_event(crossterm::event::read()?);
            let now = Instant::now();
            handle_waiting_events(app, now, now)?;
            // The time spent waiting is not part of an animation.
            last_frame = Instant::now();
            continue;
        };

        // Events in between must not hold up the next frame: a moving mouse
        // sends them all the time.
        handle_waiting_events(app, last_frame + wait, last_frame + ANSWER)?;
        let passed = last_frame.elapsed();
        last_frame = Instant::now();
        if moving {
            app.tick_dice(passed.as_secs_f32());
        }
        app.fx.tick(passed.as_secs_f32());
    }

    // Leaving the app mid-wizard keeps the local draft so the user can resume
    // next launch.
    match app.screen {
        Screen::CharacterBuilder => {
            let _ = app.save_draft();
        }
        Screen::CharacterSheet => app.save_open_sheet(),
        _ => {}
    }
    Ok(())
}

/// Handle all events until `deadline`, and those that came before it. Once there
/// is one, its effect is shown by `answer`.
fn handle_waiting_events(app: &mut App, mut deadline: Instant, answer: Instant) -> io::Result<()> {
    while !app.should_quit
        && crossterm::event::poll(deadline.saturating_duration_since(Instant::now()))?
    {
        app.handle_event(crossterm::event::read()?);
        deadline = deadline.min(answer);
    }
    Ok(())
}
