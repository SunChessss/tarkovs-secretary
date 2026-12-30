#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use secretary::app::{App, Launch};
use std::path::PathBuf;

fn fail(text: &str) {
    rfd::MessageDialog::new().set_title("Tarkov's Secretary").set_level(rfd::MessageLevel::Error).set_description(text).show();
}

/// Keep a lock file open for the lifetime of the process so a second copy does not start.
fn single_instance() -> Option<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("TarkovsSecretary");
    std::fs::create_dir_all(&dir).ok();
    std::fs::OpenOptions::new().write(true).create(true).truncate(false).share_mode(0).open(dir.join("running.lock")).ok()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let launch = Launch {
        shot: value("--shot").map(PathBuf::from),
        page: value("--page"),
        task: value("--task"),
        map: value("--map"),
        layer: value("--layer").and_then(|v| v.parse().ok()),
        find: value("--find"),
        demo: args.iter().any(|a| a == "--demo"),
    };
    let after_update = args.iter().any(|a| a == "--after-update");
    let _lock = if launch.shot.is_none() {
        secretary::profile::migrate_old_store();
        // After an update the previous copy may still be closing: give it a few seconds.
        let mut lock = single_instance();
        for _ in 0..40 {
            if lock.is_some() || !after_update {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(150));
            lock = single_instance();
        }
        match lock {
            Some(lock) => Some(lock),
            None => return fail("Tarkov's Secretary уже запущен. Найдите его окно на панели задач."),
        }
    } else {
        None
    };
    let Some(home) = secretary::data::find_home() else {
        return fail("Рядом с программой должна быть папка assets с данными. Распакуйте приложение целиком.");
    };
    if let (true, Ok(exe)) = (launch.shot.is_none(), std::env::current_exe()) {
        if exe.parent() == Some(home.as_path()) {
            secretary::update::cleanup(&exe);
            if secretary::update::apply_pending(&home, &exe) == Some(true) {
                // The program file was replaced: hand over to the new one.
                drop(_lock);
                std::process::Command::new(&exe).arg("--after-update").spawn().ok();
                return;
            }
        }
    }
    let mut viewport = egui::ViewportBuilder::default().with_title("Tarkov's Secretary").with_inner_size([1480.0, 950.0]).with_min_inner_size([900.0, 600.0]);
    if let Ok(icon) = image::load_from_memory(include_bytes!("../res/icon.ico")) {
        let rgba = icon.to_rgba8();
        viewport = viewport.with_icon(egui::IconData { width: rgba.width(), height: rgba.height(), rgba: rgba.into_raw() });
    }
    if launch.shot.is_none() {
        viewport = viewport.with_maximized(true);
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    let result = eframe::run_native(
        "Tarkov's Secretary",
        options,
        Box::new(move |cc| match App::new(cc, home, launch) {
            Ok(app) => Ok(Box::new(app) as Box<dyn eframe::App>),
            Err(e) => {
                fail(&format!("Не удалось загрузить данные: {e}"));
                Err(e.into())
            }
        }),
    );
    if let Err(e) = result {
        fail(&format!("Не удалось открыть окно: {e}"));
    }
}
