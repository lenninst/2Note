//! Entrada de Android. En escritorio esta biblioteca queda vacía y la app es el binario de `main.rs`.
#![cfg(target_os = "android")]
#![allow(dead_code)]

include!("main.rs");

use winit::platform::android::activity::AndroidApp;

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    if let Some(dir) = app.internal_data_path() {
        let _ = DATA_DIR.set(dir.join("twonote"));
    }
    setup_system_bars(&app);
    let _ = ANDROID_APP.set(app.clone());
    let options = eframe::NativeOptions { android_app: Some(app), ..Default::default() };
    if let Err(e) = run(options) {
        eprintln!("twonote: {e}");
    }
}
