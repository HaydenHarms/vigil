mod disks;
mod overview;
mod processes;
mod shell;
mod startup;
mod widgets;

use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, Instant};

use eframe::egui::{self, ViewportCommand};
use raw_window_handle::HasWindowHandle;

use crate::{
    sampler::Sampler,
    startup_apps::{self, Entry},
    theme::T,
    tray::Tray,
    win::{Instance, Listener, Window},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Overview,
    Processes,
    Disks,
    Startup,
}

impl Page {
    fn title(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Processes => "Processes",
            Self::Disks => "Disks",
            Self::Startup => "Startup apps",
        }
    }

    fn icon(self) -> char {
        match self {
            Self::Overview => '\u{e80f}',
            Self::Processes => '\u{e9d9}',
            Self::Disks => '\u{eda2}',
            Self::Startup => '\u{e7e8}',
        }
    }
}

pub type ShotResult = Arc<Mutex<Option<Result<(), String>>>>;

struct Shot {
    path: Option<PathBuf>,
    ready: Instant,
    deadline: Instant,
    result: ShotResult,
}

pub struct App {
    page: Page,
    icons: bool,
    sampler: Sampler,
    processes: processes::State,
    disks: disks::State,
    startup: Option<(Vec<Entry>, Vec<String>)>,
    host: String,
    window: Option<Window>,
    _listener: Option<Listener>,
    _tray: Option<Tray>,
    quit: Arc<AtomicBool>,
    quitting: bool,
    first_frame: bool,
    shot: Option<Shot>,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        instance: Option<Instance>,
        background: bool,
        shot: Option<PathBuf>,
        page: Page,
        result: ShotResult,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let icons = T.install(&cc.egui_ctx);
        let sampler = Sampler::start(!background);
        let quit = Arc::new(AtomicBool::new(false));
        let (window, listener, tray) = if let Some(instance) = instance {
            let raw = cc.window_handle()?.as_raw();
            let window = Window::new(
                raw,
                !background,
                sampler.requests.clone(),
                cc.egui_ctx.clone(),
            )
            .ok_or("Vigil requires a Win32 window")?;
            let tray = Tray::new(window.clone(), cc.egui_ctx.clone(), quit.clone())?;
            let listener = instance.listen(window.clone());
            (Some(window), Some(listener), Some(tray))
        } else {
            (None, None, None)
        };
        Ok(Self {
            page,
            icons,
            sampler,
            processes: processes::State::default(),
            disks: disks::State::default(),
            startup: None,
            host: sysinfo::System::host_name().unwrap_or_else(|| "Windows".into()),
            window,
            _listener: listener,
            _tray: tray,
            quit,
            quitting: false,
            first_frame: true,
            shot: shot.map(|path| Shot {
                path: Some(path),
                ready: Instant::now() + Duration::from_secs(2),
                deadline: Instant::now() + Duration::from_secs(7),
                result,
            }),
        })
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let (closing, escape, minimized) = ctx.input(|input| {
            (
                input.viewport().close_requested(),
                input.key_pressed(egui::Key::Escape),
                input.viewport().minimized,
            )
        });
        let first_frame = std::mem::take(&mut self.first_frame);
        if let Some(window) = &self.window {
            if first_frame && window.hidden() {
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            }
            if self.quit.load(Ordering::Acquire) && !self.quitting {
                self.quitting = true;
                window.close();
                ctx.send_viewport_cmd(ViewportCommand::Close);
            } else if !self.quitting {
                if closing || escape {
                    ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                    window.hide();
                } else {
                    window.sync_minimized(minimized);
                    window.take_focus();
                }
            }
        }
        if let Some(shot) = &mut self.shot {
            let elapsed = Instant::now();
            let data_ready = {
                let snapshot = self.sampler.snapshot.lock().unwrap();
                match self.page {
                    Page::Overview => snapshot.cpu_history.values().len() >= 2,
                    Page::Processes => snapshot.process_cpu_ready,
                    Page::Disks => self.disks.ready(),
                    Page::Startup => true,
                }
            };
            if elapsed >= shot.ready && (data_ready || elapsed >= shot.deadline) {
                if let Some(path) = shot.path.take() {
                    let result = shot.result.clone();
                    let ctx = ctx.clone();
                    ctx.clone().send_viewport_cmd(ViewportCommand::Screenshot(
                        egui::ScreenshotCallback::new(move |image| {
                            *result.lock().unwrap() =
                                Some(write_png(&path, &image).map_err(|error| error.to_string()));
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                            ctx.request_repaint();
                        }),
                    ));
                }
            } else {
                ctx.request_repaint_after(
                    shot.ready
                        .saturating_duration_since(elapsed)
                        .max(Duration::from_millis(100)),
                );
            }
        }
        // Never schedule frames while hidden: painting a hidden GL window can
        // block in SwapBuffers and freeze the UI thread (and the tray with it).
        // `Window::show` requests a repaint when the window comes back.
        if !self.window.as_ref().is_some_and(Window::hidden) {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self._listener.take();
        self._tray.take();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let snapshot = self.sampler.snapshot.lock().unwrap().clone();
        shell::top(ui, self.page, self.icons, &mut self.processes.query);
        shell::sidebar(ui, &mut self.page, self.icons, &self.host, snapshot.uptime);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(T.bg).inner_margin(T.content_margin))
            .show(ui, |ui| match self.page {
                Page::Overview => overview::show(ui, &snapshot, self.icons),
                Page::Processes => self.processes.show(ui, &snapshot, &self.sampler),
                Page::Disks => self.disks.show(ui, self.icons),
                Page::Startup => {
                    let (entries, errors) = self.startup.get_or_insert_with(startup_apps::discover);
                    startup::show(ui, entries, errors);
                }
            });
    }
}

fn write_png(
    path: &std::path::Path,
    image: &egui::ColorImage,
) -> Result<(), Box<dyn std::error::Error>> {
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut encoder = png::Encoder::new(file, image.size[0].try_into()?, image.size[1].try_into()?);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    let rgba: Vec<u8> = image
        .pixels
        .iter()
        .flat_map(|color| color.to_srgba_unmultiplied())
        .collect();
    writer.write_image_data(&rgba)?;
    writer.finish()?;
    Ok(())
}
