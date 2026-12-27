//! Run one frame into a host texture. Use a writable test copy for local saves.
use siglus_scene_vm::{
    host::{SiglusHost, SiglusHostConfig},
    render::Renderer,
};

fn main() -> anyhow::Result<()> {
    let game = std::env::args_os()
        .nth(1)
        .ok_or_else(|| anyhow::anyhow!("expected game directory"))?;
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&Default::default()))?;
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default()))?;
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("host output"),
        size: wgpu::Extent3d {
            width: 320,
            height: 180,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    let renderer = Renderer::for_host(
        &instance, &adapter, &device, &queue, &view, format, 320, 180,
    )?;
    let mut host =
        SiglusHost::new_with_renderer_sync(SiglusHostConfig::new(game.into()), renderer)?;
    host.mouse_move(20.0, 40.0);
    host.step(16)?;
    let mut pcm = [[0.0; 2]; 768];
    host.render_host_pcm(&mut pcm)?;
    println!(
        "Game size {:?}, {} stereo frames",
        host.logical_size(),
        pcm.len()
    );
    host.try_save_before_exit()?;
    Ok(())
}
