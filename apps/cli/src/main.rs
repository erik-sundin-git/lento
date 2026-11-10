// SPDX-License-Identifier: GPL-3.0-or-later
//! `slowdown` command-line interface (SPEC-CLI-*). Thin client of the shared engine.

mod args;
mod exit;
mod info;
mod settings;

use std::process::ExitCode;

use clap::{ColorChoice, CommandFactory, FromArgMatches};

use args::{Cli, Command};
use exit::{CliError, Exit};

fn main() -> ExitCode {
    let no_color = std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty())
        || std::env::args_os().any(|a| a == "--no-color");
    let mut cmd = Cli::command();
    if no_color {
        cmd = cmd.color(ColorChoice::Never);
    }
    // clap exits 0 for help/version and 2 for usage errors, as SPEC-CLI-003 wants.
    let cli = match cmd
        .try_get_matches()
        .and_then(|m| Cli::from_arg_matches(&m))
    {
        Ok(c) => c,
        Err(e) => e.exit(),
    };
    match run(&cli, no_color) {
        Ok(code) => code.into(),
        Err(e) => {
            eprintln!("slowdown: {e}");
            e.exit().into()
        }
    }
}

fn run(cli: &Cli, no_color: bool) -> Result<Exit, CliError> {
    let default_processing = args::Processing::default();
    let processing = match &cli.command {
        Command::Render(r) => &r.processing,
        Command::Info(_) => &default_processing,
    };
    let (layer, clamp_warnings) = settings::flag_layer(&cli.global, processing)?;
    let loaded = slowdown_config::load(&slowdown_config::Overrides {
        config: cli.global.config.clone(),
        flags: layer,
    })?;
    init_logging(&cli.global, loaded.config.log.as_deref(), no_color);
    if cli.global.quiet == 0 {
        let config_warnings = loaded.warnings.iter().map(ToString::to_string);
        for w in clamp_warnings.into_iter().chain(config_warnings) {
            eprintln!("slowdown: warning: {w}");
        }
    }
    match &cli.command {
        Command::Info(a) => run_info(&cli.global, a),
        // M1-11b: render/export, JSON-lines progress, stdout `-`.
        Command::Render(_) => Err(CliError::NotImplemented("render is not implemented yet")),
    }
}

fn run_info(g: &args::Global, a: &args::InfoArgs) -> Result<Exit, CliError> {
    let mut docs = Vec::new();
    let mut first_err: Option<CliError> = None;
    for f in &a.files {
        match info::read(f) {
            Ok(i) => docs.push(i),
            Err(e) => {
                eprintln!("slowdown: {e}");
                first_err.get_or_insert(e);
            }
        }
    }
    if g.json {
        // One document for one file, an array for several (SPEC-CLI-011 AC2).
        let out = if a.files.len() == 1 && docs.len() == 1 {
            serde_json::to_string_pretty(&docs[0])
        } else {
            serde_json::to_string_pretty(&docs)
        };
        println!("{}", out.map_err(|e| CliError::Usage(e.to_string()))?);
    } else {
        let text: Vec<String> = docs.iter().map(info::render_text).collect();
        print!("{}", text.join("\n"));
    }
    Ok(first_err.map_or(Exit::Success, |e| e.exit()))
}

fn init_logging(g: &args::Global, env_filter: Option<&str>, no_color: bool) {
    let level = match (i16::from(g.verbose) - i16::from(g.quiet)).clamp(-2, 2) {
        -2 => "off",
        -1 => "error",
        0 => "warn",
        1 => "info",
        _ => "debug",
    };
    let filter = tracing_subscriber::EnvFilter::new(env_filter.unwrap_or(level));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_ansi(!no_color)
        .try_init();
}
