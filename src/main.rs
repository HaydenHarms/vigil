#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod disks;
mod format;
mod logo;
mod sampler;
mod startup_apps;
mod theme;
mod tray;
mod ui;
mod win;

use std::path::PathBuf;
use ui::Page;

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Open { background: bool },
    Autostart(bool),
    Hook(bool),
    Shot(PathBuf, Page),
}

fn parse(args: &[String]) -> Result<Command, &'static str> {
    let first = args.first().map(String::as_str);
    match first {
        Some("--autostart") => match args.get(1).map(String::as_str) {
            Some("on") if args.len() == 2 => Ok(Command::Autostart(true)),
            Some("off") if args.len() == 2 => Ok(Command::Autostart(false)),
            _ => Err("Usage: vigil --autostart on|off"),
        },
        Some("--install-hook") => Ok(Command::Hook(true)),
        Some("--uninstall-hook") => Ok(Command::Hook(false)),
        Some("--shot") => {
            let [_, out, rest @ ..] = args else {
                return Err(
                    "Usage: vigil --shot <out.png> [--page overview|processes|disks|startup]",
                );
            };
            let page = match rest {
                [] => Page::Overview,
                [flag, value] if flag == "--page" => match value.as_str() {
                    "overview" => Page::Overview,
                    "processes" => Page::Processes,
                    "startup" => Page::Startup,
                    "disks" => Page::Disks,
                    _ => return Err("Unknown screenshot page"),
                },
                _ => return Err("Expected --page overview|processes|disks|startup"),
            };
            Ok(Command::Shot(out.into(), page))
        }
        _ => Ok(Command::Open {
            background: first == Some("--background"),
        }),
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let command = parse(&std::env::args().skip(1).collect::<Vec<_>>())?;
    let (instance, background, shot, page) = match command {
        Command::Autostart(on) => return win::autostart(on),
        Command::Hook(on) => return win::hook(on),
        Command::Shot(path, page) => (None, false, Some(path), page),
        Command::Open { background } => {
            let Some(instance) = win::single_instance()? else {
                return Ok(());
            };
            (Some(instance), background, None, Page::Overview)
        }
    };
    let is_shot = shot.is_some();
    let viewport = theme::Theme::viewport(background, is_shot);
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        // A hidden window with vsync on can block forever in SwapBuffers.
        glow_options: eframe::egui_glow::GlowConfiguration {
            vsync: false,
            ..Default::default()
        },
        persist_window: false,
        ..Default::default()
    };
    let result = std::sync::Arc::new(std::sync::Mutex::new(None));
    let shot_result = result.clone();
    eframe::run_native(
        "Vigil",
        options,
        Box::new(move |cc| {
            Ok(Box::new(ui::App::new(
                cc,
                instance,
                background,
                shot,
                page,
                shot_result,
            )?))
        }),
    )?;
    if is_shot {
        result
            .lock()
            .unwrap()
            .take()
            .ok_or("Screenshot was not captured")??;
    }
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        win::attach_console();
        eprintln!("Vigil: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Result<Command, &'static str> {
        parse(&values.iter().map(ToString::to_string).collect::<Vec<_>>())
    }

    #[test]
    fn parses_normal_and_redirected_invocations() {
        assert_eq!(args(&[]), Ok(Command::Open { background: false }));
        assert_eq!(args(&[r"C:\Windows\system32\taskmgr.exe", "/4"]), args(&[]));
        assert_eq!(
            args(&["--background"]),
            Ok(Command::Open { background: true })
        );
    }

    #[test]
    fn parses_cli_operations() {
        assert_eq!(args(&["--autostart", "off"]), Ok(Command::Autostart(false)));
        assert_eq!(args(&["--install-hook"]), Ok(Command::Hook(true)));
        assert_eq!(args(&["--uninstall-hook"]), Ok(Command::Hook(false)));
        assert_eq!(
            args(&["--shot", "out.png", "--page", "startup"]),
            Ok(Command::Shot("out.png".into(), Page::Startup))
        );
        assert!(args(&["--autostart"]).is_err());
        assert!(args(&["--shot", "out.png", "--page", "other"]).is_err());
    }
}
