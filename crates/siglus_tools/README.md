# Siglus tools

Build all 13 commands with `cargo build --release -p siglus_tools --bins`.
Use `--bin <name>` to select an individual command.

| Commands | Cargo features |
| --- | --- |
| `siglus_script_compiler`, `siglus_gameexe_compiler`, `siglus_scene_linker` | None required |
| [`siglus_gameexe_ini`](guides/gameexe_ini.md), [`siglus_ss_decompiler`](guides/ss_decompiler.md), [`siglus_cfx_decompiler`](guides/cfx_decompiler.md), `siglus_g00_extract` | None required |
| `siglus_x_viewer` | `viewer` |
| `mesh_asset_tool`, `omv_decode`, `omv_probe`, `scene_trace`, `title_probe` | `runtime-tools` |

Both features are enabled by default. Use `--no-default-features` for a build
without a window system, GPU backend, audio backend or player runtime.

## Examples

Run these commands from the workspace root.

```sh
cargo run -p siglus_tools --no-default-features --bin siglus_script_compiler -- \
    compile crates/siglus_tools/tests/fixtures/manual_scenario.ss --encoding utf8 -o scene.dat
cargo run -p siglus_tools --no-default-features --bin siglus_g00_extract -- \
    --input image.g00 --output frames
cargo run -p siglus_tools --no-default-features --features viewer --bin siglus_x_viewer -- model.x
```

## Shared code

The compilers and linker use the library modules in this package and the
compression routines in `siglus_assets::lzss`. The G00 extractor calls
`siglus_scene_vm::assets::g00`. The viewer uses `siglus_scene_vm::xfile`
and keeps its [mesh conversion](src/bin/siglus_x_viewer/render.rs) local.
Runtime diagnostics use the public player APIs. Embedders only need the
libraries their application uses.
