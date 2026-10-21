#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    let icon = eframe::egui::IconData {
        rgba: include_bytes!("../assets/icon.rgba").to_vec(),
        width: 256,
        height: 256,
    };

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([960.0, 620.0])
            .with_app_id("x-lite")
            .with_icon(icon),
        ..Default::default()
    };

    let result = eframe::run_native(
        "X-Lite",
        options,
        Box::new(|cc| Ok(Box::new(x_lite::app::App::new(cc)))),
    );

    if let Err(error) = result {
        log::error!("{error}");
    }
}
