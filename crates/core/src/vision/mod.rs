mod catalog;
mod inference;

pub use catalog::{
    delete_vision_model, download_vision_model, download_vision_pack, find_vision_model,
    inspect_vision_status, normalize_model_tier, normalize_subject_mode, required_model_ids,
    vision_models_dir, VisionModelKind, VisionModelSpec, VISION_MODELS,
};
pub use inference::{
    clear_vision_cache, decode_anime_head_yolo_letterbox, decode_anime_head_yolo_output,
    decode_yolox_output, decode_yunet_outputs, evict_idle_vision_models, infer_on_rgb_frame,
    nms_detections, preprocess_letterbox_nchw, preprocess_letterbox_nchw_into,
    preprocess_stretch_nchw, DetectionKind, VisionDetection, VisionSession,
};
#[cfg(feature = "vision-onnx")]
pub use inference::{load_onnx_plan, RunnablePlan};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn required_models_match_subject_mode_and_tiers() {
        assert_eq!(
            required_model_ids("auto", "light"),
            vec!["yunet_face", "yolox_nano", "anime_head_n"]
        );
        assert_eq!(
            required_model_ids("human_animal", "medium"),
            vec!["yunet_face", "yolox_s"]
        );
        assert_eq!(
            required_model_ids("anime_character", "heavy"),
            vec!["anime_head_m"]
        );
    }

    #[test]
    fn nms_keeps_highest_scoring_overlapping_box_and_distinct_kinds() {
        let dets = vec![
            VisionDetection {
                x1_norm: 0.1,
                y1_norm: 0.1,
                x2_norm: 0.4,
                y2_norm: 0.5,
                focus_x_norm: 0.25,
                focus_y_norm: 0.3,
                score: 0.65,
                class_id: 0,
                kind: DetectionKind::AnimeHead,
                mouth_x_norm: None,
                mouth_y_norm: None,
            },
            VisionDetection {
                x1_norm: 0.12,
                y1_norm: 0.11,
                x2_norm: 0.39,
                y2_norm: 0.49,
                focus_x_norm: 0.255,
                focus_y_norm: 0.3,
                score: 0.91,
                class_id: 0,
                kind: DetectionKind::AnimeHead,
                mouth_x_norm: None,
                mouth_y_norm: None,
            },
            VisionDetection {
                x1_norm: 0.12,
                y1_norm: 0.11,
                x2_norm: 0.39,
                y2_norm: 0.49,
                focus_x_norm: 0.255,
                focus_y_norm: 0.3,
                score: 0.78,
                class_id: 0,
                kind: DetectionKind::HumanFace,
                mouth_x_norm: Some(0.25),
                mouth_y_norm: Some(0.42),
            },
        ];
        let kept = nms_detections(dets, 0.45);
        assert_eq!(kept.len(), 2);
        assert!((kept[0].score - 0.91).abs() < 1e-4);
    }

    #[test]
    fn decode_anime_head_yolo_parses_channel_first_tensor() {
        // Shape [1, 5, 2]: two anchor columns.
        let data = vec![
            160.0, 500.0, // cx
            200.0, 300.0, // cy
            120.0, 100.0, // w
            120.0, 100.0, // h
            0.88, 0.12, // score
        ];
        let dets = decode_anime_head_yolo_output(&data, &[1, 5, 2], 640, 640, 0.3);
        assert_eq!(dets.len(), 1);
        assert!((dets[0].focus_x_norm - 0.25).abs() < 1e-3);
        assert!(matches!(dets[0].kind, DetectionKind::AnimeHead));
    }

    #[test]
    fn decode_yunet_outputs_maps_letterboxed_face_and_mouth_to_normalized_coords() {
        let iw = 640usize;
        let ih = 640usize;
        let g8 = (iw / 8) * (ih / 8); // 6400
        let g16 = (iw / 16) * (ih / 16); // 1600
        let g32 = (iw / 32) * (ih / 32); // 400

        let mut cls8 = vec![0.0_f32; g8];
        let mut obj8 = vec![0.0_f32; g8];
        let mut bbox8 = vec![0.0_f32; g8 * 4];
        let mut kps8 = vec![0.0_f32; g8 * 10];
        let cls16 = vec![0.0_f32; g16];
        let obj16 = vec![0.0_f32; g16];
        let bbox16 = vec![0.0_f32; g16 * 4];
        let kps16 = vec![0.0_f32; g16 * 10];
        let cls32 = vec![0.0_f32; g32];
        let obj32 = vec![0.0_f32; g32];
        let bbox32 = vec![0.0_f32; g32 * 4];
        let kps32 = vec![0.0_f32; g32 * 10];

        // Put a confident face at stride-8 cell (row=20, col=16) -> pixel center (128, 160)
        // inside a letterboxed 640x360 frame (scale = 1.0, norm_w = 640, norm_h = 360).
        let idx = 20 * 80 + 16;
        cls8[idx] = 0.90;
        obj8[idx] = 0.90;
        bbox8[idx * 4] = 0.0;
        bbox8[idx * 4 + 1] = 0.0;
        bbox8[idx * 4 + 2] = (64.0_f32 / 8.0).ln();
        bbox8[idx * 4 + 3] = (80.0_f32 / 8.0).ln();
        kps8[idx * 10 + 6] = -1.0;
        kps8[idx * 10 + 7] = 2.5;
        kps8[idx * 10 + 8] = 1.0;
        kps8[idx * 10 + 9] = 2.5;

        let s8_1 = [1, g8, 1];
        let s16_1 = [1, g16, 1];
        let s32_1 = [1, g32, 1];
        let s8_4 = [1, g8, 4];
        let s16_4 = [1, g16, 4];
        let s32_4 = [1, g32, 4];
        let s8_10 = [1, g8, 10];
        let s16_10 = [1, g16, 10];
        let s32_10 = [1, g32, 10];
        let blobs: Vec<(&[f32], &[usize])> = vec![
            (&cls8, &s8_1),
            (&cls16, &s16_1),
            (&cls32, &s32_1),
            (&obj8, &s8_1),
            (&obj16, &s16_1),
            (&obj32, &s32_1),
            (&bbox8, &s8_4),
            (&bbox16, &s16_4),
            (&bbox32, &s32_4),
            (&kps8, &s8_10),
            (&kps16, &s16_10),
            (&kps32, &s32_10),
        ];
        let dets = decode_yunet_outputs(&blobs, iw, ih, 1.0, 640, 360, 0.5);
        assert_eq!(dets.len(), 1);
        assert!((dets[0].focus_x_norm - 0.20).abs() < 1e-2);
        assert!((dets[0].mouth_x_norm.unwrap() - 0.20).abs() < 1e-2);
        assert!((dets[0].mouth_y_norm.unwrap() - (180.0 / 360.0)).abs() < 1e-2);
    }

    #[test]
    fn decode_yolox_prioritizes_animal_and_person_boxes() {
        // Shape [1, 3549, 85] for 416x416 strides 8, 16, 32 (2704 + 676 + 169).
        let anchors = 3549usize;
        let mut data = vec![0.0_f32; anchors * 85];
        // Put a cat (COCO class 15) near grid cell (gx=26, gy=15) at stride 8 (pixel x=208, y=120).
        let i = 15 * 52 + 26;
        data[i * 85 + 2] = (80.0_f32 / 8.0).ln();
        data[i * 85 + 3] = (80.0_f32 / 8.0).ln();
        data[i * 85 + 4] = 0.90;
        data[i * 85 + 5 + 15] = 0.92;

        let scale = 416.0_f32 / 640.0_f32;
        let dets = decode_yolox_output(&data, &[1, anchors, 85], (416, 416), (640, 360), scale, 0.35);
        assert_eq!(dets.len(), 1);
        assert!(matches!(dets[0].kind, DetectionKind::Animal));
        assert!((dets[0].focus_x_norm - 0.5).abs() < 0.03);
    }

    #[test]
    fn decode_anime_head_yolo_letterbox_unmaps_16x9_without_vertical_squash() {
        // 640x360 letterboxed top-left into 640x640 -> scale = 1.0, active region y in [0, 360].
        let data = vec![
            320.0, // cx -> 0.5 of 640
            180.0, // cy -> 0.5 of 360 (must NOT divide by 640!)
            64.0,  // w
            72.0,  // h
            0.91,  // score
        ];
        let dets = decode_anime_head_yolo_letterbox(&data, &[1, 5, 1], (640, 360), 1.0, 0.3);
        assert_eq!(dets.len(), 1);
        assert!((dets[0].focus_x_norm - 0.5).abs() < 1e-3);
        assert!((dets[0].focus_y_norm - 0.5).abs() < 1e-3);
    }
}
