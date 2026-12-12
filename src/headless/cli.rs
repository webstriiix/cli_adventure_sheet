//! `cli_adventure_sheet --headless <file> [--size WxH]`
//!
//! Runs a scenario (see `scenario.rs`) as a separate process and prints the
//! report to stdout. Exit codes: `0` = every check passed, `1` = a check
//! failed, `2` = usage / parse / URL error.
//!
//! The API URL is read **only** from the `CAD_API_URL` environment variable.
//! When it is not set (or empty) the process exits with code 2 — the
//! headless path never falls back to the default `http://localhost:8080`
//! URL, protecting the dev database.

use std::path::PathBuf;

use super::Driver;
use super::scenario::{Report, Scenario, parse, run as run_scenario};

/// Parsed `--headless` arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Args {
    pub file: PathBuf,
    pub width: u16,
    pub height: u16,
}

const USAGE: &str = "usage: cli_adventure_sheet --headless <file> [--size WxH]";

/// Parse `--headless <file> [--size WxH]` (process arguments after the
/// binary name).
pub fn parse_args(args: Vec<String>) -> Result<Args, String> {
    let mut file: Option<PathBuf> = None;
    let mut size: Option<(u16, u16)> = None;

    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        match arg.as_str() {
            "--headless" => {
                if file.is_some() {
                    return Err("--headless hanya boleh diberikan sekali".into());
                }
                let next = args
                    .get(i + 1)
                    .filter(|v| !v.starts_with('-'))
                    .ok_or("--headless membutuhkan nama file skenario")?;
                file = Some(PathBuf::from(next));
                i += 2;
            }
            "--size" => {
                if size.is_some() {
                    return Err("--size hanya boleh diberikan sekali".into());
                }
                let spec = args.get(i + 1).ok_or("--size membutuhkan nilai WxH")?;
                size = Some(parse_size(spec)?);
                i += 2;
            }
            other if other.starts_with("--size=") => {
                if size.is_some() {
                    return Err("--size hanya boleh diberikan sekali".into());
                }
                size = Some(parse_size(&other["--size=".len()..])?);
                i += 1;
            }
            other => return Err(format!("argumen tak dikenal: {other}")),
        }
    }

    let file = file.ok_or_else(|| USAGE.to_string())?;
    let (width, height) = size.unwrap_or((100, 30));
    Ok(Args {
        file,
        width,
        height,
    })
}

/// Parse a `WxH` size spec (e.g. `80x24`).
fn parse_size(spec: &str) -> Result<(u16, u16), String> {
    let (w, h) = spec
        .split_once('x')
        .ok_or_else(|| format!("--size mengharapkan WxH, dapat \"{spec}\""))?;
    let width: u16 = w
        .parse()
        .map_err(|_| format!("lebar \"{w}\" bukan bilangan utuh"))?;
    let height: u16 = h
        .parse()
        .map_err(|_| format!("tinggi \"{h}\" bukan bilangan utuh"))?;
    Ok((width, height))
}

/// `0` when every check passed, `1` when any check failed.
pub fn exit_code(report: &Report) -> i32 {
    if report.failures > 0 { 1 } else { 0 }
}

/// Entry point for `--headless`: parse the arguments, read and parse the
/// scenario (nothing runs on a parse error), build the driver, redirect the
/// CWD into the temporary work folder, run the scenario, print the report
/// and the summary, and return the process exit code.
pub fn run(args: Vec<String>) -> i32 {
    let args = match parse_args(args) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            eprintln!("{USAGE}");
            return 2;
        }
    };

    // The API URL is read ONLY from CAD_API_URL — never from a default.
    let url = match std::env::var("CAD_API_URL")
        .ok()
        .filter(|v| !v.trim().is_empty())
    {
        Some(u) => u,
        None => {
            eprintln!(
                "CAD_API_URL tidak di-set: headless menolak berjalan tanpa URL API eksplisit \
                 (URL default 8080 tidak pernah dipakai — melindungi DB dev)."
            );
            eprintln!("Contoh: CAD_API_URL=http://127.0.0.1:9/api/v1 {USAGE}");
            return 2;
        }
    };

    // 1) Read the scenario FIRST: a relative path is resolved against the
    //    caller's CWD, which the driver redirects below.
    let source = match std::fs::read_to_string(&args.file) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("skenario tidak bisa dibaca {}: {e}", args.file.display());
            return 2;
        }
    };

    // 2) Parse before anything runs: on a parse error NO command executes.
    let scenario: Scenario = match parse(&source) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("parse skenario {}: {e}", args.file.display());
            return 2;
        }
    };

    // 3) Build the driver (TempEnv active: XDG_* and HOME are redirected).
    let mut driver = Driver::with_url(args.width, args.height, url);

    // 4) CWD -> the temporary work folder: the app's CWD-relative log files
    //    (api_error.log, api_debug.log, deserialize_err.log,
    //    draft_payload.log) land in the temp dir and are removed with it
    //    when the driver (and its TempEnv) is dropped.
    let work = driver.work_dir();
    if let Err(e) = std::fs::create_dir_all(&work) {
        eprintln!("folder kerja tidak bisa dibuat {}: {e}", work.display());
        return 2;
    }
    if let Err(e) = std::env::set_current_dir(&work) {
        eprintln!("CWD tidak bisa diubah ke {}: {e}", work.display());
        return 2;
    }

    let report = run_scenario(&mut driver, &scenario);
    print!("{}", report.log);
    println!("{}", report.summary());
    exit_code(&report)
}

// ── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> String {
        s.to_string()
    }

    #[test]
    fn parse_args_valid() {
        let args = parse_args(vec![a("--headless"), a("s.txt")]).unwrap();
        assert_eq!(
            args,
            Args {
                file: PathBuf::from("s.txt"),
                width: 100,
                height: 30
            }
        );

        let args = parse_args(vec![a("--headless"), a("s.txt"), a("--size"), a("80x24")]).unwrap();
        assert_eq!((args.width, args.height), (80, 24));

        let args = parse_args(vec![a("--headless"), a("s.txt"), a("--size=64x20")]).unwrap();
        assert_eq!((args.width, args.height), (64, 20));
    }

    #[test]
    fn parse_args_without_file_errors() {
        assert!(parse_args(vec![a("--headless")]).is_err());
        assert!(parse_args(vec![]).is_err());
    }

    #[test]
    fn parse_args_unknown_flag_errors() {
        assert!(parse_args(vec![a("--headless"), a("s.txt"), a("--wat")]).is_err());
    }

    #[test]
    fn parse_args_bad_size_errors() {
        for bad in ["abc", "80", "80x", "x24", "80x24x3", "8 0x24", "1.5x24"] {
            assert!(
                parse_args(vec![a("--headless"), a("s.txt"), a("--size"), a(bad)]).is_err(),
                "size {bad:?} harus error"
            );
        }
    }

    #[test]
    fn exit_code_reflects_failures() {
        let ok = Report {
            checks: 2,
            failures: 0,
            log: String::new(),
        };
        assert_eq!(exit_code(&ok), 0);

        let bad = Report {
            checks: 3,
            failures: 1,
            log: String::new(),
        };
        assert_eq!(exit_code(&bad), 1);
    }
}
