//! Real managed-camera admission and calibrated image failures in the desktop log child.
use super::*;
use motion_core::{Content, ExpressionEvaluator, Layer, Project, Track};
use motion_model::depth::*;
use motion_render::{AuthoredSceneError, ViewCamera};
use std::path::Path;

fn calibration() -> SavedDepthCalibration {
    let resource = DepthResource::new(
        DepthDescriptor {
            size: [2, 1],
            source: DepthSource {
                asset: 7,
                revision: 1,
                pts: DepthTime {
                    ticks: 0,
                    timescale: 1,
                },
            },
            geometry: DepthGeometry {
                source_size: [2, 1],
                crop: [0, 0, 2, 1],
                quarter_turns: 0,
                mirror_x: false,
            },
            model: DepthModel {
                id: "plane".into(),
                revision: "1".into(),
                sha256: [1; 32],
                processing: "rgb".into(),
            },
            measure: DepthMeasure::Relative {
                near: NearDirection::Increasing,
            },
            scale: 1.,
            offset: 0.,
            valid_range: None,
        },
        vec![0., 1.],
        None,
        None,
    )
    .unwrap();
    SavedDepthCalibration::new(
        &resource,
        PreparedDepthInput {
            rgb_size: [2, 1],
            rgb_sha256: [2; 32],
        },
        [
            DepthAnchor {
                value: 0.,
                camera_z_meters: 12.,
            },
            DepthAnchor {
                value: 1.,
                camera_z_meters: 8.,
            },
        ],
        CalibrationCurve::CameraZ,
        CalibrationExtrapolation::Reject,
        10.,
    )
    .unwrap()
}

pub(super) fn check_consumers(mut p: Project, root: &Path, runtime: &Path) {
    p.assets.push(motion_core::Asset {
        id: 7,
        path: "assets/plane.png".into(),
        width: 2,
        height: 1,
    });
    p.layers[0].content = Content::Image { asset: 7 };
    p.layers[0].three_d = true;
    // An algebra-only calibration does not request a displaced surface.
    p.layers[0].depth_calibration = Some(calibration());
    let mut lens = Layer::camera(2, "aperture", 64, 64);
    lens.visible = false;
    let Content::Camera { camera } = &mut lens.content else {
        unreachable!()
    };
    camera.depth_of_field = Some(motion_model::DepthOfField {
        focus_distance: Track::constant(100.),
        aperture_diameter: Track::constant(10.),
        max_radius_pixels: 8.,
    });
    p.layers.push(lens);
    p.validate().unwrap();
    let mut sampler =
        prep::prepare_native_authored_project(&p, root, runtime, &Observation::new(8802))
            .unwrap()
            .unwrap()
            .authored;
    let frame = sampler.sample(&p, 1., &ExpressionEvaluator).unwrap();
    assert!(!frame.scene().has_calibrated_depth());
    assert!(matches!(
        frame.fork_view(ViewCamera::Camera(2)),
        Err(AuthoredSceneError::Admission {
            phase: "view",
            object: Some(2),
            ..
        })
    ));
    assert!(matches!(
        frame.fork_views(&[ViewCamera::Composition, ViewCamera::Camera(2)]),
        Err(AuthoredSceneError::Admission {
            phase: "view",
            object: Some(2),
            ..
        })
    ));
    let plane = &frame.scene().layers[0];
    let reference = DepthReference {
        camera: frame.scene().native_camera(),
        world: plane.model,
        size: plane.size,
    };
    let mut active = p.clone();
    active.layers[1].visible = true;
    assert!(matches!(
        sampler.sample(&active, 2., &ExpressionEvaluator),
        Err(AuthoredSceneError::Admission {
            phase: "sample",
            object: Some(2),
            ..
        })
    ));
    let mut placed = p.clone();
    placed.layers[0].depth_calibration = Some(calibration().with_reference(reference).unwrap());
    placed.validate().unwrap();
    assert!(matches!(
        sampler.sample(&placed, 3., &ExpressionEvaluator),
        Err(AuthoredSceneError::Admission {
            phase: "admission",
            object: Some(1),
            ..
        })
    ));
    assert_eq!(sampler.current().unwrap().frame(), 1.);
    let before = serde_json::to_value(&placed).unwrap();
    let observation = Observation::new(8803);
    let error = prep::prepare_native_authored_project(&placed, root, runtime, &observation)
        .err()
        .unwrap();
    let prep::Error::Provider { source, .. } = error else {
        panic!("{error:?}")
    };
    assert!(
        matches!(*source, motion_host::Error::Render(motion_render::RenderError::AuthoredScene(
        AuthoredSceneError::Admission { phase: "admission", object: Some(1), reason }
    )) if reason.contains("calibrated depth"))
    );
    assert!(!observation.running());
    assert_eq!(serde_json::to_value(&placed).unwrap(), before);
    // Switching off 3D makes the saved depth placement inactive again.
    placed.layers[0].three_d = false;
    let flat = sampler.sample(&placed, 4., &ExpressionEvaluator).unwrap();
    assert_eq!(flat.frame(), 4.);
    assert!(!flat.scene().has_calibrated_depth());
}

pub(super) fn check_channels(file: &str, stderr: &str, stdout: &str) {
    let start = "request=8803 operation=prepare_project_colors phase=start";
    let cause = "authored color phase=admission object=Some(1): calibrated depth surfaces";
    let valid = |file: &str, stderr: &str, stdout: &str| {
        let errors: Vec<_> = file
            .lines()
            .filter(|l| l.contains("ERROR") && l.contains("request=8803"))
            .collect();
        errors.len() == 1
            && errors[0].contains(cause)
            && errors[0].contains("elapsed_ms=")
            && file
                .find(start)
                .zip(file.find(errors[0]))
                .is_some_and(|(a, b)| a < b)
            && stderr
                .lines()
                .filter(|l| l.contains("request=8803") && l.contains(cause))
                .count()
                == 1
            && !stderr.contains(start)
            && !stdout.contains(cause)
            && !stdout.contains("request=8803")
    };
    assert!(valid(file, stderr, stdout), "{file}\n{stderr}\n{stdout}");
    assert!(!valid(&file.replace(cause, "other"), stderr, stdout));
    assert!(!valid(file, &stderr.replace(cause, "other"), stdout));
    assert!(!valid(file, stderr, stderr));
}
