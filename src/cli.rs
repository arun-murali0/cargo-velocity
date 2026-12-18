//! Command handling for `cargo velocity`.

use crate::detect;
use cargo_velocity::init;
use cargo_velocity::inspect;
use cargo_velocity::install::{self, Manager, Os};
use cargo_velocity::plan::{self, Inputs, Mode, Plan};
use cargo_velocity::sccache;
use std::{
    collections::BTreeMap,
    env,
    io::{self, BufRead, IsTerminal, Write},
    path::Path,
    process::{Command, ExitCode},
};

/// Build with full caching: sccache also caches workspace crates.
const FULL_CACHE_FLAG: &str = "--velocity-full-cache";
/// Print the plan instead of running Cargo.
const EXPLAIN_FLAG: &str = "--velocity-explain";
/// Line-table debug info for dev builds: smaller, faster links, no debugger locals.
const LEAN_DEBUG_FLAG: &str = "--velocity-lean-debug";

/// Entry point. `raw` is the argument list without the program name.
pub fn run(raw: Vec<String>) -> ExitCode {
    let mut mode = Mode::Dev;
    let mut explain = false;
    let mut lean_debug = false;
    let mut args = Vec::new();
    for arg in plan::cargo_args(raw) {
        match arg.as_str() {
            FULL_CACHE_FLAG => mode = Mode::FullCache,
            EXPLAIN_FLAG => explain = true,
            LEAN_DEBUG_FLAG => lean_debug = true,
            _ => args.push(arg),
        }
    }

    match args.first().map(String::as_str) {
        None => {
            usage();
            ExitCode::from(2)
        }
        Some("doctor") => doctor(&args[1..]),
        Some("setup") => setup(&args[1..]),
        Some("init") => init_project(&args[1..]),
        Some(_) => build(&args, mode, explain, lean_debug),
    }
}

fn usage() {
    eprintln!("usage: cargo velocity <cargo-subcommand> [args...]");
    eprintln!("       cargo velocity doctor");
    eprintln!("       cargo velocity setup [--yes] [--dry-run]");
    eprintln!("       cargo velocity init [--yes] [--force]");
    eprintln!("options for builds:");
    eprintln!("       {FULL_CACHE_FLAG}   also cache workspace crates (CI, fresh checkouts)");
    eprintln!("       {EXPLAIN_FLAG}      print the plan without running cargo");
    eprintln!("       {LEAN_DEBUG_FLAG}   line-table debug info in dev builds (faster links)");
}

/// Run a Cargo command with the velocity plan applied.
fn build(args: &[String], mode: Mode, explain: bool, lean_debug: bool) -> ExitCode {
    let plan = plan::plan(&gather_inputs(mode, lean_debug));
    for note in &plan.notes {
        eprintln!("velocity: {note}");
    }

    if explain {
        print_plan(&plan, args);
        return ExitCode::SUCCESS;
    }

    match Command::new("cargo").args(args).envs(&plan.env).status() {
        Ok(status) if status.success() => ExitCode::SUCCESS,
        Ok(status) => {
            let code = status.code().unwrap_or(1);
            ExitCode::from(u8::try_from(code).unwrap_or(1))
        }
        Err(e) => {
            eprintln!("velocity: failed to run cargo: {e}");
            ExitCode::FAILURE
        }
    }
}

fn gather_inputs(mode: Mode, lean_debug: bool) -> Inputs {
    Inputs {
        existing_env: env::vars().collect::<BTreeMap<_, _>>(),
        sccache_installed: detect::on_path("sccache"),
        mode,
        sccache_version: detect::tool_version("sccache"),
        passthrough: detect::passthrough(),
        lean_debug,
        manifest_sources: detect::manifest_sources(),
    }
}

fn print_plan(plan: &Plan, args: &[String]) {
    for (key, value) in &plan.env {
        println!("{key}={value}");
    }
    println!("cargo {}", args.join(" "));
}

/// `cargo velocity doctor`: report the tools, binaries, and problems.
fn doctor(flags: &[String]) -> ExitCode {
    if let Some(unknown) = flags.first() {
        eprintln!("velocity doctor: unknown option {unknown}");
        return ExitCode::from(2);
    }

    let os = detect::os();
    let manager = detect::manager();
    let sccache_present = detect::on_path("sccache");

    println!("platform:        {} ({})", os_name(os), env::consts::ARCH);
    println!(
        "package manager: {}",
        manager.map_or("none found".to_string(), |m| m.binary().to_string())
    );
    println!("linker:          rustc's bundled lld (no override)");
    println!();
    report_tool("sccache", sccache_present, detect::tool_version("sccache"));
    if let Some(version) = detect::tool_version("sccache") {
        let port = sccache::server_port(&version);
        println!(
            "{:<16} port {port}: {}",
            "sccache server",
            server_status(port)
        );
        if let Some(stats) = sccache_stats(port) {
            println!("{:<16} {}", "cache", describe_stats(&stats));
        }
    }

    println!();
    let binaries_ok = report_binary_versions();
    let config_ok = report_project_config();
    report_env_conflicts();

    let missing = install::missing_packages(sccache_present);
    println!();
    if missing.is_empty() && binaries_ok && config_ok {
        println!("everything velocity uses is installed and consistent.");
    } else {
        if !missing.is_empty() {
            println!(
                "run `cargo velocity setup` to install: {}",
                missing.join(", ")
            );
        }
        if !binaries_ok {
            println!("fix: reinstall cargo-velocity and velocity-passthrough at the same version");
        }
        if !config_ok {
            println!("fix: install the tools the project config names, or remove the config");
        }
    }
    ExitCode::SUCCESS
}

/// `cargo velocity setup [--yes] [--dry-run]`: install sccache if it's missing.
fn setup(flags: &[String]) -> ExitCode {
    let yes = flags.iter().any(|f| f == "--yes" || f == "-y");
    let dry_run = flags.iter().any(|f| f == "--dry-run");
    if let Some(unknown) = flags
        .iter()
        .find(|f| !matches!(f.as_str(), "--yes" | "-y" | "--dry-run"))
    {
        eprintln!("velocity setup: unknown option {unknown}");
        return ExitCode::from(2);
    }

    let manager = detect::manager();
    let missing = install::missing_packages(detect::on_path("sccache"));
    if missing.is_empty() {
        println!("nothing to install; sccache is already present.");
        return doctor(&[]);
    }

    let commands = match install::install_commands(manager, &missing, detect::is_root()) {
        Ok(commands) => commands,
        Err(e) => {
            eprintln!("velocity setup: {e}");
            return ExitCode::FAILURE;
        }
    };

    println!("velocity setup will install: {}", missing.join(", "));
    println!("using: {}", manager_name(manager));
    println!();
    for argv in &commands {
        println!("  $ {}", argv.join(" "));
    }
    println!();

    if dry_run {
        println!("dry run: nothing was installed.");
        return ExitCode::SUCCESS;
    }
    if !yes {
        if !io::stdin().is_terminal() {
            eprintln!("velocity setup: not running interactively; rerun with --yes to install");
            return ExitCode::FAILURE;
        }
        if !confirm("Run these commands? [y/N] ") {
            println!("cancelled; nothing was installed.");
            return ExitCode::FAILURE;
        }
    }

    for argv in &commands {
        let Some((program, rest)) = argv.split_first() else {
            continue;
        };
        match Command::new(program).args(rest).status() {
            Ok(status) if status.success() => {}
            Ok(status) => {
                eprintln!("velocity setup: `{}` failed ({status})", argv.join(" "));
                return ExitCode::FAILURE;
            }
            Err(e) => {
                eprintln!("velocity setup: could not run `{}`: {e}", argv.join(" "));
                return ExitCode::FAILURE;
            }
        }
    }

    println!();
    doctor(&[])
}

/// `cargo velocity init [--yes] [--force]`: write the project config for dev mode.
fn init_project(flags: &[String]) -> ExitCode {
    let yes = flags.iter().any(|f| f == "--yes" || f == "-y");
    let force = flags.iter().any(|f| f == "--force");
    if let Some(unknown) = flags
        .iter()
        .find(|f| !matches!(f.as_str(), "--yes" | "-y" | "--force"))
    {
        eprintln!("velocity init: unknown option {unknown}");
        return ExitCode::from(2);
    }

    let path = Path::new(init::CONFIG_PATH);
    if path.exists() && !force {
        eprintln!(
            "velocity init: {} exists; rerun with --force to replace it",
            init::CONFIG_PATH
        );
        return ExitCode::FAILURE;
    }

    let missing: Vec<&str> = ["sccache", "velocity-passthrough"]
        .into_iter()
        .filter(|name| !detect::on_path(name))
        .collect();
    if !missing.is_empty() && !force {
        eprintln!(
            "velocity init: {} not on PATH. Install them first (`cargo velocity setup`), \
             or rerun with --force",
            missing.join(", ")
        );
        return ExitCode::FAILURE;
    }

    let content = init::dev_config();
    println!("{}:", init::CONFIG_PATH);
    print!("{content}");
    println!();
    println!(
        "warning: this makes sccache and velocity-passthrough required for every build of \
         this project, including plain `cargo build`. Anyone without them installed will get \
         build failures. Remove the file to undo this."
    );
    println!();

    if !yes {
        if !io::stdin().is_terminal() {
            println!("dry run: nothing was written. Rerun with --yes to write the file.");
            return ExitCode::SUCCESS;
        }
        if !confirm("Write this file? [y/N] ") {
            println!("cancelled; nothing was written.");
            return ExitCode::FAILURE;
        }
    }

    let write = std::fs::create_dir_all(".cargo").and_then(|()| std::fs::write(path, content));
    match write {
        Ok(()) => {
            println!("wrote {}", init::CONFIG_PATH);
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("velocity init: could not write {}: {e}", init::CONFIG_PATH);
            ExitCode::FAILURE
        }
    }
}

/// The `velocity-passthrough` binary must match this `cargo-velocity`.
/// Returns whether it does.
fn report_binary_versions() -> bool {
    let own = env!("CARGO_PKG_VERSION");
    let Some(path) = detect::passthrough() else {
        println!("velocity-passthrough  not found next to cargo-velocity");
        return false;
    };
    let version = Command::new(&path)
        .arg("--version")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string());
    match version {
        Some(v) if v == own => {
            println!("velocity-passthrough  version {v} (matches)");
            true
        }
        Some(v) => {
            println!("velocity-passthrough  version {v}, cargo-velocity is {own}: reinstall both");
            false
        }
        None => {
            println!("velocity-passthrough  did not report a version");
            false
        }
    }
}

/// A project config that names wrapper tools needs those tools on PATH.
/// Returns whether all of them are present.
fn report_project_config() -> bool {
    let mut all_present = true;
    let needed: Vec<&str> = detect::config_sources()
        .iter()
        .flat_map(|c| init::names_wrapper_tools(c))
        .collect();
    for name in needed {
        if detect::on_path(name) {
            println!("project config       {name} is on PATH");
        } else {
            all_present = false;
            println!(
                "project config       names {name}, which is missing: builds fail until it is installed"
            );
        }
    }
    all_present
}

fn report_env_conflicts() {
    let env: BTreeMap<String, String> = env::vars().collect();
    for message in inspect::env_conflicts(&env) {
        println!("environment          {message}");
    }
}

/// Counters from `sccache --show-stats`, for the server on `port`.
fn sccache_stats(port: u16) -> Option<inspect::CacheStats> {
    let output = Command::new("sccache")
        .arg("--show-stats")
        .env("SCCACHE_SERVER_PORT", port.to_string())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(inspect::parse_stats(&String::from_utf8_lossy(
        &output.stdout,
    )))
}

fn describe_stats(stats: &inspect::CacheStats) -> String {
    match stats.hit_rate() {
        Some(rate) => format!(
            "{} hits, {} misses ({rate:.1}% hit rate), {} not cacheable; counts since the server started",
            stats.hits, stats.misses, stats.non_cacheable
        ),
        None => format!(
            "no cacheable compiles yet; {} not cacheable",
            stats.non_cacheable
        ),
    }
}

/// Whether the sccache server on `port` accepts this client's version.
fn server_status(port: u16) -> &'static str {
    let output = Command::new("sccache")
        .arg("--show-stats")
        .env("SCCACHE_SERVER_PORT", port.to_string())
        .output();
    match output {
        Ok(out) if out.status.success() => "ok",
        Ok(out) if String::from_utf8_lossy(&out.stderr).contains("Mismatch") => {
            "version mismatch on this port"
        }
        Ok(_) => "error; run `sccache --show-stats` to see why",
        Err(_) => "not runnable",
    }
}

fn report_tool(name: &str, present: bool, version: Option<String>) {
    match (present, version) {
        (true, Some(v)) => println!("{name:<16} found    {v}"),
        (true, None) => println!("{name:<16} found"),
        (false, _) => println!("{name:<16} missing"),
    }
}

fn os_name(os: Os) -> &'static str {
    match os {
        Os::Linux => "linux",
        Os::MacOs => "macos",
        Os::Other => "other",
    }
}

fn manager_name(manager: Option<Manager>) -> &'static str {
    manager.map_or("cargo install (sccache only)", Manager::binary)
}

fn confirm(prompt: &str) -> bool {
    print!("{prompt}");
    let _ = io::stdout().flush();
    let mut line = String::new();
    if io::stdin().lock().read_line(&mut line).is_err() {
        return false;
    }
    matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}
