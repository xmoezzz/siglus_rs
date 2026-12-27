#![cfg(feature = "embedded")]
#[path = "support/scene_fixture.rs"]
mod scene_fixture;
use scene_fixture::{Code, gameexe, scene_chunk, scene_pack};
use siglus_scene_vm::{
    host::{SiglusHost, SiglusHostConfig},
    render::Renderer,
};
use std::{
    fs,
    path::PathBuf,
    sync::Arc,
    sync::atomic::{AtomicU64, Ordering},
};

use siglus_scene_vm::storage::{
    self, Directory, Metadata, RemoteStorage, service::AssetReader, vfs::VfsProvider,
};

struct Memory(Vec<u8>);
impl AssetReader for Memory {
    fn len(&self) -> storage::Result<u64> {
        Ok(self.0.len() as u64)
    }
    fn read_at(&self, offset: u64, out: &mut [u8]) -> storage::Result<usize> {
        let src = self.0.get(offset as usize..).unwrap_or_default();
        let n = src.len().min(out.len());
        out[..n].copy_from_slice(&src[..n]);
        Ok(n)
    }
}

struct Files(PathBuf);
impl VfsProvider for Files {
    fn kind(&self) -> &'static str {
        "host"
    }
    fn read(&self, path: &str) -> storage::Result<Vec<u8>> {
        fs::read(self.0.join(path)).map_err(|_| storage::Error::NotFound)
    }
    fn open(&self, path: &str) -> storage::Result<Arc<dyn AssetReader>> {
        Ok(Arc::new(Memory(self.read(path)?)))
    }
    fn exists(&self, path: &str) -> bool {
        self.0.join(path).exists()
    }
    fn list_dir(&self, path: &str) -> storage::Result<Vec<String>> {
        Ok(fs::read_dir(self.0.join(path))
            .map_err(|_| storage::Error::NotFound)?
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect())
    }
}
impl RemoteStorage for Files {
    fn origin(&self) -> &str {
        "host"
    }
    fn metadata(&self, path: &str) -> storage::Result<Metadata> {
        let m = fs::metadata(self.0.join(path)).map_err(|_| storage::Error::NotFound)?;
        Ok(Metadata {
            directory: m.is_dir(),
            len: m.len(),
        })
    }
}

struct Project {
    base: PathBuf,
}

impl Project {
    fn new(start: Vec<u8>) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let base = std::env::temp_dir().join(format!(
            "siglus-public-host-exit-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let project = Self { base };
        fs::create_dir_all(project.game()).unwrap();
        let menu = Code::default().line(7).eof();
        fs::write(
            project.game().join("Scene.pck"),
            scene_pack(&[
                ("start", scene_chunk(&start, &[])),
                ("menu", scene_chunk(&menu, &[])),
            ]),
        )
        .unwrap();
        fs::write(project.game().join("Gameexe.dat"), gameexe(1280, "menu")).unwrap();
        project
    }

    fn game(&self) -> PathBuf {
        self.base.join("game")
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

#[test]
fn sessions_share_a_gpu_and_keep_separate_mixers() -> anyhow::Result<()> {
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
    let first = Project::new(Code::default().line(1).eof());
    let other = Project::new(Code::default().line(2).eof());
    let create = |project: &Project, view: &wgpu::TextureView| {
        let renderer =
            Renderer::for_host(&instance, &adapter, &device, &queue, view, format, 320, 180)?;
        let files = Directory::from_provider(Arc::new(Files(project.game())))?;
        SiglusHost::new_with_resources(
            SiglusHostConfig::new(project.game()),
            renderer,
            files,
            &project.base.join("user"),
        )
    };
    let mut a = create(&first, &view)?;
    let other_texture = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: texture.size(),
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: texture.usage(),
        view_formats: &[],
    });
    let mut b = create(&other, &other_texture.create_view(&Default::default()))?;
    a.mouse_move(40.0, 24.0);
    a.step(16)?;
    let mut pcm = [[1.0; 2]; 768];
    a.render_host_pcm(&mut pcm)?;
    assert!(pcm.iter().all(|p| *p == [0.0; 2]));
    let sound = kira::sound::static_sound::StaticSoundData {
        sample_rate: 48_000,
        frames: vec![
            kira::Frame {
                left: 0.5,
                right: -0.25
            };
            1024
        ]
        .into(),
        settings: Default::default(),
        slice: None,
    };
    let _playing = a
        .vm_mut()
        .ctx
        .audio
        .play_static(siglus_scene_vm::audio::TrackKind::Se, sound)?;
    a.render_host_pcm(&mut pcm)?;
    assert!(pcm.iter().any(|p| p[0] > 0.0 && p[1] < 0.0));
    b.render_host_pcm(&mut pcm)?;
    assert!(pcm.iter().all(|p| *p == [0.0; 2]));
    a.vm_mut().ctx.globals.syscom.total_play_time = 9876;
    a.try_save_before_exit()?;
    assert!(!first.game().join("savedata").exists());
    let save_dir = first.base.join("user");
    assert!(save_dir.join("global.sav").is_file());
    drop(a);
    let mut reopened = create(&first, &view)?;
    assert_eq!(reopened.vm_mut().ctx.globals.syscom.total_play_time, 9876);
    b.step(16)?;
    b.render_host_pcm(&mut pcm)?;
    b.try_save_before_exit()?;
    Ok(())
}
