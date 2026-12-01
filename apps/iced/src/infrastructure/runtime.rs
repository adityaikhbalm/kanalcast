use super::core_adapters::{
    CoreClipRenderer, CoreProjectImporter, CoreSeoAnalyzer, CoreTelemetryRepository,
    RfdFileDialogAdapter,
};
use super::ffmpeg_decoder::FfmpegFrameDecoder;
use crate::application::RuntimePorts;

/// Concrete production bundle wired once at Composition Root (`main.rs`).
#[derive(Default)]
pub struct ProductionPorts {
    telemetry: CoreTelemetryRepository,
    importer: CoreProjectImporter,
    renderer: CoreClipRenderer,
    seo: CoreSeoAnalyzer,
    decoder: FfmpegFrameDecoder,
    dialog: RfdFileDialogAdapter,
}

impl RuntimePorts for ProductionPorts {
    type Telemetry = CoreTelemetryRepository;
    type Importer = CoreProjectImporter;
    type Renderer = CoreClipRenderer;
    type Seo = CoreSeoAnalyzer;
    type Decoder = FfmpegFrameDecoder;
    type Dialog = RfdFileDialogAdapter;

    fn telemetry(&self) -> &Self::Telemetry {
        &self.telemetry
    }

    fn importer(&self) -> &Self::Importer {
        &self.importer
    }

    fn renderer(&self) -> &Self::Renderer {
        &self.renderer
    }

    fn seo(&self) -> &Self::Seo {
        &self.seo
    }

    fn decoder(&self) -> &Self::Decoder {
        &self.decoder
    }

    fn dialog(&self) -> &Self::Dialog {
        &self.dialog
    }
}
