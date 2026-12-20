//! Authoring defaults share the compiler's typed fallback contract. Coordinate,
//! image and distance-field sources stay explicit; this is not an implicit cast.
use crate::*;
use std::collections::BTreeMap;

pub fn authoring_input_defaults(operation: &NodeOp) -> BTreeMap<String, InputValue> {
    let numeric = |ty, value| match ty {
        ValueType::Vec2 => InputValue::Vec2([value; 2]),
        ValueType::Vec3 => InputValue::Vec3([value; 3]),
        ValueType::Color => InputValue::Color([value, value, value, 1.]),
        ValueType::Bool => InputValue::Bool(value != 0.),
        ValueType::DistancePixels => InputValue::DistancePixels(value),
        _ => InputValue::Float(value),
    };
    let mut values = BTreeMap::new();
    let mut add = |port: &str, value| {
        values.insert(port.into(), value);
    };
    match operation {
        NodeOp::UvWarp { .. } => {
            add("strength", InputValue::Float(1.));
            add("vector", InputValue::Vec2([32.,0.]));
            add("map", InputValue::Color([0.5,0.5,0.,1.]));
            add("amount", InputValue::Float(48.));
            add("size", InputValue::Float(128.));
            add("offset", InputValue::Vec2([0.,0.]));
            add("seed", InputValue::Float(0.));
            add("center", InputValue::Vec2([0.5,0.5]));
            add("radius", InputValue::Float(300.));
            add("angle", InputValue::Float(180.));
        }
        NodeOp::UvMapping => {
            add("translation", InputValue::Vec2([0.; 2]));
            add("rotation", InputValue::Float(0.));
            add("scale", InputValue::Vec2([1.; 2]));
            add("pivot", InputValue::Vec2([0.5; 2]));
        }
        NodeOp::Blend { .. } => {
            add("backdrop", InputValue::Color([0.1, 0.3, 0.8, 1.]));
            add("source", InputValue::Color([0.95, 0.45, 0.15, 1.]));
            add("factor", InputValue::Float(1.));
        }
        NodeOp::Noise { .. } => {
            add("offset", InputValue::Vec2([0.; 2]));
            add("scale", InputValue::Float(8.));
            add("seed", InputValue::Float(0.));
        }
        NodeOp::Gradient { mode } => {
            add("start", InputValue::Vec2(if *mode == GradientMode::Linear {
                [0., 0.5]
            } else {
                [0.5, 0.5]
            }));
            add("end", InputValue::Vec2([1., 0.5]));
            add("falloff", InputValue::Float(1.));
            add("a", InputValue::Color([0., 0., 0., 1.]));
            add("b", InputValue::Color([1.; 4]));
        }
        NodeOp::Math {
            operation,
            value_type,
        } => {
            use MathOp::*;
            let typed = |v| numeric(*value_type, v);
            match operation {
                Abs | Sin | Cos | Sqrt | Floor | Fract | Length | Normalize => {
                    add("value", typed(0.))
                }
                Clamp => {
                    add("value", typed(0.));
                    add("min", typed(0.));
                    add("max", typed(1.));
                }
                Lerp => {
                    add("a", typed(0.));
                    add("b", typed(1.));
                    add("factor", InputValue::Float(0.5));
                }
                Smoothstep => {
                    add("edge0", typed(0.));
                    add("edge1", typed(1.));
                    add("value", typed(0.5));
                }
                _ => {
                    let identity = if matches!(operation, Multiply | Divide | Modulo) {
                        1.
                    } else {
                        0.
                    };
                    add("a", typed(identity));
                    add("b", typed(identity));
                }
            }
        }
        NodeOp::Splat { .. } => add("value", InputValue::Float(0.)),
        NodeOp::CombineVec2 | NodeOp::CombineVec3 => {
            add("x", InputValue::Float(0.));
            add("y", InputValue::Float(0.));
            if matches!(operation, NodeOp::CombineVec3) {
                add("z", InputValue::Float(0.));
            }
        }
        NodeOp::CombineColor => {
            for port in ["r", "g", "b"] {
                add(port, InputValue::Float(0.));
            }
            add("a", InputValue::Float(1.));
        }
        NodeOp::Select { value_type } if *value_type != ValueType::Image => {
            add("condition", InputValue::Bool(false));
            add("true_value", numeric(*value_type, 1.));
            add("false_value", numeric(*value_type, 0.));
        }
        NodeOp::ColorMath {
            operation: ColorOp::Mix,
        } => add("factor", InputValue::Float(0.5)),
        NodeOp::Transform2D => {
            add("translation", InputValue::Vec2([0., 0.]));
            add("pivot", InputValue::Vec2([0., 0.]));
            add("scale", InputValue::Vec2([1., 1.]));
            add("rotation", InputValue::Float(0.));
        }
        NodeOp::Atan2 => {
            add("y", InputValue::Float(0.));
            add("x", InputValue::Float(1.));
        }
        NodeOp::Text { .. } | NodeOp::GlyphAt { .. } => {
            add("center", InputValue::Vec2([0., 0.]));
            add("size", InputValue::Float(64.));
            if matches!(operation, NodeOp::GlyphAt { .. }) {
                add("index", InputValue::Float(0.));
            }
        }
        NodeOp::SdfGlow => {
            add("radius", InputValue::Float(12.));
            add("intensity", InputValue::Float(1.));
        }
        NodeOp::ColorRamp { .. } => {
            add("factor", InputValue::Float(0.5));
            add("color_a", InputValue::Color([0.95, 0.04, 0.12, 1.]));
            add("color_b", InputValue::Color([0.05, 0.95, 0.36, 1.]));
            add("color_c", InputValue::Color([0.1, 0.32, 1., 1.]));
            add("color_d", InputValue::Color([1., 1., 1., 1.]));
            add("stop_b", InputValue::Float(0.33333334));
            add("stop_c", InputValue::Float(0.6666667));
        }
        NodeOp::Transform3D => {
            add("translation", InputValue::Vec3([0., 0., 0.]));
            add("pivot", InputValue::Vec3([0., 0., 0.]));
            add("scale", InputValue::Vec3([1., 1., 1.]));
            add("rotation", InputValue::Vec3([0., 0., 0.]));
        }
        NodeOp::Project3D => {
            add("camera", InputValue::Vec3([0., 0., -1000.]));
            add("target", InputValue::Vec3([0., 0., 0.]));
            add("up", InputValue::Vec3([0., -1., 0.]));
            add("zoom", InputValue::Float(1000.));
            add("center", InputValue::Vec2([0., 0.]));
        }
        NodeOp::Mirror => {
            add("pivot", InputValue::Vec2([0.; 2]));
            add("mirror_x", InputValue::Bool(true));
            add("mirror_y", InputValue::Bool(false));
        }
        NodeOp::PolarRepeat => {
            add("center", InputValue::Vec2([0.; 2]));
            add("segments", InputValue::Float(6.));
            add("rotation", InputValue::Float(0.));
        }
        NodeOp::Tile => add("grid_count", InputValue::Vec2([4.; 2])),
        NodeOp::InstanceSurface => {
            add("half_size", InputValue::Vec2([120.,90.]));
        }
        NodeOp::InstanceImage => {
            add("half_size", InputValue::Vec2([160.,90.]));
        }
        NodeOp::InstanceAlongPath | NodeOp::InstanceSpline { .. } => {
            if matches!(operation,NodeOp::InstanceAlongPath) {
                add("speed", InputValue::Float(0.));
                add("delay", InputValue::Float(0.));
            }
            add("copies", InputValue::Float(20.));
            add("offset", InputValue::Float(0.));
            add("align", InputValue::Bool(true));
            add("cycle", InputValue::Bool(false));
        }
        NodeOp::InstancePath => {
            add("start", InputValue::Vec2([0.08,0.65]));
            add("control_a", InputValue::Vec2([0.33,-0.45]));
            add("control_b", InputValue::Vec2([0.67,1.45]));
            add("end", InputValue::Vec2([0.92,0.35]));
            add("copies", InputValue::Float(12.));
            add("offset", InputValue::Float(0.));
            add("align", InputValue::Bool(true));
        }
        NodeOp::ShapeSelect | NodeOp::ShapeList { .. } => add("index", InputValue::Float(0.)),
        NodeOp::PathInput { .. } => {
            add("progress",InputValue::Float(0.0));
            add("offset",InputValue::Float(0.0));
            add("reverse",InputValue::Bool(false));
            add("segment",InputValue::Float(0.0));
        }
        NodeOp::PathCoverage { .. } => {
            add("width",InputValue::Float(8.0));
            add("feather",InputValue::Float(0.0));
        }
        NodeOp::PathSample => add("progress",InputValue::Float(0.5)),
        NodeOp::PathDeform { .. } => {
            add("amplitude",InputValue::Float(15.));
            add("frequency",InputValue::Float(3.));
            add("phase",InputValue::Float(0.));
        }
        NodeOp::ShapeTransform => {
            add("shift", InputValue::Vec2([0.,0.]));
            add("rotation", InputValue::Float(0.));
            add("scale", InputValue::Vec2([1.,1.]));
        }
        NodeOp::PathShape { .. } => {
            add("half_size", InputValue::Vec2([160.,90.]));
            add("width", InputValue::Float(8.));
            add("stroke", InputValue::Color([1.,0.55,0.15,1.]));
            add("fill", InputValue::Color([0.15,0.35,0.95,0.]));
            add("start", InputValue::Float(0.));
            add("end", InputValue::Float(1.));
            add("offset", InputValue::Float(0.));
        }
        NodeOp::InstanceShape => {
            add("half_size", InputValue::Vec2([65.,40.]));
            add("radius", InputValue::Float(22.));
            add("color", InputValue::Color([1.,0.2,0.35,1.]));
        }
        NodeOp::InstanceRead => add("index", InputValue::Float(0.)),
        NodeOp::InstanceMorph => add("progress", InputValue::Float(0.5)),
        NodeOp::Blur { .. } => {
            add("radius", InputValue::Float(5.));
            add("angle", InputValue::Float(0.));
            add("center", InputValue::Vec2([0.5,0.5]));
        }
        NodeOp::Morphology { .. } => add("radius", InputValue::Float(3.)),
        NodeOp::Convolution { .. } => {
            add("step_px", InputValue::Float(1.));
            add("top", InputValue::Vec3([1.,2.,1.]));
            add("middle", InputValue::Vec3([2.,4.,2.]));
            add("bottom", InputValue::Vec3([1.,2.,1.]));
            add("divisor", InputValue::Float(0.));
            add("bias", InputValue::Float(0.));
        }
        NodeOp::ImageFeedback { .. } => {
            add("decay", InputValue::Float(0.78));
            add("shift", InputValue::Vec2([0.,0.]));
            add("zoom", InputValue::Float(1.));
        }
        NodeOp::InstanceHistory { .. } => {
            add("samples", InputValue::Float(6.));
            add("interval", InputValue::Float(1.));
            add("decay", InputValue::Float(0.72));
            add("strength", InputValue::Float(1.));
        }
        NodeOp::InstanceBounds => {
            add("gap", InputValue::Float(0.));
            add("strength", InputValue::Float(1.));
        }
        NodeOp::InstanceCollision => {
            add("radius", InputValue::Float(24.));
            add("strength", InputValue::Float(1.));
            add("range", InputValue::Float(80.));
            add("force", InputValue::Float(0.));
        }
        NodeOp::InstanceConnect => {
            add("width", InputValue::Float(2.));
            add("limit", InputValue::Float(0.));
            add("closed", InputValue::Bool(false));
            add("color", InputValue::Color([0.3,0.7,1.,1.]));
        }
        NodeOp::InstanceGrid => {
            add("grid", InputValue::Vec2([6.,3.]));
            add("spacing", InputValue::Vec2([220.,220.]));
            add("center", InputValue::Vec2([0.5,0.5]));
        }
        NodeOp::InstanceRing => {
            add("copies", InputValue::Float(12.));
            add("radius", InputValue::Float(320.));
            add("center", InputValue::Vec2([0.5,0.5]));
            add("angle", InputValue::Float(-90.));
        }
        NodeOp::InstanceSelector { .. } => {
            add("start", InputValue::Float(0.));
            add("end", InputValue::Float(3.));
            add("step", InputValue::Float(3.));
            add("chance", InputValue::Float(0.5));
            add("seed", InputValue::Float(17.));
            add("weight", InputValue::Float(0.));
            add("threshold", InputValue::Float(0.5));
            add("softness", InputValue::Float(0.));
            add("invert", InputValue::Bool(false));
        }
        NodeOp::InstanceText { .. } => {
            add("size", InputValue::Float(160.));
            add("center", InputValue::Vec2([0.5,0.5]));
            add("leading", InputValue::Float(1.25));
            add("color", InputValue::Color([1.,1.,1.,1.]));
            add("glyph", InputValue::Float(-1.));
        }
        NodeOp::CharacterReplace { .. } => {
            add("progress", InputValue::Float(0.));
            add("speed", InputValue::Float(12.));
            add("seed", InputValue::Float(17.));
            add("index", InputValue::Float(0.));
        }
        NodeOp::InstanceContext => {
            add("seed", InputValue::Float(17.));
        }
        NodeOp::InstanceLinear => {
            add("start", InputValue::Vec2([0.,0.5]));
            add("end", InputValue::Vec2([1.,0.5]));
        }
        NodeOp::InstanceNoise => {
            add("scale", InputValue::Float(4.));
            add("speed", InputValue::Float(0.3));
            add("seed", InputValue::Float(17.));
        }
        NodeOp::InstanceRandom => {
            add("seed", InputValue::Float(17.));
        }
        NodeOp::InstancePathField { .. } => {
            add("radius", InputValue::Float(120.));
        }
        NodeOp::InstanceSdf => {
            add("feather", InputValue::Float(32.));
        }
        NodeOp::InstanceRemap { .. } => {
            add("low", InputValue::Float(0.));
            add("high", InputValue::Float(1.));
            add("out_low", InputValue::Float(0.));
            add("out_high", InputValue::Float(1.));
        }
        NodeOp::InstanceFieldPreview => {
            add("grid", InputValue::Vec2([16.,9.]));
        }
        NodeOp::InstanceWave => {
            add("frequency", InputValue::Float(0.5));
            add("delay", InputValue::Float(0.12));
            add("phase", InputValue::Float(0.));
        }
        NodeOp::InstanceRadial => {
            add("focus", InputValue::Vec2([0.5,0.5]));
            add("radius", InputValue::Float(700.));
        }
        NodeOp::InstanceField => {
            add("value", InputValue::Float(1.));
        }
        NodeOp::InstanceTransform => {
            add("opacity", InputValue::Float(1.));
            add("replace_color", InputValue::Bool(false));
            add("shift", InputValue::Vec2([0.,-100.]));
            add("rotation", InputValue::Float(90.));
            add("scale", InputValue::Vec2([1.2,1.2]));
            add("tint", InputValue::Color([0.1,0.75,1.,1.]));
            add("strength", InputValue::Float(1.));
        }
        NodeOp::PathRepeat => {
            add("start", InputValue::Vec2([0.08, 0.68]));
            add("control_a", InputValue::Vec2([0.33, -0.18]));
            add("control_b", InputValue::Vec2([0.67, 1.18]));
            add("end", InputValue::Vec2([0.92, 0.32]));
            add("copies", InputValue::Float(16.));
        }
        NodeOp::IndexContext => {
            add("position", InputValue::Vec2([0.; 2]));
            add("cell", InputValue::Vec2([0.; 2]));
            add("grid_count", InputValue::Vec2([4.; 2]));
            add("index", InputValue::Float(0.));
            add("count", InputValue::Float(1.));
        }
        NodeOp::TimeControl { .. } => {
            add("start", InputValue::Float(0.));
            add("duration", InputValue::Float(1.));
            add("index", InputValue::Float(0.));
            add("delay", InputValue::Float(0.04));
            add("speed", InputValue::Float(1.));
            add("reverse", InputValue::Bool(false));
        }
        NodeOp::EaseCurve => {
            add("progress", InputValue::Float(0.));
            add("control_a", InputValue::Vec2([0.42,0.]));
            add("control_b", InputValue::Vec2([0.58,1.]));
        }
        NodeOp::Dynamics { .. } => {
            add("progress", InputValue::Float(0.));
            add("strength", InputValue::Float(1.));
            add("decay", InputValue::Float(5.));
            add("frequency", InputValue::Float(2.));
        }
        NodeOp::Stagger => {
            add("time", InputValue::Float(0.));
            add("index", InputValue::Float(0.));
            add("delay", InputValue::Float(1. / 24.));
        }
        NodeOp::Random => {
            add("index", InputValue::Float(0.));
            add("seed", InputValue::Float(0.));
            add("minimum", InputValue::Float(0.));
            add("maximum", InputValue::Float(1.));
        }
        NodeOp::Oscillator { .. } => {
            add("time", InputValue::Float(0.));
            add("frequency", InputValue::Float(1.));
            add("phase", InputValue::Float(0.));
            add("amplitude", InputValue::Float(1.));
            add("offset", InputValue::Float(0.));
        }
        NodeOp::Falloff { .. } => {
            add("start", InputValue::Float(0.));
            add("end", InputValue::Float(100.));
        }
        NodeOp::Compare { .. } => {
            add("a", InputValue::Float(0.));
            add("b", InputValue::Float(0.));
        }
        NodeOp::Clock => {
            add("start", InputValue::Float(0.));
            add("duration", InputValue::Float(1.));
        }
        NodeOp::SwitchTime => {
            add("time", InputValue::Float(0.));
            add("switch_time", InputValue::Float(0.));
            add("before", InputValue::Float(0.));
            add("after", InputValue::Float(1.));
        }
        NodeOp::SdfCircle | NodeOp::SdfArc | NodeOp::SdfTriangle | NodeOp::SdfPolygon | NodeOp::SdfRoundedRectangle => {
            add("center", InputValue::Vec2([0.; 2]));
            add("radius", InputValue::Float(18.));
            if matches!(operation, NodeOp::SdfArc) {
                add("start_angle", InputValue::Float(0.));
                add("end_angle", InputValue::Float(90.));
                add("width", InputValue::Float(4.));
            }
            if matches!(operation, NodeOp::SdfTriangle | NodeOp::SdfPolygon) {
                add("rotation", InputValue::Float(0.));
            }
            if matches!(operation, NodeOp::SdfPolygon) {
                add("sides", InputValue::Float(6.));
            }
            if matches!(operation, NodeOp::SdfRoundedRectangle) {
                add("half_size", InputValue::Vec2([18.; 2]));
            }
        }
        NodeOp::SdfLine | NodeOp::SdfCapsule => {
            add("a", InputValue::Vec2([0.; 2]));
            add("b", InputValue::Vec2([32., 0.]));
            add(
                if matches!(operation, NodeOp::SdfLine) {
                    "width"
                } else {
                    "radius"
                },
                InputValue::Float(1.),
            );
        }
        NodeOp::SdfSmoothUnion => add("smoothness", InputValue::Float(4.)),
        NodeOp::SdfStroke => add("width", InputValue::Float(1.)),
        _ => {}
    }
    values
}
