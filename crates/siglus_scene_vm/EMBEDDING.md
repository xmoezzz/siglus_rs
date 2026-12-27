# Embedding Siglus

```toml
[dependencies]
siglus_scene_vm = { git = "https://github.com/xmoezzz/siglus_rs", default-features = false, features = ["embedded"] }
```

Keep default features disabled on every dependency path to this crate.
Standalone launchers enable `ffi` for the C API. Cargo unifies features
across dependencies, so enabling `ffi` anywhere in the same build also
exports those symbols in the host. The Rust WMV and WMA decoders work
without `ffi`. To build the standalone decoder C API, run
`cargo build -p wmv-decoder --lib --features ffi`.

Commit the host's `Cargo.lock`. Run `cargo update -p siglus_scene_vm` to
advance this dependency and rerun the [host tests](tests/embedded.rs).
For a multi-engine workspace, keep distinct Git sources for repositories
that contain packages with the same name and version. A local Git URL
also works for testing committed changes.

The [example](examples/embedded.rs) drives `SiglusHost` without a window,
input devices or an audio device. The standalone binary keeps its own
event loop and platform backends through the default `runtime` feature.

1. Create a persistent, single-sample render attachment on a wgpu 30.0.1
   device. Pass the instance, adapter, device, queue, view, format and
   dimensions to `Renderer::for_host`. Use a non-sRGB format for native
   byte-space blending. Include `TEXTURE_BINDING` to sample the result.
2. Pass the renderer to `SiglusHost::new_with_renderer_sync` for local
   files. For host files use `storage::Directory::from_provider` with a
   `storage::RemoteStorage` implementation and call `new_with_resources`
   with a separate local save directory. The provider handles metadata,
   directory listing and random access. No SMB or NFS client is required.
3. Use `install_host_font(bytes, face_index)` for a supplied face and
   `install_host_ui` for native UI requests. Forward input through the
   host methods for keys, mouse, controller, text and IME.
4. Call `step(delta_ms)` on the session owner thread. The external
   renderer submits its game passes to the supplied queue. The caller
   can then composite the retained texture and present. Use
   `renderer_mut().set_host_target` to replace the view with another
   of the same format. The game can skip drawing on an unchanged frame.
5. Call `render_host_pcm` with a mutable slice of stereo f32 pairs at
   48 kHz on the owner thread. Forward the result to the audio queue.
   Pause by stopping both calls. Exclude paused time from the next delta.
   Offscreen sessions use host audio even when Cargo enables desktop features.
6. A true result from `step` requests exit. Call `try_save_before_exit`
   while the files are still available, then drop the host.

The local example can write native saves. Run it with a writable test copy.

```sh
cargo run --locked -p siglus_scene_vm --no-default-features --features embedded --example embedded -- /path/to/game-copy
```
