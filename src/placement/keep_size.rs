//! Keeps winit from resizing the window when its scale factor changes.
//!
//! On X11, winit gives the window the scale factor of the monitor that most
//! of it is on, and resizes it to match. With monitors of different scales
//! that goes wrong. winit scales the size that came with the move, even if
//! the last resize it asked for is still to come, so the window grows or
//! shrinks at random, down to a few pixels. And a window across two monitors
//! may change monitors by being resized, which resizes it again, for ever.
//!
//! So the window keeps its size in pixels, and only what it shows is scaled.

use std::cell::Cell;

use eframe::UserEvent;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{DeviceEvent, DeviceId, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::WindowId;

/// Passes winit's events on to `app`, which has a single window, and answers
/// the changes of scale factor.
struct KeepSize<A> {
    app: A,
    /// The window's inner size, in pixels.
    size: PhysicalSize<u32>,
}

/// Runs eframe's application as [`eframe::run_native`] does, except that
/// changes of scale factor do not resize the window, which opens with the
/// inner size `size` (in pixels).
pub fn run(
    app_name: &str,
    mut options: eframe::NativeOptions,
    size: (i32, i32),
    app_creator: eframe::AppCreator<'_>,
) -> eframe::Result {
    let mut builder = EventLoop::with_user_event();
    if let Some(hook) = options.event_loop_builder.take() {
        hook(&mut builder);
    }
    let event_loop = builder.build()?;
    // eframe only logs why the window could not be opened.
    let opened = Cell::new(false);
    let app_creator: eframe::AppCreator<'_> = Box::new(|cc| {
        opened.set(true);
        app_creator(cc)
    });
    let mut app = KeepSize {
        app: eframe::create_native(app_name, options, app_creator, &event_loop),
        size: PhysicalSize::new(size.0.unsigned_abs(), size.1.unsigned_abs()),
    };
    event_loop.run_app(&mut app)?;
    if opened.get() {
        Ok(())
    } else {
        Err(eframe::Error::AppCreation(
            "the window could not be opened".into(),
        ))
    }
}

impl<A: ApplicationHandler<UserEvent>> ApplicationHandler<UserEvent> for KeepSize<A> {
    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        mut event: WindowEvent,
    ) {
        match &mut event {
            WindowEvent::Resized(size) => self.size = *size,
            WindowEvent::ScaleFactorChanged {
                scale_factor,
                inner_size_writer,
            } => {
                log::debug!("scale factor {scale_factor}: keeping {:?}", self.size);
                if let Err(e) = inner_size_writer.request_inner_size(self.size) {
                    log::warn!("cannot keep the window's size: {e}");
                }
            }
            _ => {}
        }
        self.app.window_event(event_loop, window_id, event);
    }

    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        self.app.new_events(event_loop, cause);
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.app.resumed(event_loop);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        self.app.user_event(event_loop, event);
    }

    fn device_event(&mut self, event_loop: &ActiveEventLoop, id: DeviceId, event: DeviceEvent) {
        self.app.device_event(event_loop, id, event);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.app.about_to_wait(event_loop);
    }

    fn suspended(&mut self, event_loop: &ActiveEventLoop) {
        self.app.suspended(event_loop);
    }

    fn exiting(&mut self, event_loop: &ActiveEventLoop) {
        self.app.exiting(event_loop);
    }

    fn memory_warning(&mut self, event_loop: &ActiveEventLoop) {
        self.app.memory_warning(event_loop);
    }
}
