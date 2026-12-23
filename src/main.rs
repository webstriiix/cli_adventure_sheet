mod app;
mod client;
mod dice_scene;
mod models;
mod theme;
mod ui;
mod utils;
mod widgets;

#[cfg(feature = "headless")]
mod headless;

#[cfg(any(test, feature = "headless"))]
mod test_env;

use std::io;
use std::time::{Duration, Instant};

use crossterm::{
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{Terminal, backend::CrosstermBackend};

use app::App;
use models::app_state::Screen;
use ui::dice_screen::DiceScreen;

/// Time between two frames of rolling dice.
const FRAME: Duration = Duration::from_millis(33);

/// How often to look for data that is loading in the background.
const REFRESH_POLL: Duration = Duration::from_millis(100);

const HELP: &str = "\
Character sheets for fifth edition games, in the terminal.
The app needs an Adventure Sheets server and asks for its address.

Usage: cli_adventure_sheet [--help | --version]

Environment:
  CAD_API_URL  server address for this run, instead of the saved one
  CAD_DICE     how to draw the dice, instead of choosing by terminal and GPU:
               image, blocks, or simple (without the GPU)

Logs are kept in ~/.local/state/cli-adventure-sheet on Linux.";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    match std::env::args().nth(1).as_deref() {
        Some("--version" | "-V") => {
            println!("cli_adventure_sheet {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("--help" | "-h") => {
            println!("{HELP}");
            return Ok(());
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
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    app.dice_screen = DiceScreen::from_env();

    // Run loop
    let result = run_loop(&mut terminal, &mut app);

    // Restore terminal
    app.dice_screen.close(terminal.backend_mut())?;
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    if let Err(e) = result {
        eprintln!("Error: {e}");
    }

    Ok(())
}

fn run_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut last_frame = Instant::now();
    loop {
        app.poll_refreshes();
        if app.screen == Screen::CharacterSheet {
            // Takes a moment, so it is ready before the first roll.
            app.dice_screen.start();
        }
        terminal.draw(|frame| app.render(frame))?;
        app.dice_screen.flush(terminal.backend_mut())?;

        // Dice on the table move between key presses; anything else waits.
        let moving = app.dice_animating();
        if moving || app.dice_screen.pending() {
            if !crossterm::event::poll(FRAME.saturating_sub(last_frame.elapsed()))? {
                if moving {
                    app.tick_dice(last_frame.elapsed().as_secs_f32());
                }
                last_frame = Instant::now();
                continue;
            }
        } else {
            last_frame = Instant::now();
            if app.refreshing() && !crossterm::event::poll(REFRESH_POLL)? {
                continue;
            }
        }

        let event = crossterm::event::read()?;
        app.handle_event(event);

        if app.should_quit {
            // Leaving the app mid-wizard keeps the local draft so the user
            // can resume next launch.
            match app.screen {
                Screen::CharacterBuilder => {
                    let _ = app.save_draft();
                }
                Screen::CharacterSheet => app.save_open_sheet(),
                _ => {}
            }
            break;
        }
    }
    Ok(())
}
