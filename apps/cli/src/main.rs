// SPDX-License-Identifier: GPL-3.0-or-later
//! `lento` command-line interface (SPEC-CLI-*). Thin client of the shared engine.

#[macro_use]
mod i18n;
mod analyze_cmd;
mod args;
mod batch;
mod exit;
mod fx;
mod info;
mod play;
mod practice;
mod render;
mod sess;
mod session_cmd;
mod settings;
mod signal;
mod stems_cmd;

use std::process::ExitCode;

use clap::{ColorChoice, CommandFactory, FromArgMatches};

use args::{Cli, Command};
use exit::{CliError, Exit};

fn main() -> ExitCode {
    let no_color = std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty())
        || std::env::args_os()
            .skip(1)
            .take_while(|a| a != "--")
            .any(|a| a == "--no-color");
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
            eprintln!("{}", tr!("cli-error", "e" => e));
            e.exit().into()
        }
    }
}

fn run(cli: &Cli, no_color: bool) -> Result<Exit, CliError> {
    let default_processing = args::Processing::default();
    let processing = match &cli.command {
        Command::Render(r) => &r.processing,
        Command::Play(p) => &p.processing,
        Command::Batch(b) => &b.processing,
        Command::Info(_) | Command::Session(_) | Command::Stems(_) | Command::Analyze(_) => {
            &default_processing
        }
    };
    let (mut layer, clamp_warnings) = settings::flag_layer(&cli.global, processing)?;
    if let Command::Play(p) = &cli.command {
        layer.device.clone_from(&p.device);
    }
    let loaded = lento_config::load(&lento_config::Overrides {
        config: cli.global.config.clone(),
        flags: layer,
    })
    .map_err(|e| match &cli.global.config {
        Some(_) => CliError::Usage(e.to_string()),
        None => CliError::Config(e),
    })?;
    init_logging(&cli.global, loaded.config.log.as_deref(), no_color);
    i18n::init(loaded.config.gui.language.as_deref());
    if cli.global.quiet == 0 {
        let config_warnings = loaded.warnings.iter().map(ToString::to_string);
        for w in clamp_warnings.into_iter().chain(config_warnings) {
            eprintln!("{}", tr!("cli-warning", "w" => w));
        }
    }
    match &cli.command {
        Command::Info(a) => run_info(&cli.global, &loaded.config, a),
        Command::Session(c) => session_cmd::run(&cli.global, &loaded.config, c),
        Command::Render(r) => render::run(&cli.global, r, &loaded.config),
        Command::Play(p) => play::run(&cli.global, p, &loaded.config),
        Command::Batch(b) => batch::run(&cli.global, b, &loaded.config),
        Command::Stems(c) => stems_cmd::run(&cli.global, c),
        Command::Analyze(a) => analyze_cmd::run(&cli.global, a),
    }
}

fn run_info(
    g: &args::Global,
    cfg: &lento_config::Config,
    a: &args::InfoArgs,
) -> Result<Exit, CliError> {
    let mut entries = Vec::new(); // one per input, in order
    let mut first_err: Option<CliError> = None;
    for f in &a.files {
        match info::read(f, sess::open(g, cfg, f).ok().flatten().as_ref()) {
            Ok(i) => entries.push(Ok(i)),
            Err(e) => {
                eprintln!("{}", tr!("cli-error", "e" => e));
                entries.push(Err((f, e.to_string())));
                if first_err.is_none() {
                    first_err = Some(e);
                }
            }
        }
    }
    let ok_count = entries.iter().filter(|e| e.is_ok()).count();
    if ok_count > 0 {
        let text = if g.json {
            // One document for one file, an array (aligned with the inputs, failures
            // as `{path, error}` objects) for several (SPEC-CLI-011 AC2).
            let values: Vec<serde_json::Value> = entries
                .iter()
                .map(|e| match e {
                    Ok(i) => serde_json::to_value(i).unwrap_or_default(),
                    Err((p, msg)) => {
                        serde_json::json!({"path": p.display().to_string(), "error": msg})
                    }
                })
                .collect();
            let doc = if values.len() == 1 {
                serde_json::to_string_pretty(&values[0])
            } else {
                serde_json::to_string_pretty(&values)
            };
            doc.map_err(|e| CliError::Other(e.to_string()))? + "\n"
        } else {
            let parts: Vec<String> = entries
                .iter()
                .filter_map(|e| e.as_ref().ok())
                .map(info::render_text)
                .collect();
            parts.join("\n")
        };
        write_stdout(&text)?;
    }
    Ok(first_err.map_or(Exit::Success, |e| e.exit()))
}

/// Writes to stdout; a closed pipe ends the command quietly.
fn write_stdout(text: &str) -> Result<(), CliError> {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
        Err(e) if e.kind() != std::io::ErrorKind::BrokenPipe => Err(CliError::Other(e.to_string())),
        _ => Ok(()),
    }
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
