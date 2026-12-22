mod app;
mod client;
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

use crossterm::{
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{Terminal, backend::CrosstermBackend};

use app::App;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Headless scenario entry point (`--headless <file>`), active only with
    // the `headless` cargo feature. It runs BEFORE the log directory, raw
    // mode, tracing and the tokio runtime are set up: the driver owns its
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

    // Ensure logs directory exists
    std::fs::create_dir_all("logs")?;

    // Set up non-blocking file appender that writes to logs/tui.log in append mode
    let file_appender = tracing_appender::rolling::never("logs", "tui.log");
    let (non_blocking, _guard) = tracing_appender::non_blocking(file_appender);

    // Initialize formatting subscriber to write to the file only without ANSI colors
    tracing_subscriber::fmt()
        .with_writer(non_blocking)
        .with_ansi(false)
        .init();

    // Create a tokio runtime for async API calls (separate from the main thread)
    let rt = tokio::runtime::Runtime::new()?;

    // Connects with the saved login, which takes a while if the server was
    // asleep, so do it while this message is still visible.
    println!("Connecting. A server that was asleep can take a minute to answer.");
    let mut app = App::start(server, rt.handle().clone());

    // Setup terminal
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    // Run loop
    let result = run_loop(&mut terminal, &mut app);

    // Restore terminal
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
    loop {
        terminal.draw(|frame| app.render(frame))?;

        let event = crossterm::event::read()?;
        app.handle_event(event);

        if app.should_quit {
            // Leaving the app mid-wizard keeps the local draft so the user
            // can resume next launch.
            if app.screen == crate::models::app_state::Screen::CharacterBuilder {
                let _ = app.save_draft();
            }
            break;
        }
    }
    Ok(())
}
