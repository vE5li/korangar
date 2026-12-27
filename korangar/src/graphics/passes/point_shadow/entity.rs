use std::num::NonZeroU32;

use bumpalo::Bump;
use bytemuck::{Pod, Zeroable};
use hashbrown::HashMap;
use wgpu::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingResource, BindingType,
    BlendComponent, BlendFactor, BlendOperation, BlendState, ColorTargetState, ColorWrites, CompareFunction, DepthBiasState,
    DepthStencilState, Device, FragmentState, MultisampleState, PipelineCompilationOptions, PipelineLayout, PipelineLayoutDescriptor,
    PrimitiveState, RenderPass, RenderPipeline, RenderPipelineDescriptor, ShaderModule, ShaderStages, StencilState, TextureSampleType,
    TextureView, TextureViewDimension, VertexState,
};

use crate::graphics::passes::{
    BindGroupCount, ColorAttachmentCount, DepthAttachmentCount, Drawer, PointShadowEntityBatchData, PointShadowRenderPassContext,
    RenderPassContext,
};
use crate::graphics::shader_compiler::ShaderCompiler;
use crate::graphics::*;

const DRAWER_NAME: &str = "point shadow entity";
const INITIAL_INSTRUCTION_SIZE: usize = 256;

#[derive(Copy, Clone, Pod, Zeroable)]
#[repr(C)]
struct InstanceData {
    world: [[f32; 4]; 4],
    frame_part_transform: [[f32; 4]; 4],
    texture_position: [f32; 2],
    texture_size: [f32; 2],
    frame_size: [f32; 2],
    extra_depth_offset: f32,
    depth_offset: f32,
    curvature: f32,
    mirror: u32,
    texture_index: i32,
    alpha: f32,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum EntityPassMode {
    Opaque,
    Transparent,
}

pub(crate) struct PointShadowEntityDrawer {
    bindless_support: bool,
    solid_pixel_texture: Arc<Texture>,
    instance_data_buffer: Buffer<InstanceData>,
    bind_group_layout: BindGroupLayout,
    bind_group: BindGroup,
    opaque_pipeline: RenderPipeline,
    transparent_pipeline: RenderPipeline,
    instance_data: Vec<InstanceData>,
    bump: Bump,
    lookup: HashMap<u64, i32>,
}

impl Drawer<{ BindGroupCount::Two }, { ColorAttachmentCount::One }, { DepthAttachmentCount::One }> for PointShadowEntityDrawer {
    type Context = PointShadowRenderPassContext;
    type DrawData<'data> = &'data PointShadowEntityBatchData<'data>;

    fn new(
        capabilities: &Capabilities,
        device: &Device,
        _queue: &Queue,
        shader_compiler: &ShaderCompiler,
        global_context: &GlobalContext,
        render_pass_context: &Self::Context,
    ) -> Self {
        let shader_module = match capabilities.bindless_support() {
            BindlessSupport::Full => shader_compiler.create_shader_module("point_shadow", "entity_bindless"),
            _ => shader_compiler.create_shader_module("point_shadow", "entity"),
        };

        let instance_data_buffer = Buffer::with_capacity(
            device,
            format!("{DRAWER_NAME} instance data"),
            BufferUsages::COPY_DST | BufferUsages::STORAGE,
            (size_of::<InstanceData>() * INITIAL_INSTRUCTION_SIZE) as _,
        );

        let bind_group_layout = if capabilities.bindless_support() == BindlessSupport::Full {
            device.create_bind_group_layout(&BindGroupLayoutDescriptor {
                label: Some(DRAWER_NAME),
                entries: &[
                    BindGroupLayoutEntry {
                        binding: 0,
                        visibility: ShaderStages::VERTEX_FRAGMENT,
                        ty: BindingType::Buffer {
                            ty: BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: NonZeroU64::new(size_of::<InstanceData>() as _),
                        },
                        count: None,
                    },
                    BindGroupLayoutEntry {
                        binding: 1,
                        visibility: ShaderStages::FRAGMENT,
                        ty: BindingType::Texture {
                            sample_type: TextureSampleType::Float { filterable: true },
                            view_dimension: TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: NonZeroU32::new(capabilities.get_max_texture_binding_array_count()),
                    },
                ],
            })
        } else {
            device.create_bind_group_layout(&BindGroupLayoutDescriptor {
                label: Some(DRAWER_NAME),
                entries: &[BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::VERTEX_FRAGMENT,
                    ty: BindingType::Buffer {
                        ty: BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: NonZeroU64::new(size_of::<InstanceData>() as _),
                    },
                    count: None,
                }],
            })
        };

        let bind_group = if capabilities.bindless_support() == BindlessSupport::Full {
            Self::create_bind_group_bindless(device, &bind_group_layout, &instance_data_buffer, &[global_context
                .solid_pixel_texture
                .get_texture_view()])
        } else {
            Self::create_bind_group(device, &bind_group_layout, &instance_data_buffer)
        };

        let pass_bind_group_layouts = Self::Context::bind_group_layout(device);

        let bind_group_layouts: &[Option<&BindGroupLayout>] = if capabilities.bindless_support() == BindlessSupport::Full {
            &[
                Some(pass_bind_group_layouts[0]),
                Some(pass_bind_group_layouts[1]),
                Some(&bind_group_layout),
            ]
        } else {
            &[
                Some(pass_bind_group_layouts[0]),
                Some(pass_bind_group_layouts[1]),
                Some(&bind_group_layout),
                Some(Texture::bind_group_layout(device)),
            ]
        };

        let pipeline_layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some(DRAWER_NAME),
            bind_group_layouts,
            immediate_size: 0,
        });

        let opaque_pipeline = Self::create_pipeline(
            device,
            render_pass_context,
            &shader_module,
            &pipeline_layout,
            EntityPassMode::Opaque,
        );
        let transparent_pipeline = Self::create_pipeline(
            device,
            render_pass_context,
            &shader_module,
            &pipeline_layout,
            EntityPassMode::Transparent,
        );

        Self {
            bindless_support: capabilities.bindless_support() == BindlessSupport::Full,
            solid_pixel_texture: global_context.solid_pixel_texture.clone(),
            instance_data_buffer,
            bind_group_layout,
            bind_group,
            opaque_pipeline,
            transparent_pipeline,
            instance_data: Vec::default(),
            bump: Bump::default(),
            lookup: HashMap::default(),
        }
    }

    fn draw(&mut self, pass: &mut RenderPass<'_>, draw_data: Self::DrawData<'_>) {
        let shadow_caster_index = draw_data.pass_data.shadow_caster_index;
        let face_index = draw_data.pass_data.face_index;
        let batch = &draw_data.caster[shadow_caster_index];

        if batch.entity_count[face_index] == 0 {
            return;
        }

        let start = batch.entity_offset[face_index];
        let end = start + batch.entity_count[face_index];

        // Instructions of each face are sorted so that opaque entities come first,
        // which ensures that transparent entities are occluded by them.
        let opaque_end = start + draw_data.instructions[start..end].partition_point(|instruction| instruction.color.alpha == 1.0);

        pass.set_bind_group(2, &self.bind_group, &[]);

        self.draw_range(pass, draw_data.instructions, start..opaque_end, EntityPassMode::Opaque);
        self.draw_range(pass, draw_data.instructions, opaque_end..end, EntityPassMode::Transparent);
    }
}

impl Prepare for PointShadowEntityDrawer {
    fn prepare(&mut self, device: &Device, instructions: &RenderInstruction<KorangarGraphicsBackend>) {
        let draw_count = instructions.point_shadow_entities.len();

        if draw_count == 0 {
            return;
        }

        self.instance_data.clear();

        if self.bindless_support {
            self.bump.reset();
            self.lookup.clear();

            let mut texture_views = Vec::with_capacity_in(draw_count, &self.bump);

            for instruction in instructions.point_shadow_entities.iter() {
                let mut texture_index = texture_views.len() as i32;
                let id = instruction.texture.get_id();
                let potential_index = self.lookup.get(&id);

                if let Some(potential_index) = potential_index {
                    texture_index = *potential_index;
                } else {
                    self.lookup.insert(id, texture_index);
                    texture_views.push(instruction.texture.get_texture_view());
                }

                self.instance_data.push(InstanceData {
                    world: instruction.world.into(),
                    frame_part_transform: instruction.frame_part_transform.into(),
                    texture_position: instruction.texture_position.into(),
                    texture_size: instruction.texture_size.into(),
                    frame_size: instruction.frame_size.into(),
                    extra_depth_offset: instruction.extra_depth_offset,
                    depth_offset: instruction.depth_offset,
                    curvature: instruction.curvature,
                    mirror: instruction.mirror as u32,
                    alpha: instruction.color.alpha,
                    texture_index,
                });
            }

            if texture_views.is_empty() {
                texture_views.push(self.solid_pixel_texture.get_texture_view());
            }

            self.instance_data_buffer.reserve(device, self.instance_data.len());
            self.bind_group = Self::create_bind_group_bindless(device, &self.bind_group_layout, &self.instance_data_buffer, &texture_views)
        } else {
            for instruction in instructions.point_shadow_entities.iter() {
                self.instance_data.push(InstanceData {
                    world: instruction.world.into(),
                    frame_part_transform: instruction.frame_part_transform.into(),
                    texture_position: instruction.texture_position.into(),
                    texture_size: instruction.texture_size.into(),
                    frame_size: instruction.frame_size.into(),
                    extra_depth_offset: instruction.extra_depth_offset,
                    depth_offset: instruction.depth_offset,
                    curvature: instruction.curvature,
                    mirror: instruction.mirror as u32,
                    alpha: instruction.color.alpha,
                    texture_index: 0,
                });
            }

            self.instance_data_buffer.reserve(device, self.instance_data.len());
            self.bind_group = Self::create_bind_group(device, &self.bind_group_layout, &self.instance_data_buffer)
        }
    }

    fn upload(&mut self, device: &Device, staging_belt: &mut StagingBelt, command_encoder: &mut CommandEncoder) {
        self.instance_data_buffer
            .write(device, staging_belt, command_encoder, &self.instance_data);
    }
}

impl PointShadowEntityDrawer {
    fn create_pipeline(
        device: &Device,
        render_pass_context: &PointShadowRenderPassContext,
        shader_module: &ShaderModule,
        pipeline_layout: &PipelineLayout,
        pass_mode: EntityPassMode,
    ) -> RenderPipeline {
        let (label, entry_point, depth_write_enabled) = match pass_mode {
            EntityPassMode::Opaque => (format!("{DRAWER_NAME} opaque"), "fs_main_opaque", true),
            EntityPassMode::Transparent => (format!("{DRAWER_NAME} transparent"), "fs_main_transparent", false),
        };

        let (blend, write_mask) = match pass_mode {
            // Opaque entities are fully handled by the depth, so they don't touch the
            // translucence (red). They only mark that they are the closest occluder (green).
            // Since opaque entities are drawn after all other opaque geometry, the mark
            // survives exactly where an entity passed the depth test last.
            EntityPassMode::Opaque => (None, ColorWrites::GREEN),
            // Multiplies the translucence of all transparent entities along the ray.
            EntityPassMode::Transparent => (
                Some(BlendState {
                    color: BlendComponent {
                        src_factor: BlendFactor::Zero,
                        dst_factor: BlendFactor::Src,
                        operation: BlendOperation::Add,
                    },
                    alpha: BlendComponent {
                        src_factor: BlendFactor::Zero,
                        dst_factor: BlendFactor::SrcAlpha,
                        operation: BlendOperation::Add,
                    },
                }),
                ColorWrites::RED,
            ),
        };

        device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some(&label),
            layout: Some(pipeline_layout),
            vertex: VertexState {
                module: shader_module,
                entry_point: Some("vs_main"),
                compilation_options: PipelineCompilationOptions::default(),
                buffers: &[],
            },
            fragment: Some(FragmentState {
                module: shader_module,
                entry_point: Some(entry_point),
                compilation_options: PipelineCompilationOptions::default(),
                targets: &[Some(ColorTargetState {
                    format: render_pass_context.color_attachment_formats()[0],
                    blend,
                    write_mask,
                })],
            }),
            primitive: PrimitiveState::default(),
            multisample: MultisampleState::default(),
            depth_stencil: Some(DepthStencilState {
                format: render_pass_context.depth_attachment_output_format()[0],
                depth_write_enabled: Some(depth_write_enabled),
                depth_compare: Some(CompareFunction::Greater),
                stencil: StencilState::default(),
                bias: DepthBiasState::default(),
            }),
            cache: None,
            multiview_mask: None,
        })
    }

    fn draw_range(
        &self,
        pass: &mut RenderPass<'_>,
        instructions: &[EntityInstruction],
        range: std::ops::Range<usize>,
        pass_mode: EntityPassMode,
    ) {
        if range.is_empty() {
            return;
        }

        let pipeline = match pass_mode {
            EntityPassMode::Opaque => &self.opaque_pipeline,
            EntityPassMode::Transparent => &self.transparent_pipeline,
        };

        pass.set_pipeline(pipeline);

        if self.bindless_support {
            pass.draw(0..6, range.start as u32..range.end as u32);
        } else {
            let mut current_texture_id = self.solid_pixel_texture.get_id();
            pass.set_bind_group(3, self.solid_pixel_texture.get_bind_group(), &[]);

            for (index, instruction) in instructions[range.clone()].iter().enumerate() {
                if instruction.texture.get_id() != current_texture_id {
                    current_texture_id = instruction.texture.get_id();
                    pass.set_bind_group(3, instruction.texture.get_bind_group(), &[]);
                }
                let index = (range.start + index) as u32;

                pass.draw(0..6, index..index + 1);
            }
        }
    }

    fn create_bind_group_bindless(
        device: &Device,
        bind_group_layout: &BindGroupLayout,
        instance_data_buffer: &Buffer<InstanceData>,
        texture_views: &[&TextureView],
    ) -> BindGroup {
        device.create_bind_group(&BindGroupDescriptor {
            label: Some(DRAWER_NAME),
            layout: bind_group_layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: instance_data_buffer.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureViewArray(texture_views),
                },
            ],
        })
    }

    fn create_bind_group(device: &Device, bind_group_layout: &BindGroupLayout, instance_data_buffer: &Buffer<InstanceData>) -> BindGroup {
        device.create_bind_group(&BindGroupDescriptor {
            label: Some(DRAWER_NAME),
            layout: bind_group_layout,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: instance_data_buffer.as_entire_binding(),
            }],
        })
    }
}
