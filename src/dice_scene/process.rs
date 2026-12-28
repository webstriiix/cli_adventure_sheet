//! Runs Bevy in a process of its own.
//!
//! Bevy and the graphics driver take a few hundred MiB, and a process gives most of
//! that back only when it ends. So the app starts itself a second time for a roll,
//! and ends that process a while after it.
//!
//! The process reads each view as a line of JSON from its input. It writes each
//! picture to its output, as a line of JSON and then the pixels.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::process::ExitCode;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

use super::{Picture, View, run};

/// First argument of the process that draws the dice.
pub const ARGUMENT: &str = "--draw-dice";
/// Second argument, to also accept a driver that draws on the CPU.
const ANY_ADAPTER: &str = "any-adapter";
/// No picture is this large.
const MAX_PIXELS: usize = 1 << 28;

/// The process that draws the dice. It ends when this is dropped.
pub struct Process {
    input: Box<dyn Write + Send>,
    #[cfg(not(test))]
    child: std::process::Child,
}

impl Process {
    /// The receiver disconnects when the process ends.
    #[cfg(not(test))]
    pub fn start(any_adapter: bool) -> io::Result<(Self, Receiver<Picture>)> {
        use std::process::{Command, Stdio};

        // Also finds the app after an update has replaced its file.
        #[cfg(target_os = "linux")]
        let app = "/proc/self/exe";
        #[cfg(not(target_os = "linux"))]
        let app = std::env::current_exe()?;
        let mut command = Command::new(app);
        command.arg(ARGUMENT);
        if any_adapter {
            command.arg(ANY_ADAPTER);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        // glibc otherwise keeps separate free memory for each of Bevy's threads.
        if std::env::var_os("MALLOC_ARENA_MAX").is_none() {
            command.env("MALLOC_ARENA_MAX", "1");
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let missing = || io::Error::from(io::ErrorKind::BrokenPipe);
        let input = Box::new(child.stdin.take().ok_or_else(missing)?);
        let output = child.stdout.take().ok_or_else(missing)?;
        let log = child.stderr.take().ok_or_else(missing)?;
        // From here on the process ends with `Self`.
        let process = Self { input, child };
        thread::Builder::new()
            .name("dice-log".into())
            .spawn(move || {
                for line in BufReader::new(log).lines().map_while(Result::ok) {
                    tracing::info!("dice: {line}");
                }
            })?;
        Ok((process, receive(output)?))
    }

    /// Tests run inside another program, so there Bevy gets a thread.
    #[cfg(test)]
    pub fn start(any_adapter: bool) -> io::Result<(Self, Receiver<Picture>)> {
        let (views, input) = io::pipe()?;
        let (output, pictures) = io::pipe()?;
        thread::spawn(move || serve(views, pictures, any_adapter));
        let input = Box::new(input);
        Ok((Self { input }, receive(output)?))
    }

    pub fn send(&mut self, number: u64, view: &View) -> io::Result<()> {
        let mut line = serde_json::to_vec(&(number, view))?;
        line.push(b'\n');
        self.input.write_all(&line)
    }
}

#[cfg(not(test))]
impl Drop for Process {
    fn drop(&mut self) {
        // It has nothing to save.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Read pictures on a thread of their own.
fn receive(output: impl Read + Send + 'static) -> io::Result<Receiver<Picture>> {
    let (sender, pictures) = channel();
    thread::Builder::new()
        .name("dice-pictures".into())
        .spawn(move || {
            let mut output = BufReader::new(output);
            while let Ok(picture) = read_picture(&mut output) {
                if sender.send(picture).is_err() {
                    break;
                }
            }
        })?;
    Ok(pictures)
}

pub(super) fn write_picture(output: &mut impl Write, picture: &Picture) -> io::Result<()> {
    let mut line = serde_json::to_vec(&(picture.rgb.len(), picture))?;
    line.push(b'\n');
    output.write_all(&line)?;
    output.write_all(&picture.rgb)?;
    output.flush()
}

pub(super) fn read_picture(input: &mut impl BufRead) -> io::Result<Picture> {
    let mut line = String::new();
    input.read_line(&mut line)?;
    // The line is empty at the end.
    let (length, mut picture): (usize, Picture) = serde_json::from_str(&line)?;
    if length > MAX_PIXELS {
        return Err(io::ErrorKind::InvalidData.into());
    }
    picture.rgb = vec![0; length];
    input.read_exact(&mut picture.rgb)?;
    Ok(picture)
}

/// The other side: draw the views from `input` until it ends.
fn serve(
    input: impl Read + Send + 'static,
    mut output: impl Write + Send + 'static,
    any_adapter: bool,
) -> Result<(), String> {
    let (view_sender, views) = channel();
    let (pictures, picture_receiver): (Sender<Picture>, _) = channel();
    thread::spawn(move || {
        for line in BufReader::new(input).lines().map_while(Result::ok) {
            let Ok(view) = serde_json::from_str::<(u64, View)>(&line) else {
                break;
            };
            if view_sender.send(view).is_err() {
                break;
            }
        }
    });
    let writer = thread::spawn(move || {
        for picture in picture_receiver {
            if write_picture(&mut output, &picture).is_err() {
                break;
            }
        }
    });
    let result = run(&views, &pictures, any_adapter);
    drop(pictures);
    let _ = writer.join();
    result
}

/// What the process does instead of showing the app. `arguments` are those after
/// [`ARGUMENT`].
pub fn main(mut arguments: impl Iterator<Item = String>) -> ExitCode {
    let any_adapter = arguments.next().as_deref() == Some(ANY_ADAPTER);
    // The app writes it to its log.
    tracing_subscriber::fmt()
        .with_writer(io::stderr)
        .with_ansi(false)
        .without_time()
        .init();
    match serve(io::stdin(), io::stdout(), any_adapter) {
        Ok(()) => ExitCode::SUCCESS,
        Err(reason) => {
            tracing::warn!("no pictures: {reason}");
            ExitCode::FAILURE
        }
    }
}
