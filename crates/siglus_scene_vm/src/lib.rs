//! Siglus BG stage: g00 decoding + Siglus-like resource lookup + wgpu rendering.
//!
//! Code comments are intentionally in English.

/// DirectX .x parsing and scene analysis.
pub mod xfile;

/// Whether a debug environment variable is set, read once per call site:
/// these checks sit on per-object and per-frame paths, where reading the
/// environment each time (a lock, a scan and an allocation) is measurable
/// on consoles.
#[cfg(feature = "engine")]
macro_rules! env_is_set {
    ($name:literal) => {{
        static SET: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *SET.get_or_init(|| std::env::var_os($name).is_some())
    }};
}

#[cfg(feature = "engine")]
pub mod app_path;
#[cfg(feature = "engine")]
pub mod platform_time;

#[cfg(feature = "g00")]
pub mod assets;
#[cfg(feature = "engine")]
pub mod audio;
/// Host resource provider types. No network protocol needs to be enabled.
#[cfg(feature = "host-storage")]
pub use game_network as storage;
#[cfg(feature = "engine")]
pub mod emote;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
#[cfg(feature = "engine")]
pub mod emote_key;
#[cfg(feature = "engine")]
pub mod image_manager;
#[cfg(not(any(target_os = "horizon", target_os = "vita")))]
#[cfg(feature = "desktop")]
pub mod ime;
#[cfg(feature = "engine")]
pub mod layer;
#[cfg(feature = "engine")]
pub mod mesh3d;
#[cfg(feature = "engine")]
pub mod movie;
#[cfg(feature = "engine")]
pub mod original_save;
#[cfg(feature = "engine")]
pub mod render_math;
#[cfg(feature = "engine")]
pub(crate) mod render_plan;
#[cfg(feature = "engine")]
pub mod resource;
#[cfg(feature = "engine")]
pub mod runtime;
#[cfg(feature = "engine")]
pub mod text_render;
#[cfg(feature = "engine")]
pub mod text_layout;
#[cfg(target_arch = "wasm32")]
#[cfg(feature = "desktop")]
pub mod wasm_entry;
#[cfg(target_arch = "wasm32")]
#[cfg(feature = "engine")]
pub mod wasm_vfs;

#[cfg(feature = "engine")]
pub mod elm_code;

#[cfg(feature = "engine")]
pub mod scene_stream;
#[cfg(feature = "engine")]
pub mod vm;

// Re-export the format-first asset crate so higher layers (VM/app) can share
// parsers/decoders without wiring a second direct dependency.
#[cfg(feature = "engine")]
pub use siglus_assets as formats;

#[cfg(test)]
#[cfg(feature = "engine")]
extern crate self as siglus_scene_vm;
#[cfg(test)]
#[path = "../tests/support/scene_fixture.rs"]
#[cfg(feature = "engine")]
mod scene_fixture;

#[cfg(not(any(target_os = "horizon", target_os = "vita")))]
#[cfg(feature = "engine")]
pub mod render;
#[cfg(target_os = "horizon")]
#[path = "render/horizon/mod.rs"]
#[cfg(feature = "engine")]
pub mod render;
#[cfg(target_os = "vita")]
#[path = "render/vita/mod.rs"]
#[cfg(feature = "engine")]
pub mod render;

#[cfg(feature = "engine")]
pub mod input;

#[cfg(target_os = "android")]
#[cfg(feature = "ffi")]
pub mod android_host;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
#[cfg(feature = "desktop")]
pub mod desktop_chihaya_bench;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
#[cfg(feature = "desktop")]
pub mod desktop_controller;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
#[cfg(feature = "desktop")]
pub mod desktop_messagebox;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
#[cfg(feature = "desktop")]
pub mod desktop_twitter;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
#[cfg(feature = "desktop")]
mod desktop_viewport;
#[cfg(feature = "engine")]
pub mod host;
#[cfg(target_os = "ios")]
#[cfg(feature = "ffi")]
pub mod ios_host;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
#[cfg(all(feature = "desktop", feature = "ffi"))]
pub mod pump_host;
#[cfg(target_os = "horizon")]
#[cfg(feature = "engine")]
pub mod switch_host;

#[cfg(feature = "ffi")]
pub mod display_ffi;

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
#[cfg(feature = "desktop")]
pub mod desktop_config;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
#[cfg(feature = "desktop")]
pub mod desktop_icon;
