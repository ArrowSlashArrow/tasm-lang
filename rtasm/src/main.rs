#![warn(clippy::std_instead_of_core, clippy::std_instead_of_alloc)]

extern crate alloc;

use std::path::PathBuf;

use anyhow::{Error, Result, anyhow};
use chrono::Local;
use clap::Parser;

use gdlib::cclocallevels::gdlevel::leveldata::{GDLevelHeaderKey, GDLevelHeaderValue};
use gdlib::cclocallevels::gdlevel::{CCLocalLevels, GDLevel};
use gdlib::cclocallevels::gdobj::ids::level_header;
use gdlib::cclocallevels::gdobj::serialise_objects;
use gdlib::core::get_cclocallevels_path;
use tasmc::core::consts::GROUP_LIMIT;
use tasmc::lexer::stdlib_dir;
use tungstenite::{Message, connect};

use crate::core::{
    error::ERROR_DOCS,
    print_errors, print_warnings,
    structs::Tasm,
    watcher::{FIRST_UNWATCHABLE_GROUP, add_group_watcher},
};

use crate::linker::Linker;

mod linker;

use tasmc::{core, instr, lexer, log};
#[cfg(test)]
mod tests;

const VERSION: &str = if env!("CARGO_PKG_VERSION_PRE").is_empty() {
    concat!("v", env!("CARGO_PKG_VERSION"))
} else {
    concat!(
        "v",
        env!("CARGO_PKG_VERSION_MAJOR"),
        ".",
        env!("CARGO_PKG_VERSION_MINOR"),
        ".",
        env!("CARGO_PKG_VERSION_PATCH"),
        " [",
        env!("CARGO_PKG_VERSION_PRE"),
        "]"
    )
};

#[derive(Parser, Default)]
#[command(about, version = VERSION, author)]
pub struct Args {
    /// Path to input file.
    #[arg(required_unless_present = "error_help")]
    infile: Option<String>,

    /// Whether or not to use release mode.
    /// Release mode optimises routines to be as fast as possible,
    /// but will reduce readability in the editor.
    #[arg(long, short)]
    release: bool,

    /// Export the compiled level as a .gmd, to OUT_PATH if given (a file, or a directory to put
    /// it in). Default: `<level name>.gmd` in the working directory.
    #[arg(long, short = 'g', value_name = "OUT_PATH", num_args = 0..=1)]
    gmd: Option<Option<PathBuf>>,

    /// Export the compiled level as a .gdlvl, to OUT_PATH if given (a file, or a directory to put
    /// it in). Default: `<level name>.gdlvl` in the working directory.
    #[arg(long, short = 'G', value_name = "OUT_PATH", num_args = 0..=1)]
    gdlvl: Option<Option<PathBuf>>,

    /// Whether to send the compiled level to WSLive (optionally specify port)
    #[arg(long, value_name = "PORT", conflicts_with_all = ["gmd", "gdlvl", "clipboard"])]
    wslive: Option<u16>,

    /// Name of exported level
    #[arg(long, value_name = "STRING")]
    level_name: Option<String>,

    /// Starting group offset.
    #[arg(long, default_value_t = 0i16, value_parser = clap::value_parser!(i16))]
    group_offset: i16,

    /// Toggles verbose logging from the compiler
    #[arg(long, short)]
    verbose_logs: bool,

    /// Skips exporting the level. Overrides --gmd, --gdlvl, --wslive, --clipboard
    #[arg(long, conflicts_with_all = ["gmd", "gdlvl", "wslive", "clipboard"])]
    no_export: bool,

    /// Does not require an entry point to be present in the input file.
    /// Useful for compiling utility programs that don't necessarily contain an entry point.
    #[arg(long)]
    no_entry_point: bool,

    /// Disables logging to stdout from the compiler, including verbose logs.
    #[arg(long)]
    no_log: bool,

    /// Sends the level to the clipboard instead of a file.
    /// The compiled objects can be pasted in via BetterEdit.
    ///
    /// If specified, the compiler will ignore any other export arguments and only export to the clipboard - a .gmd will not be produced if both this and --gmd are given.
    #[arg(long, short, conflicts_with_all = ["gmd", "gdlvl", "wslive"])]
    clipboard: bool,

    /// Prints help for a specific error code.
    #[arg(long, short, default_value_t = 0)]
    error_help: usize,

    /// Displays all dependencies of the program being compiled
    #[arg(long, short = 'D')]
    dependencies: bool,

    /// Show intermediate linker output. Used primarily for debugging.
    #[arg(long, short)]
    linker_output: bool,

    /// Disables the compiler from inserting the _init routine's triggers into the level. Does not skip parsing it. Useful when the _init routine is already in the level
    #[arg(long)]
    skip_init: bool,

    /// Makes the spawn trigger of the ioblock for the _start routine have `spawn ordered` disabled.
    #[arg(long, short)]
    unordered_start: bool,

    /// Adds a group watcher to the level: each group n below 1000 pulses colour channel n when it
    /// runs, and a text object "n" with detail colour n shows it. Useful for seeing what groups activate and when for debugging.
    #[arg(long, short)]
    watcher: bool,

    /// Directory of the standard library. By default, `stdlib/` next to tasmc (following
    /// symlinks), else %APPDATA%\tasm\stdlib on Windows and ~/.local/share/tasm/stdlib on Linux/macOS.
    #[arg(long, short)]
    stdlib: Option<String>,

    /// Enables two player mode on the level.
    #[arg(long, short = '2')]
    two_player: bool,
}

/// Where to write an exported level: the given file, a file named after the level in the given
/// directory, or `<level name>.<ext>` if no path was given.
fn export_path(out: &Option<PathBuf>, level_name: &str, ext: &str) -> PathBuf {
    let default = PathBuf::from(format!("{level_name}.{ext}"));
    match out {
        Some(dir) if dir.is_dir() => dir.join(default.file_name().unwrap_or(default.as_os_str())),
        Some(path) => path.clone(),
        None => default,
    }
}

fn use_wslive(level: GDLevel, port: u16) -> Result<(), Error> {
    let ws_url = format!("ws://127.0.0.1:{}", port);
    let (mut socket, _response) = connect(&ws_url)?;

    let objects_str = match level.get_decrypted_data() {
        Some(data) => serialise_objects(data.objects),
        None => return Ok(()),
    };

    let payload = format!(
        r#"{{
        "action": "ADD_OBJECTS",
        "objects": "{}",
        "close": true
    }}"#,
        objects_str
    );

    socket.send(Message::Text(payload))?;
    let _ = socket.close(None);

    Ok(())
}

fn export_to_savefile(level: GDLevel, logs_enabled: bool) -> Result<(), Error> {
    if get_cclocallevels_path().is_none() {
        log!(logs_enabled, err "Unable to find savefile. Please pass --gmd.");
        return Err(anyhow!("savefile not found"));
    }

    let mut savefile = CCLocalLevels::from_local()?;
    savefile.add_level(level);
    savefile.export_to_savefile()?;
    log!(logs_enabled, "Exported to savefile.");
    Ok(())
}

fn parse_main(args: &Args) -> Result<(Tasm, i16)> {
    let main_path = PathBuf::from(&args.infile.clone().unwrap()).canonicalize()?;
    // note: the path for each module must be relative to the module! not doing so may cause overwrites in the cache.
    // relative path qualifier: (module, is done)
    let start_using_this_group = match args.group_offset {
        g if g < 0 => {
            return Err(anyhow!(
                "Invalid group offset {g}: group offset is negative."
            ));
        }
        g if g > GROUP_LIMIT => {
            return Err(anyhow!(
                "Invalid group offset {g}: group offset is above GROUP_LIMIT."
            ));
        }
        g => g,
    };

    let stdlib_path = match args.stdlib {
        // relative to the working directory, not to the importing file
        Some(ref p) => std::path::absolute(p)?,
        None => stdlib_dir(),
    };

    let mut linker = Linker::init(args, &stdlib_path, start_using_this_group);

    let mut main_module = match linker.parse_module(&main_path, !args.no_entry_point) {
        Ok(m) => m,
        Err(e) => {
            if !args.no_log {
                print_errors(e, "Unable to compile main module");
            }
            return Err(anyhow!("compile fail"));
        }
    };

    if args.dependencies && !args.no_log {
        println!("Using dependencies:");
        for k in linker.module_cache.keys() {
            if k != &main_path {
                println!("* {}", k.to_string_lossy().trim_start_matches(r"\\?\"));
            }
        }
    }

    // the last routine group, after unused library routines have been dropped
    let curr_group = match linker.post_link_processing(&mut main_module, &main_path) {
        Ok(g) => g,
        Err(e) => {
            if !args.no_log {
                eprintln!("Unable to compile to level");
                for err in e {
                    eprintln!("{err}");
                }
            }
            return Err(anyhow!(""));
        }
    };

    Ok((main_module, curr_group))
}

// #[cfg(not(target_os = "windows"))]
fn send_to_clipboard(payload: &String) -> Result<()> {
    use arboard::Clipboard;

    let mut clipboard = Clipboard::new()?;
    clipboard.set_text(payload)?;
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn send_to_clipboard(payload: &String) -> Result<()> {
    let mut ctx = copypasta_ext::try_context().ok_or_else(|| anyhow!("No clipboard available."))?;
    ctx.set_contents(payload.into()).map_err(|e| anyhow!(e))?;
    Ok(())
}

fn main() -> Result<()> {
    let args = Args::parse();
    if args.error_help != 0 {
        match ERROR_DOCS.get(args.error_help) {
            Some(s) => println!("{s}"),
            None => println!("No documentation for E{:0>4}.", args.error_help),
        };
        return Ok(());
    }

    log!(!args.no_log, "Parsing tasm...");

    let (mut main_module, curr_group) = parse_main(&args)?;

    if args.linker_output && !args.no_log {
        println!("------- linker output -------");
        for routine in main_module.routines.iter() {
            println!("{}: ({})", routine.ident, routine.group);
            for instr in routine.instructions.iter() {
                println!(
                    "    {} {} | {}",
                    instr.ident,
                    instr
                        .args
                        .iter()
                        .map(|a| format!("{a:?}"))
                        .collect::<Vec<_>>()
                        .join(", "),
                    instr
                        .flags
                        .iter()
                        .map(|a| format!("{a:?}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
        }
        println!("----- end linker output -----");
    }

    main_module.release_mode = args.release;

    let level_name = match args.level_name {
        Some(l) => l,
        None => PathBuf::from(args.infile.unwrap())
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .to_string(),
    };

    log!(!args.no_log, "Encoding level...");

    let compiled = main_module.handle_routines_inner(
        &level_name,
        curr_group,
        args.skip_init,
        args.unordered_start,
    );
    if !args.no_log {
        print_warnings(main_module.errors.iter().filter(|w| w.is_warn));
    }
    let mut level = match compiled {
        Err(e) => {
            if !args.no_log {
                print_errors(
                    e.into_iter()
                        .filter_map(|e| match e.is_warn {
                            true => None,
                            false => Some(e),
                        })
                        .collect::<Vec<_>>(),
                    "Unable to compile to level",
                );
            }
            return Err(anyhow!("compile error (see stderr)"));
        }
        Ok(l) => l,
    };

    log!(
        !args.no_log,
        "Using groups {} - {}",
        args.group_offset + 1,
        curr_group
    );

    if args.watcher {
        // routine groups only: auxiliary groups (from compares) aren't watched
        let routine_groups: Vec<i16> = main_module.routines.iter().map(|r| r.group).collect();
        let summary = add_group_watcher(&mut level, &routine_groups);
        log!(!args.no_log, "Watching {} groups", summary.watched);
        if !summary.unwatchable.is_empty() && !args.no_log {
            eprintln!(
                "warning: the group watcher can't watch groups {FIRST_UNWATCHABLE_GROUP} and up \
                 (they have no colour channel): {} groups not watched, from {} to {}",
                summary.unwatchable.len(),
                summary.unwatchable[0],
                summary.unwatchable[summary.unwatchable.len() - 1]
            );
        }
    }

    if args.two_player
        && let Some(data) = level.get_decrypted_data_ref()
    {
        data.headers.insert(
            GDLevelHeaderKey::from_id(level_header::TWO_PLAYER_MODE),
            GDLevelHeaderValue::Bool(true),
        );
    }

    if args.no_export {
        return Ok(());
    }

    if let Some(data) = level.get_decrypted_data_ref() {
        data.headers.insert(
            GDLevelHeaderKey::from_id(level_header::PLATFORMER_MODE),
            GDLevelHeaderValue::Bool(true),
        );
    }

    level.identity.description = Some(format!(
        "Compiled with tasmc {VERSION} on {}{}",
        Local::now().format("%Y/%m/%d %H:%M:%S").to_string(),
        if args.release { " (release)" } else { "" }
    ));

    if args.clipboard {
        let obj_str = serialise_objects(level.get_decrypted_data().unwrap().objects);
        match send_to_clipboard(&obj_str) {
            Ok(_) => log!(!args.no_log, "Objects sent to clipboard successfully."),
            Err(e) => eprintln!("Failed to send objects to clipboard: {e}"),
        };

        return Ok(());
    }

    match args.wslive {
        Some(port) => match use_wslive(level, port) {
            Ok(()) => log!(!args.no_log, "Sent to WSLive"),
            Err(e) => log!(!args.no_log, err "Failed to send to WSLive: {}", e),
        },
        None => {
            if args.gmd.is_none() && args.gdlvl.is_none() {
                if let Err(e) = export_to_savefile(level, !args.no_log) {
                    log!(!args.no_log, err "Unable to export to savefile: {e}")
                }
            } else {
                if let Some(out) = &args.gmd {
                    let path = export_path(out, &level_name, "gmd");
                    match level.export_to_gmd(&path) {
                        Ok(()) => log!(!args.no_log, "Exported to {}", path.display()),
                        Err(e) => eprintln!("Failed to export to {}: {e}", path.display()),
                    }
                }
                if let Some(out) = &args.gdlvl {
                    let path = export_path(out, &level_name, "gdlvl");
                    match level.export_to_gdlvl(&path) {
                        Ok(()) => log!(!args.no_log, "Exported to {}", path.display()),
                        Err(e) => eprintln!("Failed to export to {}: {e}", path.display()),
                    }
                }
            }
        }
    }

    Ok(())
}
