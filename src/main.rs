//! FL.music: a simple music player for the Navidrome server of the family.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod api;
mod config;
mod downloads;
mod model;
mod player;
mod rules;
mod system;
mod ui;
mod updater;

use config::Settings;
use downloads::Downloads;
use eframe::egui::{Context, IconData, RawInput, Ui, ViewportBuilder};
use player::Player;
use std::cell::RefCell;
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::mpsc::channel;
use system::commands::{Command, Commands};
use system::instance::Instance;
use ui::app::App;
use ui::images::{LOGO, render_svg};

/// Smallest window that can be used.
const MIN_SIZE: [f32; 2] = [640.0, 480.0];

/// Pixels of the icon of the window.
const ICON_SIZE: u32 = 128;

/// The app, which goes on when its window is closed.
type SharedApp = Rc<RefCell<Option<App>>>;

/// What the window draws.
struct Window {
    app: SharedApp,
    /// Time of the previous windows, in seconds. The clock of each window starts from zero, and the
    /// app keeps moments of that clock.
    earlier: f64,
}

impl eframe::App for Window {
    /// Makes the clock go on from where the previous window left it, and softens the wheel.
    fn raw_input_hook(&mut self, _ctx: &Context, input: &mut RawInput) {
        input.time = input.time.map(|time| time + self.earlier);
        if let Some(app) = &mut *self.app.borrow_mut() {
            app.wheel.attend(input);
        }
    }

    /// Attends the orders from outside the window, even if it's covered and can't draw.
    fn logic(&mut self, _ctx: &Context, _frame: &mut eframe::Frame) {
        if let Some(app) = &mut *self.app.borrow_mut() {
            app.attend_commands();
        }
    }

    /// Draws a frame.
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        if let Some(app) = &mut *self.app.borrow_mut() {
            app.draw(ui);
        }
    }

    /// Saves everything when the window closes.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(app) = &mut *self.app.borrow_mut() {
            app.save();
        }
    }
}

/// Describes the window, in the place where it was the last time.
fn window_options(settings: &Settings) -> eframe::NativeOptions {
    let picture = render_svg(LOGO, ICON_SIZE);
    let icon = IconData {
        rgba: picture.pixels().iter().flat_map(|pixel| pixel.to_srgba_unmultiplied()).collect(),
        width: ICON_SIZE,
        height: ICON_SIZE,
    };
    let (width, height) = settings.window_size;
    let mut viewport = ViewportBuilder::default()
        .with_title("FL.music")
        .with_app_id("fl-music")
        .with_icon(icon)
        .with_decorations(false)
        .with_min_inner_size(MIN_SIZE)
        .with_inner_size([width.max(MIN_SIZE[0]), height.max(MIN_SIZE[1])])
        .with_maximized(settings.maximized);
    if let Some((x, y)) = settings.window_position {
        viewport = viewport.with_position([x, y]);
    }
    eframe::NativeOptions { viewport, run_and_return: true, ..Default::default() }
}

/// Runs the app until the user quits. Returns the program to start afterwards, if any.
fn run(commands: &Commands) -> Result<Option<std::path::PathBuf>, eframe::Error> {
    let settings = config::load_settings();
    let (changed, changes) = channel();
    let waker = commands.clone();
    let folder = settings.download_folder.clone().unwrap_or_else(config::default_download_folder);
    let repainter = commands.clone();
    let downloads = Downloads::new(config::config_dir(), folder, move || repainter.repaint());
    let player = Player::new(&settings, downloads.clone(), move || {
        waker.repaint();
        // Nobody listens where there are no media keys.
        _ = changed.send(());
    });
    // The first window starts these.
    let mut first = Some((settings.clone(), changes));
    let mut settings = settings;
    let app = SharedApp::default();
    loop {
        let (shared, started) = (Rc::clone(&app), first.take());
        let (player_of_app, commands_of_app) = (player.clone(), commands.clone());
        let downloads_of_app = downloads.clone();
        eframe::run_native(
            "fl-music",
            window_options(&settings),
            Box::new(move |context| {
                let ctx = &context.egui_ctx;
                let mut earlier = 0.0;
                if let Some((settings, changes)) = started {
                    let window = system::media::window_handle();
                    let commands = commands_of_app.clone();
                    system::media::start(player_of_app.clone(), changes, commands, window);
                    let (player, downloads) = (player_of_app, downloads_of_app);
                    let app = App::new(ctx, settings, player, downloads, commands_of_app);
                    *shared.borrow_mut() = Some(app);
                } else if let Some(app) = &mut *shared.borrow_mut() {
                    earlier = app.attach(ctx);
                }
                Ok(Box::new(Window { app: shared, earlier }))
            }),
        )?;
        let mut app = app.borrow_mut();
        let Some(app) = app.as_mut() else {
            return Ok(None);
        };
        #[cfg(all(target_os = "linux", target_env = "gnu"))]
        system::glibc::return_memory_now();
        // Without a window, the music goes on until the icon asks for something.
        let quits = if app.is_reopening() {
            commands.take().contains(&Command::Quit)
        } else {
            !app.stays_open() || commands.wait().contains(&Command::Quit)
        };
        if quits {
            // The music may have gone on after the window closed.
            player.save();
            downloads.save();
            return Ok(app.relaunch.take());
        }
        settings = config::load_settings();
    }
}

/// Starts the app, unless it's already running.
fn main() -> ExitCode {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    system::glibc::return_memory_soon();
    let commands = Commands::default();
    let instance = match Instance::acquire(&commands) {
        Ok(Some(instance)) => instance,
        Ok(None) => return ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("The folder of the settings can't be used: {error}");
            return ExitCode::FAILURE;
        }
    };
    let result = run(&commands);
    // The new copy could not start while this one holds its place.
    drop(instance);
    match result {
        Ok(Some(program)) => {
            if let Err(error) = std::process::Command::new(program).spawn() {
                eprintln!("The new version couldn't be started: {error}");
            }
            ExitCode::SUCCESS
        }
        Ok(None) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("The window couldn't be opened: {error}");
            ExitCode::FAILURE
        }
    }
}
