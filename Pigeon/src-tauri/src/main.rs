// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(nonstandard_style)]

fn main() {
    // Work around WebKitGTK DMABUF / GPU accelerated-compositing bugs on Linux
    // (Wayland + Mesa/nouveau/NVIDIA and ARM SBC GPUs like Orange Pi 4 Pro) that
    // cause black-box tile artifacts and WebKitWebProcess UI freezes.
    // Video playback runs in an external native `mpv` process, so it still gets
    // full OS hardware video decoding unaffected by these WebKit env vars.
    #[cfg(target_os = "linux")]
    {
        if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
            std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
        }
        if std::env::var_os("WEBKIT_DISABLE_COMPOSITING_MODE").is_none() {
            std::env::set_var("WEBKIT_DISABLE_COMPOSITING_MODE", "1");
        }
    }

    mediaplayer_lib::run()
}
