//! Siglus BG stage: g00 decoding + Siglus-like resource lookup + wgpu rendering.
//!
//! Code comments are intentionally in English.

/// DirectX .x parsing and scene analysis.
pub mod xfile;

/// Whether a debug environment variable is set, read once per call site:
/// these checks sit on per-object and per-frame paths, where reading the
/// environment each time (a lock, a scan and an allocation) is measurable
/// on consoles.
#[cfg(feature = "runtime")]
macro_rules! env_is_set {
    ($name:literal) => {{
        static SET: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *SET.get_or_init(|| std::env::var_os($name).is_some())
    }};
}

#[cfg(feature = "runtime")]
pub mod app_path;
#[cfg(feature = "runtime")]
pub mod platform_time;

#[cfg(feature = "g00")]
pub mod assets;
#[cfg(feature = "runtime")]
pub mod audio;
#[cfg(feature = "runtime")]
pub mod emote;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
#[cfg(feature = "runtime")]
pub mod emote_key;
#[cfg(feature = "runtime")]
pub mod image_manager;
#[cfg(not(any(target_os = "horizon", target_os = "vita")))]
#[cfg(feature = "runtime")]
pub mod ime;
#[cfg(feature = "runtime")]
pub mod layer;
#[cfg(feature = "runtime")]
pub mod mesh3d;
#[cfg(feature = "runtime")]
pub mod movie;
#[cfg(feature = "runtime")]
pub mod original_save;
#[cfg(feature = "runtime")]
pub mod render_math;
#[cfg(feature = "runtime")]
pub(crate) mod render_plan;
#[cfg(feature = "runtime")]
pub mod resource;
#[cfg(feature = "runtime")]
pub mod runtime;
#[cfg(feature = "runtime")]
pub mod text_render;
#[cfg(feature = "runtime")]
pub mod text_layout;
#[cfg(target_arch = "wasm32")]
#[cfg(feature = "runtime")]
pub mod wasm_entry;
#[cfg(target_arch = "wasm32")]
#[cfg(feature = "runtime")]
pub mod wasm_vfs;

#[cfg(feature = "runtime")]
pub mod elm_code;

#[cfg(feature = "runtime")]
pub mod scene_stream;
#[cfg(feature = "runtime")]
pub mod vm;

// Re-export the format-first asset crate so higher layers (VM/app) can share
// parsers/decoders without wiring a second direct dependency.
#[cfg(feature = "runtime")]
pub use siglus_assets as formats;

#[cfg(test)]
#[cfg(feature = "runtime")]
extern crate self as siglus_scene_vm;
#[cfg(test)]
#[path = "../tests/support/scene_fixture.rs"]
#[cfg(feature = "runtime")]
mod scene_fixture;

#[cfg(not(any(target_os = "horizon", target_os = "vita")))]
#[cfg(feature = "runtime")]
pub mod render;
#[cfg(target_os = "horizon")]
#[path = "render/horizon/mod.rs"]
#[cfg(feature = "runtime")]
pub mod render;
#[cfg(target_os = "vita")]
#[path = "render/vita/mod.rs"]
#[cfg(feature = "runtime")]
pub mod render;

#[cfg(feature = "runtime")]
pub mod input;

#[cfg(target_os = "android")]
#[cfg(feature = "runtime")]
pub mod android_host;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
#[cfg(feature = "runtime")]
pub mod desktop_chihaya_bench;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
#[cfg(feature = "runtime")]
pub mod desktop_controller;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
#[cfg(feature = "runtime")]
pub mod desktop_messagebox;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
#[cfg(feature = "runtime")]
pub mod desktop_twitter;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
#[cfg(feature = "runtime")]
mod desktop_viewport;
#[cfg(feature = "runtime")]
pub mod host;
#[cfg(target_os = "ios")]
#[cfg(feature = "runtime")]
pub mod ios_host;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
#[cfg(feature = "runtime")]
pub mod pump_host;
#[cfg(target_os = "horizon")]
#[cfg(feature = "runtime")]
pub mod switch_host;

#[cfg(feature = "runtime")]
pub mod display_ffi;

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
#[cfg(feature = "runtime")]
pub mod desktop_config;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
#[cfg(feature = "runtime")]
pub mod desktop_icon;
