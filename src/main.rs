//! gitk-rs: a Rust rewrite of gitk, the git repository browser, with an
//! egui user interface.

mod app;
#[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
mod backend;
mod cli;
mod details;
mod find;
mod git;
mod graph;
mod settings;
mod store;
mod ui;
mod view;

use std::process::ExitCode;

use eframe::egui;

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
    #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
    backend::prefer_software_gl();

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

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(format!("gitk: {}", repo.display_name()))
            .with_app_id("gitk-rs")
            .with_inner_size([1200.0, 850.0])
            .with_min_inner_size([500.0, 400.0]),
        persist_window: true,
        #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
        event_loop_builder: backend::event_loop_hook(),
        ..Default::default()
    };
    let result = eframe::run_native(
        "gitk-rs",
        options,
        Box::new(move |cc| Ok(Box::new(app::GitkApp::new(cc, repo, &cli)))),
    );
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("gitk-rs: {e}");
            ExitCode::FAILURE
        }
    }
}
