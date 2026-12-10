//! `inkdeck`, the settings app.

use std::path::PathBuf;

use anyhow::{Result, anyhow};
use clap::Parser;
use eframe::egui::ViewportBuilder;
use inkdeck_core::device::DeviceDescription;
use inkdeck_gui::app::App;
use inkdeck_gui::backend::{Backend, socket_or_default};

#[derive(Parser)]
#[command(
    name = "inkdeck",
    version,
    about = "Settings for the Inkdeck tablet driver"
)]
struct Args {
    /// Use this socket instead of $XDG_RUNTIME_DIR/inkdeck.sock.
    #[arg(long, value_name = "FILE")]
    socket: Option<PathBuf>,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_app_id("io.github.inkdeck")
            .with_inner_size([1080.0, 720.0])
            .with_min_inner_size([860.0, 520.0]),
        renderer: eframe::Renderer::Glow,
        event_loop_builder: Some(Box::new(prefer_xwayland)),
        ..Default::default()
    };
    let start = move |context: &eframe::CreationContext<'_>| {
        let ctx = context.egui_ctx.clone();
        let wake = move || ctx.request_repaint();
        let backend = Backend::start(socket_or_default(args.socket), wake);
        let app = App::new(&context.egui_ctx, backend, DeviceDescription::hs611());
        Ok(Box::new(app) as Box<dyn eframe::App>)
    };
    eframe::run_native("Inkdeck", options, Box::new(start))
        .map_err(|error| anyhow!("cannot open the window: {error}"))
}

/// winit has no Wayland tablet support, and KDE 6.3+ no longer turns pen
/// input into pointer events for such apps, so on native Wayland the pen
/// could not click in this window. XWayland does that translation, so use
/// it when an X display exists. `INKDECK_WAYLAND=1` keeps native Wayland.
fn prefer_xwayland(builder: &mut eframe::EventLoopBuilder<eframe::UserEvent>) {
    use winit::platform::x11::EventLoopBuilderExtX11;
    if std::env::var_os("DISPLAY").is_some() && std::env::var_os("INKDECK_WAYLAND").is_none() {
        builder.with_x11();
    }
}
