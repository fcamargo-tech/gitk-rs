//! gitk-rs: a Rust rewrite of gitk, the git repository browser, with an
//! egui user interface.

mod app;
#[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
mod backend;
mod cli;
#[cfg(unix)]
mod detach;
mod details;
mod find;
mod git;
mod graph;
mod placement;
mod settings;
mod split;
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
            print!("{}", cli::USAGE);
            return ExitCode::SUCCESS;
        }
        Ok(cli::Action::Version) => {
            println!("gitk-rs {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("gitk-rs: {e}\n\n{}", cli::USAGE);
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
    #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
    backend::prefer_software_gl();
    // Where the window goes. Under WSLg this asks Windows, which takes a
    // while, so it starts first.
    #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
    let probe = backend::uses_x11()
        .then(|| placement::Probe::start(backend::is_wslg()))
        .flatten();

    let cwd = match std::env::current_dir() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("gitk-rs: cannot determine the current directory: {e}");
            return ExitCode::FAILURE;
        }
    };
    let repo = match git::Repo::discover(&cwd) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("gitk-rs: cannot find a git repository: {e}");
            return ExitCode::FAILURE;
        }
    };
    cli.detect_paths(&repo);

    let saved = placement::load(APP_ID).unwrap_or_default();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(format!("gitk: {}", repo.display_name()))
        .with_app_id(APP_ID)
        .with_inner_size(placement::DEFAULT_SIZE)
        .with_min_inner_size([500.0, 400.0]);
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
    // Without an X11 desktop to place the window on, eframe restores what
    // it can (the size on Wayland, also the position on Windows and macOS).
    let mut persist_window = true;
    let mut desktop = placement::Desktop::default();
    let mut placement = None;
    #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
    if let Some(probe) = probe {
        desktop = probe.finish();
        let p = placement::place(&saved, &desktop.monitors, desktop.origin);
        log::debug!("placing the window: {p:?}");
        // winit turns the size into pixels with the scale of the monitor
        // the window lands on, but the position with the scale it guesses
        // for the new window. (A maximized window is maximized once there:
        // see `Tracker::maximize_now`.)
        viewport = viewport.with_inner_size([p.size.0 as f32 / p.scale, p.size.1 as f32 / p.scale]);
        if let Some((x, y)) = p.pos {
            let scale = desktop.scale.unwrap_or(p.scale);
            viewport = viewport.with_position([x as f32 / scale, y as f32 / scale]);
        }
        placement = Some(p);
        persist_window = false;
        placement::forget_eframe_window(APP_ID);
    }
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
    let result = eframe::run_native(
        APP_ID,
        options,
        Box::new(move |cc| {
            // (The window shows after the first frame.)
            #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
            if rim {
                ui::title_bar::hide_wslg_shadow(cc);
            }
            Ok(Box::new(app::GitkApp::new(cc, repo, &cli, tracker)))
        }),
    );
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("gitk-rs: {e}");
            ExitCode::FAILURE
        }
    }
}
