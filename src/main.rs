//! gitk-rs: a Rust rewrite of gitk, the git repository browser, with an
//! egui user interface.

// On Windows, gitk-rs.exe has no console window: terminals run its console
// twin, gitk-rs.com (see `detach`). Debug builds keep the console, for the
// log.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
#[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
mod backend;
mod cli;
#[cfg(any(unix, windows))]
mod detach;
mod details;
mod find;
mod git;
mod graph;
mod placement;
mod settings;
mod split;
mod startup;
mod store;
mod ui;
mod update;
mod view;

use std::process::ExitCode;

use eframe::egui;

/// The application id: eframe's storage directory and the window's class.
const APP_ID: &str = "gitk-rs";

fn main() -> ExitCode {
    // winit and arboard warn about harmless display quirks (under WSLg, on
    // every start), so only their errors are shown unless RUST_LOG says more.
    env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("warn,winit=error,arboard=error"),
    )
    .init();

    let mut cli = match cli::parse(std::env::args().skip(1)) {
        Ok(cli::Action::Run(cli)) => cli,
        Ok(cli::Action::Help) => {
            startup::info(cli::USAGE);
            return ExitCode::SUCCESS;
        }
        Ok(cli::Action::Version) => {
            startup::info(&format!("gitk-rs {}\n", env!("CARGO_PKG_VERSION")));
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            startup::error(&format!("{e}\n\n{}", cli::USAGE));
            return ExitCode::from(2);
        }
    };
    // Like other graphical programs, gitk-rs leaves the terminal free.
    #[cfg(unix)]
    if !cli.foreground {
        let mut env = Vec::new();
        #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
        env.extend(backend::software_gl_env());
        if let Some(code) = detach::start(&env) {
            return code;
        }
    }
    // Started without a console (from Explorer, say), nothing waits.
    #[cfg(windows)]
    if !cli.foreground
        && startup::has_output()
        && let Some(code) = detach::start(&[])
    {
        return code;
    }
    #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
    backend::prefer_software_gl();
    // Where the window goes. Under WSLg this asks Windows, which takes a
    // while, so it starts first.
    #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
    let probe = backend::uses_x11()
        .then(|| placement::Probe::start(backend::is_wslg()))
        .flatten();

    let Some(repo) = startup::open_repository(cli.cd.as_deref()) else {
        return ExitCode::FAILURE;
    };
    cli.detect_paths(&repo);

    let saved = placement::load(APP_ID).unwrap_or_default();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(format!("gitk: {}", repo.display_name()))
        .with_app_id(APP_ID)
        .with_inner_size(placement::DEFAULT_SIZE)
        .with_min_inner_size(placement::MIN_SIZE);
    if let Some(icon) = ui::window_icon() {
        viewport = viewport.with_icon(icon);
    }
    // Under WSLg, gitk-rs draws the title bar: see `ui::title_bar`.
    let own_title_bar = ui::title_bar::wanted(|| {
        placement::stored::<settings::Prefs>(APP_ID, settings::Prefs::STORAGE_KEY)
            .is_none_or(|p| p.own_title_bar)
    });
    // Under WSLg, with a clear rim around it: see `ui::title_bar::RIM`.
    let rim = own_title_bar && ui::title_bar::available();
    if own_title_bar {
        viewport = viewport.with_decorations(false).with_transparent(rim);
    }
    #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
    let (viewport, desktop, placement) = place_on_x11(probe, &saved, viewport);
    #[cfg(not(all(unix, not(target_vendor = "apple"), not(target_os = "android"))))]
    let (desktop, placement) = (placement::Desktop::default(), None);
    // Without an X11 desktop to place the window on, eframe restores what
    // it can (the size on Wayland, also the position on Windows and macOS).
    let persist_window = placement.is_none();
    #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
    let size = placement.map(|p| p.size);
    let mut tracker = placement::Tracker::new(saved, desktop.monitors, placement.as_ref());
    if own_title_bar {
        tracker.set_undecorated();
    }
    tracker.rim = rim;
    #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
    {
        tracker.hide_on_close = backend::is_wslg() && backend::uses_x11();
    }

    let options = eframe::NativeOptions {
        viewport,
        persist_window,
        #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
        event_loop_builder: backend::event_loop_hook(),
        ..Default::default()
    };
    let app_creator: eframe::AppCreator<'_> = Box::new(move |cc| {
        // (The window shows after the first frame.)
        #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
        if rim {
            ui::title_bar::hide_wslg_shadow(cc);
        }
        Ok(Box::new(app::GitkApp::new(cc, repo, &cli, tracker)))
    });
    #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
    let result = match size {
        // Placed on an X11 desktop.
        Some(size) => placement::keep_size::run(APP_ID, options, size, app_creator),
        None => eframe::run_native(APP_ID, options, app_creator),
    };
    #[cfg(not(all(unix, not(target_vendor = "apple"), not(target_os = "android"))))]
    let result = eframe::run_native(APP_ID, options, app_creator);
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            startup::error(&e.to_string());
            ExitCode::FAILURE
        }
    }
}

/// Places the window on the X11 desktop of `probe`, if there is one, from
/// the `saved` state. Returns the `viewport` to open, the desktop and the
/// placement.
#[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
fn place_on_x11(
    probe: Option<placement::Probe>,
    saved: &placement::WindowState,
    mut viewport: egui::ViewportBuilder,
) -> (
    egui::ViewportBuilder,
    placement::Desktop,
    Option<placement::Placement>,
) {
    let Some(probe) = probe else {
        return (viewport, placement::Desktop::default(), None);
    };
    let desktop = probe.finish();
    let p = placement::place(saved, &desktop.monitors, desktop.origin);
    log::debug!("placing the window: {p:?}");
    // winit turns the size and the position into pixels with the scale it
    // guesses for the new window, and the window keeps that size where it
    // lands (see `placement::keep_size`). (A maximized window is maximized
    // once there: see `Tracker::maximize_now`.)
    let scale = desktop.scale.unwrap_or(p.scale);
    viewport = viewport.with_inner_size([p.size.0 as f32 / scale, p.size.1 as f32 / scale]);
    if let Some((x, y)) = p.pos {
        viewport = viewport.with_position([x as f32 / scale, y as f32 / scale]);
    }
    placement::forget_eframe_window(APP_ID);
    (viewport, desktop, Some(p))
}
