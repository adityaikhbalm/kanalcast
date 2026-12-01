use super::core_adapters::{
    CoreClipRenderer, CoreProjectImporter, CoreSeoAnalyzer, CoreTelemetryRepository,
    RfdFileDialogAdapter,
};
use super::ffmpeg_decoder::FfmpegFrameDecoder;
use crate::application::RuntimePorts;
use kanalcast_core::application::{CoreServices, LocalCorePorts};
use kanalcast_core::config::db_path;
use kanalcast_core::db::Database;
use std::sync::Arc;

/// Concrete production bundle wired once at Composition Root (`main.rs`), sharing one SQLite-backed
/// `CoreServices<LocalCorePorts>` instance across adapters.
pub struct ProductionPorts {
    telemetry: CoreTelemetryRepository,
    importer: CoreProjectImporter,
    renderer: CoreClipRenderer,
    seo: CoreSeoAnalyzer,
    decoder: FfmpegFrameDecoder,
    dialog: RfdFileDialogAdapter,
}

impl Default for ProductionPorts {
    fn default() -> Self {
        let services = db_path()
            .ok()
            .and_then(|p| Database::open(&p).ok())
            .map(|db| Arc::new(CoreServices::new(LocalCorePorts::new(Arc::new(db)))));

        Self {
            telemetry: CoreTelemetryRepository::new(services.clone()),
            importer: CoreProjectImporter::new(services.clone()),
            renderer: CoreClipRenderer::new(services),
            seo: CoreSeoAnalyzer,
            decoder: FfmpegFrameDecoder::new(),
            dialog: RfdFileDialogAdapter,
        }
    }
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
