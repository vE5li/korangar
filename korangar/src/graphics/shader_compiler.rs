use std::borrow::Cow;
use std::io::Cursor;

use hashbrown::HashMap;
use sevenz_rust2::{Archive, BlockDecoder, Password};
use wgpu::{Device, ShaderModule, ShaderModuleDescriptor, ShaderRuntimeChecks, ShaderSource};

static ARCHIVE_DATA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/shaders_compiled/shaders.7z"));

#[derive(Copy, Clone)]
struct FileEntry {
    file_crc: u64,
    file_size: u64,
    block_index: usize,
}

pub struct ShaderCompiler {
    device: Device,
    files: HashMap<String, FileEntry>,
    archive: Archive,
    password: Password,
}

impl ShaderCompiler {
    pub fn new(device: Device) -> Self {
        let password = Password::empty();
        let archive = Archive::read(&mut Cursor::new(ARCHIVE_DATA), &password).expect("failed to read archive");
        let mut files = HashMap::with_capacity(archive.files.len());
        for (entry, file_block_index) in
            archive
                .files
                .iter()
                .zip(archive.stream_map.file_block_index.iter())
                .filter_map(|(entry, file_block_index)| {
                    if !entry.is_directory
                        && !entry.is_anti_item
                        && let Some(file_block_index) = *file_block_index
                    {
                        Some((entry, file_block_index))
                    } else {
                        None
                    }
                })
        {
            files.insert(entry.name.clone(), FileEntry {
                file_crc: entry.crc,
                file_size: entry.size,
                block_index: file_block_index,
            });
        }

        Self {
            device,
            files,
            archive,
            password,
        }
    }

    fn load_shader_data(&self, folder: &str, name: &str) -> Vec<u32> {
        let path = format!("{folder}/{name}.spv");

        let file_entry = *self
            .files
            .get(&path)
            .unwrap_or_else(|| panic!("failed to get shader module for {folder}/{name}"));

        let mut cursor = Cursor::new(ARCHIVE_DATA);

        let block_decoder = BlockDecoder::new(1, file_entry.block_index, &self.archive, &self.password, &mut cursor);

        let mut aligned_data = vec![0u32; (file_entry.file_size / 4) as usize];
        let copy_target = bytemuck::cast_slice_mut(&mut aligned_data);

        let mut found = false;

        block_decoder
            .for_each_entries(&mut |entry, reader| {
                if file_entry.file_crc == entry.crc && file_entry.file_size == entry.size {
                    let _ = reader.read_exact(copy_target);
                    found = true;
                }
                Ok(false)
            })
            .expect("could not decompress shader module");

        assert!(found, "failed to read shader data for {folder}/{name}");

        aligned_data
    }

    pub fn create_shader_module(&self, folder: &str, name: &str) -> ShaderModule {
        let aligned_data = self.load_shader_data(folder, name);

        self.device.create_shader_module(ShaderModuleDescriptor {
            label: Some(&format!("{folder}/{name}")),
            source: ShaderSource::SpirV(Cow::Owned(aligned_data)),
        })
    }

    /// Creates a shader module without wgpu's injected runtime bounds checks.
    ///
    /// This is a workaround for a Naga bug that produces invalid Metal code for
    /// texture loads inside loops: <https://github.com/gfx-rs/wgpu/issues/9510>. Only use this for shaders that
    /// are guaranteed to stay within the bounds of their resources. The
    /// workaround can be removed once Korangar targets a wgpu/naga version
    /// that contains the fix.
    pub fn create_shader_module_unchecked(&self, folder: &str, name: &str) -> ShaderModule {
        let aligned_data = self.load_shader_data(folder, name);

        let mut runtime_checks = ShaderRuntimeChecks::checked();
        runtime_checks.bounds_checks = false;

        // SAFETY: The caller guarantees that the shader does not access resources out
        // of bounds.
        unsafe {
            self.device.create_shader_module_trusted(
                ShaderModuleDescriptor {
                    label: Some(&format!("{folder}/{name}")),
                    source: ShaderSource::SpirV(Cow::Owned(aligned_data)),
                },
                runtime_checks,
            )
        }
    }
}
