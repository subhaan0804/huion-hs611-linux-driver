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
