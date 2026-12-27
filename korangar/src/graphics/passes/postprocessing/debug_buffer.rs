use wgpu::util::StagingBelt;
use crate::korangar_graphics::KorangarGraphicsBackend;
use wgpu::{
    BindGroup, BlendState, ColorTargetState, ColorWrites, CommandEncoder, Device, FragmentState, MultisampleState,
    PipelineCompilationOptions, PipelineLayoutDescriptor, PrimitiveState, Queue, RenderPass, RenderPipeline, RenderPipelineDescriptor,
    VertexState,
};

use crate::graphics::passes::{
    BindGroupCount, ColorAttachmentCount, DepthAttachmentCount, Drawer, PostProcessingRenderPassContext, RenderPassContext,
};
use crate::graphics::settings::RenderOptions;
use crate::graphics::shader_compiler::ShaderCompiler;
use crate::graphics::{Capabilities, GlobalContext, Prepare, RenderInstruction};

const DRAWER_NAME: &str = "debug buffer";

pub(crate) struct DebugBufferDrawData<'a> {
    pub(crate) render_options: &'a RenderOptions,
    pub(crate) debug_bind_group: &'a BindGroup,
}

pub(crate) struct DebugBufferDrawer {
    pipeline: RenderPipeline,
}

impl Drawer<{ BindGroupCount::One }, { ColorAttachmentCount::One }, { DepthAttachmentCount::None }> for DebugBufferDrawer {
    type Context = PostProcessingRenderPassContext;
    type DrawData<'data> = DebugBufferDrawData<'data>;

    fn new(
        _capabilities: &Capabilities,
        device: &Device,
        _queue: &Queue,
        shader_compiler: &ShaderCompiler,
        global_context: &GlobalContext,
        render_pass_context: &Self::Context,
    ) -> Self {
        let shader_module = match global_context.msaa.multisampling_activated() {
            false => shader_compiler.create_shader_module("postprocessing", "debug_buffer"),
            true => shader_compiler.create_shader_module("postprocessing", "debug_buffer_msaa"),
        };

        let bind_group_layouts = Self::Context::bind_group_layout(device);

        let pipeline_layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some(DRAWER_NAME),
            bind_group_layouts: &[
                Some(bind_group_layouts[0]),
                Some(GlobalContext::debug_bind_group_layout(device, global_context.msaa)),
            ],
            immediate_size: 0,
        });

        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some(DRAWER_NAME),
            layout: Some(&pipeline_layout),
            vertex: VertexState {
                module: &shader_module,
                entry_point: Some("vs_main"),
                compilation_options: PipelineCompilationOptions::default(),
                buffers: &[],
            },
            fragment: Some(FragmentState {
                module: &shader_module,
                entry_point: Some("fs_main"),
                compilation_options: PipelineCompilationOptions::default(),
                targets: &[Some(ColorTargetState {
                    format: render_pass_context.color_attachment_formats()[0],
                    blend: Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: ColorWrites::default(),
                })],
            }),
            primitive: PrimitiveState::default(),
            multisample: MultisampleState::default(),
            depth_stencil: None,
            cache: None,
            multiview_mask: None,
        });

        Self { pipeline }
    }

    fn draw(&mut self, pass: &mut RenderPass<'_>, draw_data: Self::DrawData<'_>) {
        if !draw_data.render_options.show_buffers() {
            return;
        }

        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(1, draw_data.debug_bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}

impl Prepare for DebugBufferDrawer {
    fn prepare(&mut self, _device: &Device, _instructions: &RenderInstruction<KorangarGraphicsBackend>) {
        /* Nothing to do */
    }

    fn upload(&mut self, _device: &Device, _staging_belt: &mut StagingBelt, _command_encoder: &mut CommandEncoder) {
        /* Nothing to do */
    }
}
