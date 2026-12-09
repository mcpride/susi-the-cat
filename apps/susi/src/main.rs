//! Susi the CAT – computer-assisted translation GUI tool (inspired by Sisulizer).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod app;
mod app_icon;
mod bottom;
mod chat_ui;
mod data_ui;
mod deepl_ui;
mod dialogs;
mod dock;
mod export_ui;
mod grid;
mod help;
mod icons;
mod import_ui;
mod list;
mod mascot;
mod pairing;
mod panels;
mod selection;
mod shots;
#[cfg(test)]
mod tests;
mod theme;
mod watch;
mod window;
mod workflow_ui;

use std::path::PathBuf;

/// Renderer settings: the defaults of eframe, except that DirectX 12 compiles the shaders with FXC
/// (`d3dcompiler_47.dll`, part of Windows). By default wgpu would load the first `dxcompiler.dll`
/// on the PATH, whatever program installed it (e.g. KeePassXC). On the software renderer WARP
/// (virtual machines, remote desktops without GPU), the debug shaders that this DXC compiles for
/// debug builds crash `d3d10warp.dll` (cf. wgpu issue #8368). The environment variable
/// `WGPU_DX12_COMPILER` (`fxc`, `dxc`, `staticdxc`) still chooses another compiler.
fn wgpu_options() -> eframe::egui_wgpu::WgpuConfiguration {
    use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup, wgpu::Dx12Compiler};
    let mut options = WgpuConfiguration::default();
    if let WgpuSetup::CreateNew(setup) = &mut options.wgpu_setup {
        setup.instance_descriptor.backend_options.dx12.shader_compiler = Dx12Compiler::Fxc.with_env();
    }
    options
}

fn main() -> eframe::Result {
    let project = std::env::args_os().nth(1).map(PathBuf::from);
    let state_file = window::state_file();
    // Without a saved geometry the default size may not fit the monitor.
    let first_start = !state_file.exists();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Susi the CAT")
            .with_inner_size(window::DEFAULT_SIZE)
            .with_min_inner_size(window::MIN_SIZE)
            .with_icon(app_icon::window_icon()),
        persistence_path: Some(state_file),
        wgpu_options: wgpu_options(),
        ..Default::default()
    };
    eframe::run_native(
        "Susi the CAT",
        options,
        Box::new(move |cc| {
            let mut app = app::SusiApp::new(&cc.egui_ctx, project);
            app.fit_window = first_start;
            if let Some(storage) = cc.storage {
                app.dock = dock::load(storage);
            }
            Ok(Box::new(app))
        }),
    )
}
