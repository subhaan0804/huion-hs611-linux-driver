//! Lists the monitors over Wayland.
//!
//! `xdg-output` gives positions and sizes in logical pixels. `wl_output` alone does not, and
//! its whole-number scale is wrong for fractional scaling.

use anyhow::{Context, Result};
use inkdeck_core::geometry::Rect;
use inkdeck_ipc::OutputInfo;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_output::{self, WlOutput};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, delegate_noop};
use wayland_protocols::xdg::xdg_output::zv1::client::zxdg_output_manager_v1::ZxdgOutputManagerV1;
use wayland_protocols::xdg::xdg_output::zv1::client::zxdg_output_v1::{self, ZxdgOutputV1};

use crate::link::{Message, Sender};

/// Version 4 of `wl_output` added the name.
const OUTPUT_VERSION: u32 = 4;

struct Monitor {
    global: u32,
    output: WlOutput,
    xdg: ZxdgOutputV1,
    name: Option<String>,
    position: (i32, i32),
    size: (i32, i32),
}

struct Watch {
    manager: ZxdgOutputManagerV1,
    monitors: Vec<Monitor>,
    changed: bool,
}

/// Reports the monitors, and then every change to them, until the compositor goes away.
pub fn watch(sender: &Sender) -> Result<()> {
    let connection = Connection::connect_to_env().context("there is no Wayland session")?;
    let (globals, mut queue) = registry_queue_init::<Watch>(&connection)?;
    let handle = queue.handle();
    let manager = globals
        .bind(&handle, 2..=3, ())
        .context("the compositor does not support xdg-output")?;
    let mut watch = Watch {
        manager,
        monitors: Vec::new(),
        changed: false,
    };
    let outputs = globals.contents().clone_list();
    for global in outputs
        .iter()
        .filter(|g| g.interface == WlOutput::interface().name)
    {
        watch.add(globals.registry(), global.name, global.version, &handle);
    }
    // The compositor sends the details in reply to the requests made so far.
    queue.roundtrip(&mut watch)?;
    let mut sent = None;
    loop {
        if std::mem::take(&mut watch.changed) {
            let outputs = watch.outputs();
            if sent.as_ref() != Some(&outputs) {
                sender.send(Message::Outputs(outputs.clone()));
                sent = Some(outputs);
            }
        }
        queue.blocking_dispatch(&mut watch)?;
    }
}

impl Watch {
    fn add(&mut self, registry: &WlRegistry, name: u32, version: u32, handle: &QueueHandle<Self>) {
        if version < OUTPUT_VERSION {
            return;
        }
        let output: WlOutput = registry.bind(name, OUTPUT_VERSION, handle, ());
        let xdg = self.manager.get_xdg_output(&output, handle, ());
        self.monitors.push(Monitor {
            global: name,
            output,
            xdg,
            name: None,
            position: (0, 0),
            size: (0, 0),
        });
    }

    /// The monitors whose details are complete.
    fn outputs(&self) -> Vec<OutputInfo> {
        let complete = self
            .monitors
            .iter()
            .filter(|m| m.size.0 > 0 && m.size.1 > 0);
        complete
            .filter_map(|monitor| {
                let ((x, y), (w, h)) = (monitor.position, monitor.size);
                let rect = Rect::new(x.into(), y.into(), w.into(), h.into());
                Some(OutputInfo {
                    name: monitor.name.clone()?,
                    rect,
                })
            })
            .collect()
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Watch {
    fn event(
        watch: &mut Self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        handle: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } if interface == WlOutput::interface().name => {
                watch.add(registry, name, version, handle);
            }
            wl_registry::Event::GlobalRemove { name } => {
                for monitor in watch.monitors.extract_if(.., |m| m.global == name) {
                    monitor.xdg.destroy();
                    monitor.output.release();
                    watch.changed = true;
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<WlOutput, ()> for Watch {
    fn event(
        watch: &mut Self,
        output: &WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(monitor) = watch.monitors.iter_mut().find(|m| m.output == *output) else {
            return;
        };
        match event {
            wl_output::Event::Name { name } => monitor.name = Some(name),
            // This also ends a group of xdg-output changes.
            wl_output::Event::Done => watch.changed = true,
            _ => {}
        }
    }
}

impl Dispatch<ZxdgOutputV1, ()> for Watch {
    fn event(
        watch: &mut Self,
        xdg: &ZxdgOutputV1,
        event: zxdg_output_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(monitor) = watch.monitors.iter_mut().find(|m| m.xdg == *xdg) else {
            return;
        };
        match event {
            zxdg_output_v1::Event::LogicalPosition { x, y } => monitor.position = (x, y),
            zxdg_output_v1::Event::LogicalSize { width, height } => {
                monitor.size = (width, height);
            }
            // Before version 3, this ends a group of changes.
            zxdg_output_v1::Event::Done => watch.changed = true,
            _ => {}
        }
    }
}

delegate_noop!(Watch: ignore ZxdgOutputManagerV1);
