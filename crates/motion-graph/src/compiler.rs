use crate::{document::unsupported_reason, *};
use motion_effects::{shader, AlphaMode, ParamDefinition, ParamKind, PluginManifest};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const HARD_MAX_NODES: usize = 1024;
const SHAPE_SLOTS: [&str;8]=["a","b","c","d","e","f","g","h"];
const NUMBER_LIMIT: f32 = 1.0e12;
const DIV_EPSILON: f32 = 1.0e-6;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CompileOptions {
    pub plugin_id: String,
    pub version: String,
    pub effect_id: Option<String>,
    pub author: String,
    pub license: String,
    pub target_sdk: u32,
    pub max_nodes: usize,
    pub max_connections: usize,
    pub max_shader_bytes: usize,
    pub max_loop_work: u64,
    /// An author-selected static sampling budget, not a hardware texture limit.
    pub max_samples_per_fragment: u64,
}
impl Default for CompileOptions {
    fn default() -> Self {
        Self {
            plugin_id: "local.motionstudio.graph".into(),
            version: "0.1.0".into(),
            effect_id: None,
            author: String::new(),
            license: "MIT".into(),
            target_sdk: 6,
            max_nodes: 512,
            max_connections: 4096,
            max_shader_bytes: 256 * 1024,
            max_loop_work: 65536,
            max_samples_per_fragment: 1025,
        }
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct NodePorts {
    pub inputs: BTreeMap<String, ValueType>,
    pub outputs: BTreeMap<String, ValueType>,
}
#[derive(Clone, Debug, Serialize)]
pub struct ValidationReport {
    pub topological_order: Vec<String>,
    pub output_node: String,
    pub reachable_nodes: Vec<String>,
    pub unused_nodes: Vec<String>,
    pub parameter_slots: BTreeMap<String, usize>,
}
#[derive(Clone, Debug, Serialize)]
pub struct CompileReport {
    pub target_sdk: u32,
    pub nodes: usize,
    pub reachable_nodes: usize,
    pub unused_nodes: Vec<String>,
    pub passes: usize,
    pub loop_work: u64,
    pub graph_sample_sites: u64,
    /// SDK image opacity blending calls sample_source once per fragment.
    pub host_sample_sites: u64,
    pub total_sample_sites: u64,
    pub reflected_texture_bindings: usize,
    pub package_resource_textures: usize,
    pub package_resource_bytes: u64,
    pub shader_bytes: usize,
    /// Actual portable compiler calls for this request (zero on an exact hit).
    pub portable_compilations: u64,
    /// UTF-8 code bytes retained by the owning editable compiler, excluding
    /// returned graphs, container overhead and native driver allocations.
    pub compiler_cache_code_bytes: u64,
    pub emitted_values: usize,
    pub common_values_reused: usize,
    pub folded_math_nodes: usize,
    pub parameter_slots: BTreeMap<String, usize>,
    /// Size of one RGBA8 pass output only; excludes host conversions, masks and input.
    pub pass_output_rgba8_bytes_4k: u64,
}
pub struct CompiledGraph {
    pub source: String,
    pub shader: shader::CompiledShader,
    pub manifest: PluginManifest,
    pub report: CompileReport,
    pub(crate) resources: BTreeMap<String, std::sync::Arc<[u8]>>,
}

pub fn node_ports(node: &Node, parameters: &[PublicParameter]) -> Result<NodePorts> {
    if !node.input_defaults.is_empty()
        && matches!(
            node.operation,
            NodeOp::Group { .. } | NodeOp::GroupInput { .. } | NodeOp::GroupOutput { .. }
        )
    {
        return Err(Error::invalid(
            ErrorCode::InvalidValue,
            Some(&node.id),
            None,
            "group boundary defaults must be authored on the internal value inputs",
        ));
    }
    let mut p = NodePorts {
        inputs: BTreeMap::new(),
        outputs: BTreeMap::new(),
    };
    if node.display_name.len() > 120
        || node.display_name.chars().any(char::is_control)
        || (!node.display_name.is_empty() && node.display_name.trim().is_empty())
    {
        return Err(Error::invalid(
            ErrorCode::InvalidValue,
            Some(&node.id),
            Some("display_name"),
            "node display names must be visible text of at most 120 UTF-8 bytes",
        ));
    }
    let group_ports = |ports: &BTreeMap<String, GroupPort>| -> Result<BTreeMap<String, ValueType>> {
        for (id, port) in ports {
            use crate::PortSemantic::*;
            let semantic_valid = match port.value_type {
                ValueType::Float => matches!(port.semantic, Scalar | Seconds | Frame | Angle | Index | Count | SizePixels),
                ValueType::Vec2 | ValueType::Vec3 => {
                    matches!(port.semantic, Vector | PositionPixels | Uv | SizePixels | CellIndex | Count)
                }
                ValueType::Color => port.semantic == Color,
                ValueType::Bool => port.semantic == Bool,
                ValueType::Image => port.semantic == Image,
                ValueType::Shape => port.semantic == Shape,
                ValueType::Instances => port.semantic == Instances,
                ValueType::Field => port.semantic == Field,
                ValueType::DistancePixels => port.semantic == DistancePixels,
            };
            if !semantic_valid {
                return Err(Error::invalid(
                    ErrorCode::TypeMismatch,
                    Some(&node.id),
                    Some(id),
                    "group port storage shape does not match its semantic units",
                ));
            }
            if !motion_effects::valid_id(id)
                || port.name.is_empty()
                || port.english_name.is_empty()
                || port.name.len() > 120
                || port.english_name.len() > 120
            {
                return Err(Error::invalid(
                    ErrorCode::InvalidValue,
                    Some(&node.id),
                    Some(id),
                    "invalid group port identity or bilingual name",
                ));
            }
        }
        Ok(ports
            .iter()
            .map(|(id, port)| (id.clone(), port.value_type))
            .collect())
    };
    let (inputs, outputs): (Vec<(&str, ValueType)>, Vec<(&str, ValueType)>) = match &node.operation
    {
        NodeOp::Group { graph } => {
            p.inputs = group_ports(graph.ports(false)?)?;
            p.outputs = group_ports(graph.ports(true)?)?;
            return Ok(p);
        }
        NodeOp::GroupInput { ports } => {
            p.outputs = group_ports(ports)?;
            return Ok(p);
        }
        NodeOp::GroupOutput { ports } => {
            p.inputs = group_ports(ports)?;
            return Ok(p);
        }
        NodeOp::Clock => (
            vec![("start", ValueType::Float), ("duration", ValueType::Float)],
            vec![("seconds", ValueType::Float), ("frame", ValueType::Float), ("fps", ValueType::Float), ("progress", ValueType::Float)],
        ),
        NodeOp::ImageCoordinates => (
            vec![],
            vec![("uv", ValueType::Vec2), ("position", ValueType::Vec2), ("size", ValueType::Vec2), ("center", ValueType::Vec2), ("aspect", ValueType::Float)],
        ),
        NodeOp::Time | NodeOp::FrameIndex | NodeOp::Float { .. } => {
            (vec![], vec![("value", ValueType::Float)])
        }
        NodeOp::Resolution | NodeOp::Position | NodeOp::Uv | NodeOp::Vec2 { .. } => {
            (vec![], vec![("value", ValueType::Vec2)])
        }
        NodeOp::Vec3 { .. } => (vec![], vec![("value", ValueType::Vec3)]),
        NodeOp::Color { .. } => (vec![], vec![("value", ValueType::Color)]),
        NodeOp::Bool { .. } => (vec![], vec![("value", ValueType::Bool)]),
        NodeOp::Image { .. } | NodeOp::ImageAsset { .. } => (vec![], vec![("image", ValueType::Image)]),
        NodeOp::UvWarp { mode } => {
            filters::check(node,"mode",mode,&["vector","map","turbulence","twirl","lens"])?;
            (vec![("coordinate",ValueType::Vec2),("strength",ValueType::Float),
                ("vector",ValueType::Vec2),("map",ValueType::Color),("amount",ValueType::Float),
                ("size",ValueType::Float),("offset",ValueType::Vec2),("seed",ValueType::Float),
                ("center",ValueType::Vec2),("radius",ValueType::Float),("angle",ValueType::Float)],
                vec![("value",ValueType::Vec2)])
        }
        NodeOp::UvMapping => (
            vec![("coordinate", ValueType::Vec2), ("translation", ValueType::Vec2),
                ("rotation", ValueType::Float), ("scale", ValueType::Vec2), ("pivot", ValueType::Vec2)],
            vec![("value", ValueType::Vec2)],
        ),
        NodeOp::SampleImage { .. } => (
            vec![("image", ValueType::Image), ("coordinate", ValueType::Vec2)],
            vec![("color", ValueType::Color)],
        ),
        NodeOp::Parameter { parameter } => {
            let ty = parameters
                .iter()
                .find(|p| p.id == *parameter)
                .ok_or_else(|| {
                    Error::invalid(
                        ErrorCode::UnknownParameter,
                        Some(&node.id),
                        Some("parameter"),
                        format!("public parameter {parameter} is missing"),
                    )
                })?
                .value_type;
            (vec![], vec![("value", ty)])
        }
        NodeOp::Math {
            operation,
            value_type,
        } => {
            let ty = *value_type;
            if !matches!(ty, ValueType::Float | ValueType::Vec2 | ValueType::Vec3) {
                return Err(Error::invalid(
                    ErrorCode::TypeMismatch,
                    Some(&node.id),
                    Some("value_type"),
                    "math accepts float, vec2 or vec3; conversions must be explicit",
                ));
            }
            use MathOp::*;
            let input = match operation {
                Abs | Sin | Cos | Sqrt | Floor | Fract | Length | Normalize => vec![("value", ty)],
                Clamp => vec![("value", ty), ("min", ty), ("max", ty)],
                Lerp => vec![("a", ty), ("b", ty), ("factor", ValueType::Float)],
                Smoothstep => vec![("edge0", ty), ("edge1", ty), ("value", ty)],
                _ => vec![("a", ty), ("b", ty)],
            };
            if matches!(operation, Dot | Length | Normalize) && ty == ValueType::Float {
                return Err(Error::invalid(
                    ErrorCode::TypeMismatch,
                    Some(&node.id),
                    None,
                    "dot, length and normalize require vec2 or vec3",
                ));
            }
            (
                input,
                vec![(
                    "value",
                    if matches!(operation, Dot | Length) {
                        ValueType::Float
                    } else {
                        ty
                    },
                )],
            )
        }
        NodeOp::Splat { value_type } => {
            if !matches!(value_type, ValueType::Vec2 | ValueType::Vec3) {
                return Err(Error::invalid(
                    ErrorCode::TypeMismatch,
                    Some(&node.id),
                    None,
                    "splat explicitly converts a float to vec2 or vec3",
                ));
            }
            (
                vec![("value", ValueType::Float)],
                vec![("value", *value_type)],
            )
        }
        NodeOp::CombineVec2 => (
            vec![("x", ValueType::Float), ("y", ValueType::Float)],
            vec![("value", ValueType::Vec2)],
        ),
        NodeOp::CombineVec3 => (
            vec![
                ("x", ValueType::Float),
                ("y", ValueType::Float),
                ("z", ValueType::Float),
            ],
            vec![("value", ValueType::Vec3)],
        ),
        NodeOp::CombineColor => (
            vec![
                ("r", ValueType::Float),
                ("g", ValueType::Float),
                ("b", ValueType::Float),
                ("a", ValueType::Float),
            ],
            vec![("color", ValueType::Color)],
        ),
        NodeOp::SplitColor => (
            vec![("color", ValueType::Color)],
            vec![
                ("r", ValueType::Float),
                ("g", ValueType::Float),
                ("b", ValueType::Float),
                ("a", ValueType::Float),
            ],
        ),
        NodeOp::ColorMath { operation } => {
            let inputs = match operation {
                ColorOp::Mix => vec![
                    ("a", ValueType::Color),
                    ("b", ValueType::Color),
                    ("factor", ValueType::Float),
                ],
                ColorOp::Multiply | ColorOp::Screen => {
                    vec![("a", ValueType::Color), ("b", ValueType::Color)]
                }
                _ => vec![("color", ValueType::Color)],
            };
            (inputs, vec![("color", ValueType::Color)])
        }
        NodeOp::Blend { .. } => (
            vec![
                ("backdrop", ValueType::Color),
                ("source", ValueType::Color),
                ("factor", ValueType::Float),
            ],
            vec![("color", ValueType::Color)],
        ),
        NodeOp::Noise { octaves, .. } => {
            if !(1..=4).contains(octaves) {
                return Err(Error::invalid(
                    ErrorCode::InvalidValue,
                    Some(&node.id),
                    None,
                    "noise octaves must be in 1..=4",
                ));
            }
            (
                vec![
                    ("coordinate", ValueType::Vec2),
                    ("offset", ValueType::Vec2),
                    ("scale", ValueType::Float),
                    ("seed", ValueType::Float),
                ],
                vec![("factor", ValueType::Float), ("color", ValueType::Color)],
            )
        }
        NodeOp::Transform2D => (
            vec![("position", ValueType::Vec2), ("translation", ValueType::Vec2), ("pivot", ValueType::Vec2), ("scale", ValueType::Vec2), ("rotation", ValueType::Float)],
            vec![("position", ValueType::Vec2)],
        ),
        NodeOp::Atan2 => (
            vec![("y", ValueType::Float), ("x", ValueType::Float)],
            vec![("angle", ValueType::Float), ("radians", ValueType::Float)],
        ),
        NodeOp::SplitVec2 => (
            vec![("value", ValueType::Vec2)],
            vec![("x", ValueType::Float), ("y", ValueType::Float)],
        ),
        NodeOp::SplitVec3 => (
            vec![("value", ValueType::Vec3)],
            vec![("x", ValueType::Float), ("y", ValueType::Float), ("z", ValueType::Float)],
        ),
        NodeOp::Text { .. } | NodeOp::GlyphAt { .. } => {
            let mut inputs = vec![
                ("position", ValueType::Vec2),
                ("center", ValueType::Vec2),
                ("size", ValueType::Float),
            ];
            let mut outputs = vec![
                ("distance", ValueType::DistancePixels),
                ("coverage", ValueType::Float),
            ];
            if matches!(node.operation, NodeOp::GlyphAt { .. }) {
                inputs.push(("index", ValueType::Float));
                outputs.push(("count", ValueType::Float));
            }
            (inputs, outputs)
        }
        NodeOp::SdfGlow => (
            vec![("distance", ValueType::DistancePixels), ("radius", ValueType::Float), ("intensity", ValueType::Float)],
            vec![("coverage", ValueType::Float)],
        ),
        NodeOp::ColorRamp { .. } => (
            vec![("factor", ValueType::Float), ("color_a", ValueType::Color), ("color_b", ValueType::Color), ("color_c", ValueType::Color), ("color_d", ValueType::Color), ("stop_b", ValueType::Float), ("stop_c", ValueType::Float)],
            vec![("color", ValueType::Color)],
        ),
        NodeOp::Transform3D => (
            vec![("position", ValueType::Vec3), ("translation", ValueType::Vec3), ("pivot", ValueType::Vec3), ("scale", ValueType::Vec3), ("rotation", ValueType::Vec3)],
            vec![("position", ValueType::Vec3)],
        ),
        NodeOp::Project3D => (
            vec![("position", ValueType::Vec3), ("camera", ValueType::Vec3), ("target", ValueType::Vec3), ("up", ValueType::Vec3), ("zoom", ValueType::Float), ("center", ValueType::Vec2)],
            vec![("position", ValueType::Vec2), ("depth", ValueType::Float), ("visible", ValueType::Bool)],
        ),
        NodeOp::Mirror => (
            vec![
                ("coordinate", ValueType::Vec2),
                ("pivot", ValueType::Vec2),
                ("mirror_x", ValueType::Bool),
                ("mirror_y", ValueType::Bool),
            ],
            vec![("coordinate", ValueType::Vec2)],
        ),
        NodeOp::PolarRepeat => (
            vec![
                ("coordinate", ValueType::Vec2),
                ("center", ValueType::Vec2),
                ("segments", ValueType::Float),
                ("rotation", ValueType::Float),
            ],
            vec![
                ("coordinate", ValueType::Vec2),
                ("index", ValueType::Float),
                ("count", ValueType::Float),
            ],
        ),
        NodeOp::InstanceLocal => (vec![], vec![("position", ValueType::Vec2), ("uv", ValueType::Vec2)]),
        NodeOp::PathShape {knots,aspect,cap,join,..} => {
            crate::spline::validate(&node.id,knots,*aspect)?;
            if !matches!(cap.as_str(),"round"|"butt"|"square") || !matches!(join.as_str(),"round"|"bevel") {
                return Err(Error::invalid(ErrorCode::InvalidValue,Some(&node.id),None,"invalid path cap or join"));
            }
            (vec![("path",ValueType::Shape),("half_size",ValueType::Vec2),("stroke",ValueType::Color),("fill",ValueType::Color),
                ("width",ValueType::Float),("start",ValueType::Float),("end",ValueType::Float),("offset",ValueType::Float)],
                vec![("shape",ValueType::Shape)])
        }
        NodeOp::InstanceSurface => (vec![("color", ValueType::Color), ("half_size", ValueType::Vec2)], vec![("shape", ValueType::Shape)]),
        NodeOp::InstanceImage => (vec![("image", ValueType::Image), ("half_size", ValueType::Vec2)], vec![("shape", ValueType::Shape)]),
        NodeOp::InstanceLinear => {
            (vec![("start", ValueType::Vec2), ("end", ValueType::Vec2)], vec![("field", ValueType::Field), ("weight", ValueType::Float)])
        }
        NodeOp::InstanceNoise => {
            (vec![("scale", ValueType::Float), ("speed", ValueType::Float), ("seed", ValueType::Float)], vec![("field", ValueType::Field), ("weight", ValueType::Float)])
        }
        NodeOp::InstanceRandom => {
            (vec![("seed", ValueType::Float)], vec![("field", ValueType::Field), ("weight", ValueType::Float)])
        }
        NodeOp::InstanceLayer { mode } => {
            if !matches!(mode.as_str(), "luma" | "alpha") { return Err(Error::invalid(ErrorCode::TypeMismatch,Some(&node.id),None,"unknown field mode")); }
            (vec![("image", ValueType::Image)], vec![("field", ValueType::Field), ("weight", ValueType::Float)])
        }
        NodeOp::InstancePathField { knots, aspect, .. } => {
            crate::spline::validate(&node.id, knots, *aspect)?;
            (vec![("path",ValueType::Shape),("radius", ValueType::Float)], vec![("field", ValueType::Field), ("weight", ValueType::Float)])
        }
        NodeOp::InstanceSdf => {
            (vec![("distance", ValueType::DistancePixels), ("feather", ValueType::Float)], vec![("field", ValueType::Field), ("weight", ValueType::Float)])
        }
        NodeOp::InstanceFieldMix { mode } => {
            if !matches!(mode.as_str(), "add" | "multiply" | "max" | "min" | "subtract") { return Err(Error::invalid(ErrorCode::TypeMismatch,Some(&node.id),None,"unknown field mode")); }
            (vec![("a", ValueType::Field), ("b", ValueType::Field)], vec![("field", ValueType::Field), ("weight", ValueType::Float)])
        }
        NodeOp::InstanceRemap { mode } => {
            if !matches!(mode.as_str(), "linear" | "smooth" | "in" | "out") { return Err(Error::invalid(ErrorCode::TypeMismatch,Some(&node.id),None,"unknown field mode")); }
            (vec![("field", ValueType::Field), ("low", ValueType::Float), ("high", ValueType::Float), ("out_low", ValueType::Float), ("out_high", ValueType::Float)], vec![("field", ValueType::Field), ("weight", ValueType::Float)])
        }
        NodeOp::InstanceFieldPreview => {
            (vec![("field", ValueType::Field), ("grid", ValueType::Vec2)], vec![("color", ValueType::Color)])
        }
        NodeOp::InstanceAlongPath => (vec![("shape",ValueType::Shape),("path",ValueType::Shape),
            ("copies",ValueType::Float),("offset",ValueType::Float),("speed",ValueType::Float),
            ("delay",ValueType::Float),("align",ValueType::Bool),("cycle",ValueType::Bool)],vec![("instances",ValueType::Instances)]),
        NodeOp::InstanceSpline { knots, aspect, .. } => {
            crate::spline::validate(&node.id, knots, *aspect)?;
            (vec![("path",ValueType::Shape),("shape", ValueType::Shape), ("copies", ValueType::Float), ("offset", ValueType::Float),
                ("align", ValueType::Bool), ("cycle", ValueType::Bool)], vec![("instances", ValueType::Instances)])
        }
        NodeOp::InstancePath => (vec![("path",ValueType::Shape),("shape", ValueType::Shape), ("start", ValueType::Vec2), ("control_a", ValueType::Vec2), ("control_b", ValueType::Vec2), ("end", ValueType::Vec2), ("copies", ValueType::Float), ("offset", ValueType::Float), ("align", ValueType::Bool)], vec![("instances", ValueType::Instances)]),
        NodeOp::ShapeMerge => (vec![("a",ValueType::Shape),("b",ValueType::Shape)],vec![("shape",ValueType::Shape)]),
        NodeOp::ShapeList {count} => {
            let n=count.parse::<usize>().ok().filter(|n|(2..=8).contains(n))
                .ok_or_else(||Error::invalid(ErrorCode::InvalidValue,Some(&node.id),Some("count"),"expected 2 to 8 shapes"))?;
            let mut slots=vec![("index",ValueType::Float)];
            slots.extend(SHAPE_SLOTS[..n].iter().map(|&name|(name,ValueType::Shape)));
            (slots,vec![("shape",ValueType::Shape)])
        }
        NodeOp::PathDeform {mode} => {
            if !matches!(mode.as_str(),"wave"|"noise"){
                return Err(Error::invalid(ErrorCode::InvalidValue,Some(&node.id),Some("mode"),"expected wave or noise"));
            }
            (vec![("path",ValueType::Shape),("amplitude",ValueType::Float),("frequency",ValueType::Float),("phase",ValueType::Float)],vec![("shape",ValueType::Shape)])
        }
        NodeOp::PathInput {slot} => {
            if !matches!(slot.as_str(),"a"|"b") {
                return Err(Error::invalid(ErrorCode::InvalidValue,Some(&node.id),Some("slot"),"expected path slot a or b"));
            }
            (vec![("progress",ValueType::Float),("offset",ValueType::Float),("reverse",ValueType::Bool),("segment",ValueType::Float)],
            vec![("path",ValueType::Shape),("position",ValueType::Vec2),("tangent",ValueType::Vec2),("angle",ValueType::Float),
                ("length",ValueType::Float),("minimum",ValueType::Vec2),("maximum",ValueType::Vec2),("closed",ValueType::Bool),
                ("count",ValueType::Float),("segment_length",ValueType::Float)])
        }
        NodeOp::PathCoverage {mode} => {
            if !matches!(mode.as_str(),"fill"|"stroke") {
                return Err(Error::invalid(ErrorCode::InvalidValue,Some(&node.id),Some("mode"),"expected fill or stroke"));
            }
            (vec![("path",ValueType::Shape),("width",ValueType::Float),("feather",ValueType::Float)],vec![("coverage",ValueType::Float)])
        }
        NodeOp::PathSample => (vec![("path",ValueType::Shape),("progress",ValueType::Float)],
            vec![("position",ValueType::Vec2),("tangent",ValueType::Vec2),("normal",ValueType::Vec2),("angle",ValueType::Float)]),
        NodeOp::ShapeSelect => (vec![("a",ValueType::Shape),("b",ValueType::Shape),("index",ValueType::Float)],vec![("shape",ValueType::Shape)]),
        NodeOp::ShapeTransform => (vec![("source",ValueType::Shape),("shift",ValueType::Vec2),("rotation",ValueType::Float),("scale",ValueType::Vec2)],vec![("shape",ValueType::Shape)]),
        NodeOp::InstanceShape => (vec![("half_size", ValueType::Vec2), ("radius", ValueType::Float), ("color", ValueType::Color)], vec![("shape", ValueType::Shape)]),
        NodeOp::InstanceGrid => (vec![("shape", ValueType::Shape), ("grid", ValueType::Vec2), ("spacing", ValueType::Vec2), ("center", ValueType::Vec2)], vec![("instances", ValueType::Instances)]),
        NodeOp::InstanceRing => (vec![("shape", ValueType::Shape), ("copies", ValueType::Float), ("radius", ValueType::Float), ("center", ValueType::Vec2), ("angle", ValueType::Float)], vec![("instances", ValueType::Instances)]),
        NodeOp::InstanceContext => (vec![("seed", ValueType::Float)], vec![("index", ValueType::Float), ("count", ValueType::Float), ("center", ValueType::Vec2), ("random", ValueType::Float)]),
        NodeOp::InstanceWave => (vec![("frequency", ValueType::Float), ("delay", ValueType::Float), ("phase", ValueType::Float)], vec![("field", ValueType::Field), ("weight", ValueType::Float)]),
        NodeOp::InstanceRadial => (vec![("focus", ValueType::Vec2), ("radius", ValueType::Float)], vec![("field", ValueType::Field), ("weight", ValueType::Float)]),
        NodeOp::InstanceField => (vec![("value", ValueType::Float)], vec![("field", ValueType::Field)]),
        NodeOp::InstanceTransform => (vec![("instances", ValueType::Instances), ("field", ValueType::Field), ("shift", ValueType::Vec2), ("rotation", ValueType::Float), ("scale", ValueType::Vec2), ("tint", ValueType::Color), ("strength", ValueType::Float), ("opacity",ValueType::Float), ("replace_color",ValueType::Bool)], vec![("instances", ValueType::Instances)]),
        NodeOp::InstanceRead => (vec![("instances",ValueType::Instances),("index",ValueType::Float)],
            vec![("position",ValueType::Vec2),("rotation",ValueType::Float),("scale",ValueType::Vec2),("color",ValueType::Color),("count",ValueType::Float)]),
        NodeOp::InstanceMorph => (vec![("instances",ValueType::Instances),("target",ValueType::Instances),("progress",ValueType::Float)],vec![("instances",ValueType::Instances)]),
        NodeOp::InstanceHistory { mode } => {
            if !matches!(mode.as_str(),"trail" | "inertia" | "spring") {
                return Err(Error::invalid(ErrorCode::InvalidValue, Some(&node.id), None, "unknown instance history mode"));
            }
            (vec![("instances",ValueType::Instances),("samples",ValueType::Float),("interval",ValueType::Float),("decay",ValueType::Float),("strength",ValueType::Float)],vec![("instances",ValueType::Instances)])
        }
        NodeOp::InstanceBounds => (vec![("instances",ValueType::Instances),("gap",ValueType::Float),("strength",ValueType::Float)],vec![("instances",ValueType::Instances)]),
        NodeOp::InstanceCollision => (vec![("instances",ValueType::Instances),("radius",ValueType::Float),("strength",ValueType::Float),("range",ValueType::Float),("force",ValueType::Float)],vec![("instances",ValueType::Instances)]),
        NodeOp::InstanceConnect => (vec![("instances",ValueType::Instances),("width",ValueType::Float),("limit",ValueType::Float),("closed",ValueType::Bool),("color",ValueType::Color)],vec![("instances",ValueType::Instances)]),
        NodeOp::InstanceRender => (vec![("instances", ValueType::Instances)], vec![("color", ValueType::Color)]),
        NodeOp::PathRepeat => (
            vec![("position", ValueType::Vec2), ("start", ValueType::Vec2),
                ("control_a", ValueType::Vec2), ("control_b", ValueType::Vec2),
                ("end", ValueType::Vec2), ("copies", ValueType::Float)],
            vec![("center", ValueType::Vec2), ("coordinate", ValueType::Vec2),
                ("index", ValueType::Float), ("count", ValueType::Float)],
        ),
        NodeOp::Tile => (
            vec![("coordinate", ValueType::Vec2), ("grid_count", ValueType::Vec2)],
            vec![
                ("coordinate", ValueType::Vec2),
                ("column", ValueType::Float),
                ("row", ValueType::Float),
                ("center", ValueType::Vec2),
                ("size", ValueType::Vec2),
                ("grid", ValueType::Vec2),
                ("cell", ValueType::Vec2),
                ("index", ValueType::Float),
                ("count", ValueType::Float),
            ],
        ),
        NodeOp::IndexContext => (
            vec![
                ("position", ValueType::Vec2),
                ("cell", ValueType::Vec2),
                ("grid_count", ValueType::Vec2),
                ("index", ValueType::Float),
                ("count", ValueType::Float),
            ],
            vec![
                ("cell", ValueType::Vec2),
                ("index", ValueType::Float),
                ("count", ValueType::Float),
                ("progress", ValueType::Float),
            ],
        ),
        NodeOp::TimeControl { mode } => {
            if !matches!(mode.as_str(), "once" | "loop" | "ping_pong") {
                return Err(Error::invalid(ErrorCode::TypeMismatch,Some(&node.id),None,"unknown animation mode"));
            }
            (vec![("time", ValueType::Float), ("start", ValueType::Float), ("duration", ValueType::Float), ("index", ValueType::Float), ("delay", ValueType::Float), ("speed", ValueType::Float), ("reverse", ValueType::Bool)], vec![("progress", ValueType::Float), ("seconds", ValueType::Float)])
        }
        NodeOp::EaseCurve => {
            (vec![("progress", ValueType::Float), ("control_a", ValueType::Vec2), ("control_b", ValueType::Vec2)], vec![("value", ValueType::Float), ("field", ValueType::Field)])
        }
        NodeOp::Dynamics { mode } => {
            if !matches!(mode.as_str(), "spring" | "inertia" | "damping" | "bounce") {
                return Err(Error::invalid(ErrorCode::TypeMismatch,Some(&node.id),None,"unknown animation mode"));
            }
            (vec![("progress", ValueType::Float), ("strength", ValueType::Float), ("decay", ValueType::Float), ("frequency", ValueType::Float)], vec![("value", ValueType::Float), ("field", ValueType::Field)])
        }
        NodeOp::InstanceSelector { mode } => {
            if !matches!(mode.as_str(), "range" | "odd" | "even" | "step" | "random" | "row" | "column" | "threshold") {
                return Err(Error::invalid(ErrorCode::TypeMismatch,Some(&node.id),None,"unknown instance mode"));
            }
            (vec![("start", ValueType::Float), ("end", ValueType::Float), ("step", ValueType::Float), ("chance", ValueType::Float), ("seed", ValueType::Float), ("weight", ValueType::Float), ("threshold", ValueType::Float), ("softness", ValueType::Float), ("invert", ValueType::Bool)], vec![("field", ValueType::Field), ("value", ValueType::Float), ("selected", ValueType::Bool)])
        }
        NodeOp::InstanceText { .. } => {
            (vec![("size", ValueType::Float), ("center", ValueType::Vec2), ("leading", ValueType::Float), ("color", ValueType::Color), ("glyph", ValueType::Float)], vec![("instances", ValueType::Instances), ("shape", ValueType::Shape), ("count", ValueType::Float)])
        }
        NodeOp::CharacterContext => {
            (vec![], vec![("index", ValueType::Float), ("line", ValueType::Float), ("extent", ValueType::Vec2), ("baseline", ValueType::Vec2), ("count", ValueType::Float)])
        }
        NodeOp::CharacterReplace { mode } => {
            if !matches!(mode.as_str(), "random" | "roll" | "manual") {
                return Err(Error::invalid(ErrorCode::TypeMismatch,Some(&node.id),None,"unknown instance mode"));
            }
            (vec![("progress", ValueType::Float), ("speed", ValueType::Float), ("seed", ValueType::Float), ("index", ValueType::Float)], vec![("glyph", ValueType::Float)])
        }
        NodeOp::Stagger => (
            vec![
                ("time", ValueType::Float),
                ("index", ValueType::Float),
                ("delay", ValueType::Float),
            ],
            vec![("time", ValueType::Float)],
        ),
        NodeOp::Random => (
            vec![
                ("index", ValueType::Float),
                ("seed", ValueType::Float),
                ("minimum", ValueType::Float),
                ("maximum", ValueType::Float),
            ],
            vec![("value", ValueType::Float), ("value_b", ValueType::Float),
                 ("value_c", ValueType::Float), ("value_d", ValueType::Float)],
        ),
        NodeOp::Oscillator { .. } => (
            vec![
                ("time", ValueType::Float),
                ("frequency", ValueType::Float),
                ("phase", ValueType::Float),
                ("amplitude", ValueType::Float),
                ("offset", ValueType::Float),
            ],
            vec![("value", ValueType::Float)],
        ),
        NodeOp::Falloff { .. } => (
            vec![
                ("distance", ValueType::DistancePixels),
                ("start", ValueType::Float),
                ("end", ValueType::Float),
            ],
            vec![("factor", ValueType::Float)],
        ),
        NodeOp::Compare { .. } => (
            vec![("a", ValueType::Float), ("b", ValueType::Float)],
            vec![("value", ValueType::Bool)],
        ),
        NodeOp::Timeline { channels, keys, .. } => {
            crate::timeline::validate(&node.id, channels, keys)?;
            let mut outputs: Vec<_> = channels.iter().zip(crate::timeline::PORTS)
                .map(|(channel, name)| (name, channel.value_type)).collect();
            outputs.extend([("segment", ValueType::Float), ("progress", ValueType::Float), ("event", ValueType::Bool)]);
            (vec![("time", ValueType::Float)], outputs)
        }
        NodeOp::SwitchTime => (
            vec![
                ("time", ValueType::Float),
                ("switch_time", ValueType::Float),
                ("before", ValueType::Float),
                ("after", ValueType::Float),
            ],
            vec![("value", ValueType::Float)],
        ),
        NodeOp::Gradient { .. } => (
            vec![
                ("coordinate", ValueType::Vec2),
                ("start", ValueType::Vec2),
                ("end", ValueType::Vec2),
                ("falloff", ValueType::Float),
                ("a", ValueType::Color),
                ("b", ValueType::Color),
            ],
            vec![("factor", ValueType::Float), ("color", ValueType::Color)],
        ),
        NodeOp::ApplyMask => (
            vec![("color", ValueType::Color), ("coverage", ValueType::Float)],
            vec![("color", ValueType::Color)],
        ),
        NodeOp::Select { value_type } => {
            if matches!(value_type, ValueType::Image | ValueType::Shape | ValueType::Field | ValueType::Instances) {
                return Err(Error::invalid(
                    ErrorCode::UnsupportedNode,
                    Some(&node.id),
                    None,
                    "image selection requires a sampling/pass plan outside N1",
                ));
            }
            (
                vec![
                    ("condition", ValueType::Bool),
                    ("true_value", *value_type),
                    ("false_value", *value_type),
                ],
                vec![("value", *value_type)],
            )
        }
        NodeOp::SdfCircle => (
            vec![
                ("position", ValueType::Vec2),
                ("center", ValueType::Vec2),
                ("radius", ValueType::Float),
            ],
            vec![("distance", ValueType::DistancePixels)],
        ),
        NodeOp::SdfArc => (
            vec![
                ("position", ValueType::Vec2),
                ("center", ValueType::Vec2),
                ("radius", ValueType::Float),
                ("start_angle", ValueType::Float),
                ("end_angle", ValueType::Float),
                ("width", ValueType::Float),
            ],
            vec![("distance", ValueType::DistancePixels)],
        ),
        NodeOp::SdfTriangle => (
            vec![
                ("position", ValueType::Vec2),
                ("center", ValueType::Vec2),
                ("radius", ValueType::Float),
                ("rotation", ValueType::Float),
            ],
            vec![("distance", ValueType::DistancePixels)],
        ),
        NodeOp::SdfPolygon => (
            vec![
                ("position", ValueType::Vec2),
                ("center", ValueType::Vec2),
                ("radius", ValueType::Float),
                ("sides", ValueType::Float),
                ("rotation", ValueType::Float),
            ],
            vec![("distance", ValueType::DistancePixels)],
        ),
        NodeOp::SdfRoundedRectangle => (
            vec![
                ("position", ValueType::Vec2),
                ("center", ValueType::Vec2),
                ("half_size", ValueType::Vec2),
                ("radius", ValueType::Float),
            ],
            vec![("distance", ValueType::DistancePixels)],
        ),
        NodeOp::SdfLine | NodeOp::SdfCapsule => (
            vec![
                ("position", ValueType::Vec2),
                ("a", ValueType::Vec2),
                ("b", ValueType::Vec2),
                (
                    if matches!(node.operation, NodeOp::SdfLine) {
                        "width"
                    } else {
                        "radius"
                    },
                    ValueType::Float,
                ),
            ],
            vec![("distance", ValueType::DistancePixels)],
        ),
        NodeOp::SdfUnion | NodeOp::SdfIntersection | NodeOp::SdfDifference => (
            vec![
                ("a", ValueType::DistancePixels),
                ("b", ValueType::DistancePixels),
            ],
            vec![("distance", ValueType::DistancePixels)],
        ),
        NodeOp::SdfSmoothUnion => (
            vec![
                ("a", ValueType::DistancePixels),
                ("b", ValueType::DistancePixels),
                ("smoothness", ValueType::Float),
            ],
            vec![("distance", ValueType::DistancePixels)],
        ),
        NodeOp::SdfFill => (
            vec![("distance", ValueType::DistancePixels)],
            vec![("coverage", ValueType::Float)],
        ),
        NodeOp::SdfStroke => (
            vec![
                ("distance", ValueType::DistancePixels),
                ("width", ValueType::Float),
            ],
            vec![("coverage", ValueType::Float)],
        ),
        NodeOp::ImagePass => (vec![("color", ValueType::Color)], vec![("image", ValueType::Image)]),
        NodeOp::Downsample { factor } => {
            filters::check(node,"factor",factor,&["2","4"])?;
            (vec![("color",ValueType::Color)],vec![("image",ValueType::Image)])
        }
        NodeOp::Blur { mode } => {
            filters::check(node,"mode",mode,&["gaussian","directional","radial"])?;
            (vec![("image",ValueType::Image),("radius",ValueType::Float),("angle",ValueType::Float),("center",ValueType::Vec2)],vec![("color",ValueType::Color)])
        }
        NodeOp::Morphology { mode } => {
            filters::check(node,"mode",mode,&["dilate","erode"])?;
            (vec![("image",ValueType::Image),("radius",ValueType::Float)],vec![("color",ValueType::Color)])
        }
        NodeOp::Convolution { mode } => {
            filters::check(node,"mode",mode,&["sharpen","sobel","custom"])?;
            (vec![("image",ValueType::Image),("step_px",ValueType::Float),("top",ValueType::Vec3),("middle",ValueType::Vec3),("bottom",ValueType::Vec3),("divisor",ValueType::Float),("bias",ValueType::Float)],vec![("color",ValueType::Color)])
        }
        NodeOp::ImageFeedback { count, interval, mode } => {
            stages::settings(&node.id,count,interval,mode)?;
            (vec![("current",ValueType::Color),("decay",ValueType::Float),("shift",ValueType::Vec2),("zoom",ValueType::Float)],vec![("color",ValueType::Color)])
        }
        NodeOp::ColorOutput => (vec![("color", ValueType::Color)], vec![]),
        NodeOp::Unsupported { feature } => {
            let (_, reason) = unsupported_reason(feature);
            return Err(Error::invalid(
                ErrorCode::UnsupportedNode,
                Some(&node.id),
                None,
                format!("{feature}: {reason}; N1 has no implementation"),
            ));
        }
    };
    p.inputs
        .extend(inputs.into_iter().map(|(n, t)| (n.into(), t)));
    p.outputs
        .extend(outputs.into_iter().map(|(n, t)| (n.into(), t)));
    for (port, value) in &node.input_defaults {
        let ty = p.inputs.get(port).ok_or_else(|| {
            Error::invalid(
                ErrorCode::UnknownPort,
                Some(&node.id),
                Some(port),
                "default refers to an unknown input",
            )
        })?;
        if *ty != value.value_type() {
            return Err(Error::invalid(
                ErrorCode::TypeMismatch,
                Some(&node.id),
                Some(port),
                "input default must have the input's exact storage type",
            ));
        }
        if value
            .components()
            .iter()
            .any(|v| !v.is_finite() || v.abs() > 1.0e6)
            || matches!(value, InputValue::Color(rgba) if rgba.iter().any(|v| !(0.0..=1.0).contains(v)))
        {
            return Err(Error::invalid(
                ErrorCode::InvalidValue,
                Some(&node.id),
                Some(port),
                "input defaults must be finite (±1e6); straight RGBA must be normalized",
            ));
        }
    }
    Ok(p)
}

/// Validate every node, edge and cycle, then require complete inputs only in the
/// color output's dependency chain. Supported, structurally valid unused nodes
/// may remain unfinished; they are retained in source and omitted from execution.
pub fn validate(document: &GraphDocument, options: &CompileOptions) -> Result<ValidationReport> {
    if crate::groups::structured(document) {
        let flat = crate::groups::flatten(document, options)?;
        validate_root(&flat.document, options, None).map_err(|error| flat.describe(error))
    } else {
        validate_root(document, options, None)
    }
}

fn validate_root(
    document: &GraphDocument,
    options: &CompileOptions,
    root: Option<&PortRef>,
) -> Result<ValidationReport> {
    if !(GRAPH_FORMAT_VERSION..=crate::IMAGE_ASSETS_FORMAT_VERSION).contains(&document.format_version)
        || document.format_version < document.minimum_format_version()
    {
        return Err(Error::invalid(
            ErrorCode::DocumentVersion,
            None,
            None,
            "supported .msgraph versions are 1 through 3; input defaults require 2 and images require 3",
        ));
    }
    document.validate_images()?;
    if options.target_sdk != 6 {
        return Err(Error::invalid(
            ErrorCode::UnsupportedNode,
            None,
            None,
            "N1 target is SDK 6 portable image effects",
        ));
    }
    if options.max_nodes == 0
        || options.max_nodes > HARD_MAX_NODES
        || options.max_connections > 8192
        || options.max_shader_bytes > 256 * 1024
    {
        return Err(Error::invalid(
            ErrorCode::Budget,
            None,
            None,
            "compile limits exceed N1 document/SDK budgets",
        ));
    }
    if document.nodes.len() > options.max_nodes
        || document.connections.len() > options.max_connections
        || document.public_parameters.len() > motion_effects::MAX_PARAMS
    {
        return Err(Error::invalid(
            ErrorCode::Budget,
            None,
            None,
            "graph exceeds its node, connection or 32 public-parameter budget",
        ));
    }
    if !motion_effects::valid_id(&document.id)
        || document.id.len() > 96
        || document.name.is_empty()
        || document.english_name.is_empty()
        || document.name.len() > 120
        || document.english_name.len() > 120
    {
        return Err(Error::invalid(
            ErrorCode::InvalidValue,
            None,
            None,
            "invalid graph identity or bilingual name (maximum 120 UTF-8 bytes each)",
        ));
    }
    let mut parameter_slots = BTreeMap::new();
    for (index, p) in document.public_parameters.iter().enumerate() {
        if !motion_effects::valid_id(&p.id) || parameter_slots.insert(p.id.clone(), index).is_some()
        {
            return Err(Error::invalid(
                ErrorCode::DuplicateParameter,
                None,
                Some(&p.id),
                "public parameter IDs must be valid and unique",
            ));
        }
        let kind = param_kind(p.value_type).ok_or_else(|| {
            Error::invalid(
                ErrorCode::TypeMismatch,
                None,
                Some(&p.id),
                "public parameters support float, vec2, vec3, color and bool",
            )
        })?;
        if p.name.is_empty()
            || p.english_name.is_empty()
            || p.name.len() > 120
            || p.english_name.len() > 120
            || !p.min.is_finite()
            || !p.max.is_finite()
            || p.min > p.max
            || p.min.abs() > 1.0e6
            || p.max.abs() > 1.0e6
            || !p.step.is_finite()
            || p.step <= 0.0
            || !kind.valid_value(&p.default, p.min, p.max)
        {
            return Err(Error::invalid(
                ErrorCode::InvalidValue,
                None,
                Some(&p.id),
                "invalid public parameter metadata, finite range or default (numeric range ±1e6)",
            ));
        }
        if kind == ParamKind::Bool && (p.min != 0.0 || p.max != 1.0)
            || kind == ParamKind::Color && (p.min < 0.0 || p.max > 1.0)
        {
            return Err(Error::invalid(
                ErrorCode::InvalidValue,
                None,
                Some(&p.id),
                "boolean/color parameters require normalized 0..1 ranges",
            ));
        }
    }
    let mut nodes = BTreeMap::new();
    let mut ports = BTreeMap::new();
    let mut port_specs = BTreeMap::new();
    let mut outputs = vec![];
    for node in &document.nodes {
        if !motion_effects::valid_id(&node.id) || nodes.insert(node.id.clone(), node).is_some() {
            return Err(Error::invalid(
                ErrorCode::DuplicateNode,
                Some(&node.id),
                None,
                "node IDs must be valid and unique",
            ));
        }
        if node.version != 1 {
            return Err(Error::invalid(
                ErrorCode::NodeVersion,
                Some(&node.id),
                None,
                "only node version 1 is implemented",
            ));
        }
        if !node.position.iter().all(|v| v.is_finite()) {
            return Err(Error::invalid(
                ErrorCode::InvalidValue,
                Some(&node.id),
                Some("position"),
                "node layout must be finite",
            ));
        }
        let literal: &[f32] = match &node.operation {
            NodeOp::Float { value } => std::slice::from_ref(value),
            NodeOp::Vec2 { value } => value,
            NodeOp::Vec3 { value } => value,
            NodeOp::Color { value } => value,
            _ => &[],
        };
        if literal.iter().any(|v| !v.is_finite() || v.abs() > 1.0e6)
            || matches!(&node.operation,NodeOp::Color{value} if value.iter().any(|v|!(0.0..=1.0).contains(v)))
        {
            return Err(Error::invalid(
                ErrorCode::InvalidValue,
                Some(&node.id),
                Some("value"),
                "constants must be finite (±1e6); RGBA colors must be normalized",
            ));
        }
        ports.insert(
            node.id.clone(),
            node_ports(node, &document.public_parameters)?,
        );
        port_specs.insert(
            node.id.clone(),
            node_port_specs(node, &document.public_parameters)?,
        );
        if matches!(node.operation, NodeOp::ColorOutput) {
            outputs.push(node.id.clone());
        }
    }
    if let Some(root) = root {
        let ports = ports.get(&root.node).ok_or_else(|| {
            Error::invalid(
                ErrorCode::UnknownNode,
                Some(&root.node),
                Some(&root.port),
                "preview node is missing",
            )
        })?;
        if !ports.outputs.contains_key(&root.port) {
            return Err(Error::invalid(
                ErrorCode::UnknownPort,
                Some(&root.node),
                Some(&root.port),
                "preview output is missing",
            ));
        }
        outputs = vec![root.node.clone()];
    }
    if outputs.is_empty() {
        return Err(Error::invalid(
            ErrorCode::MissingOutput,
            None,
            None,
            "graph requires exactly one color_output node",
        ));
    }
    if outputs.len() != 1 {
        return Err(Error::invalid(
            ErrorCode::MultipleOutputs,
            None,
            None,
            "graph contains multiple color_output nodes",
        ));
    }
    let mut incoming = BTreeMap::new();
    let mut degrees: BTreeMap<String, usize> = nodes.keys().map(|id| (id.clone(), 0)).collect();
    let mut outgoing: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for edge in &document.connections {
        let from = ports.get(&edge.from.node).ok_or_else(|| {
            Error::invalid(
                ErrorCode::UnknownNode,
                Some(&edge.from.node),
                Some(&edge.from.port),
                "connection source node is missing",
            )
        })?;
        let to = ports.get(&edge.to.node).ok_or_else(|| {
            Error::invalid(
                ErrorCode::UnknownNode,
                Some(&edge.to.node),
                Some(&edge.to.port),
                "connection destination node is missing",
            )
        })?;
        let source = from.outputs.get(&edge.from.port).ok_or_else(|| {
            Error::invalid(
                ErrorCode::UnknownPort,
                Some(&edge.from.node),
                Some(&edge.from.port),
                "unknown output port",
            )
        })?;
        let target = to.inputs.get(&edge.to.port).ok_or_else(|| {
            Error::invalid(
                ErrorCode::UnknownPort,
                Some(&edge.to.node),
                Some(&edge.to.port),
                "unknown input port",
            )
        })?;
        if source != target {
            return Err(Error::invalid(
                ErrorCode::TypeMismatch,
                Some(&edge.to.node),
                Some(&edge.to.port),
                format!(
                    "{source:?} from {}.{} cannot connect to {target:?}; no implicit conversion",
                    edge.from.node, edge.from.port
                ),
            ));
        }
        crate::ports::check_specs(
            &edge.from,
            &edge.to,
            &port_specs[&edge.from.node].outputs[&edge.from.port],
            &port_specs[&edge.to.node].inputs[&edge.to.port],
        )?;
        if incoming
            .insert(edge.to.clone(), edge.from.clone())
            .is_some()
        {
            return Err(Error::invalid(
                ErrorCode::DuplicateInput,
                Some(&edge.to.node),
                Some(&edge.to.port),
                "an input may have only one connection",
            ));
        }
        *degrees.get_mut(&edge.to.node).unwrap() += 1;
        outgoing
            .entry(edge.from.node.clone())
            .or_default()
            .push(edge.to.node.clone());
    }
    let mut ready: BTreeSet<String> = degrees
        .iter()
        .filter(|(_, degree)| **degree == 0)
        .map(|(id, _)| id.clone())
        .collect();
    let mut order = vec![];
    while let Some(id) = ready.pop_first() {
        order.push(id.clone());
        for target in outgoing.get(&id).into_iter().flatten() {
            let degree = degrees.get_mut(target).unwrap();
            *degree -= 1;
            if *degree == 0 {
                ready.insert(target.clone());
            }
        }
    }
    if order.len() != nodes.len() {
        let unresolved: Vec<_> = degrees
            .iter()
            .filter(|(_, d)| **d > 0)
            .map(|(id, _)| id.as_str())
            .collect();
        return Err(Error::invalid(
            ErrorCode::Cycle,
            unresolved.first().copied(),
            None,
            format!(
                "dependency cycle; unresolved nodes: {}",
                unresolved.join(", ")
            ),
        ));
    }
    let mut reachable = BTreeSet::new();
    let mut pending = vec![outputs[0].clone()];
    while let Some(id) = pending.pop() {
        if !reachable.insert(id.clone()) {
            continue;
        }
        if matches!(nodes[&id].operation, NodeOp::IndexContext) {
            let has_index = incoming.contains_key(&PortRef::new(&id, "index"));
            let has_count = incoming.contains_key(&PortRef::new(&id, "count"));
            if has_index != has_count {
                return Err(Error::invalid(
                    ErrorCode::MissingInput,
                    Some(&id),
                    Some(if has_index { "count" } else { "index" }),
                    "repeat index and count must be connected together",
                ));
            }
        }
        for port in ports[&id].inputs.keys() {
            // Incomplete nodes outside this output's dependency chain are drafts.
            // Structural, value, edge and cycle validation above still covers them.
            if let Some(source) = incoming.get(&PortRef::new(&id, port)) {
                pending.push(source.node.clone());
            } else if !nodes[&id].input_defaults.contains_key(port)
                && !(port=="path" && optional_path(&nodes[&id].operation))
                && !matches!((&nodes[&id].operation,port.as_str()),(NodeOp::InstanceTransform,"opacity" | "replace_color"))
                && !matches!((&nodes[&id].operation, port.as_str()), (NodeOp::Timeline { .. } | NodeOp::TimeControl { .. }, "time"))
            {
                return Err(Error::invalid(
                    ErrorCode::MissingInput,
                    Some(&id),
                    Some(port),
                    "required input is not connected",
                ));
            }
        }
    }
    Ok(ValidationReport {
        topological_order: order.clone(),
        output_node: outputs.remove(0),
        reachable_nodes: order
            .iter()
            .filter(|id| reachable.contains(*id))
            .cloned()
            .collect(),
        unused_nodes: order
            .into_iter()
            .filter(|id| !reachable.contains(id))
            .collect(),
        parameter_slots,
    })
}

pub fn compile(document: &GraphDocument, options: &CompileOptions) -> Result<CompiledGraph> {
    compile_mode(document, options, false, None)
}

/// Editable runtime path. Numeric literals, input defaults and CPU-folded
/// results are private data; the ordinary compile API remains a baked oracle.
pub fn compile_editable(
    document: &GraphDocument,
    options: &CompileOptions,
) -> Result<CompiledGraph> {
    compile_mode(document, options, true, None)
}

pub(crate) fn compile_mode(
    document: &GraphDocument,
    options: &CompileOptions,
    editable: bool,
    cache: Option<&mut crate::EditableCompiler>,
) -> Result<CompiledGraph> {
    if crate::groups::structured(document) {
        let flat = crate::groups::flatten(document, options)?;
        let plan =
            validate_root(&flat.document, options, None).map_err(|error| flat.describe(error))?;
        return compile_plan(&flat.document, options, &plan, None, editable, cache)
            .map_err(|error| flat.describe(error));
    }
    let plan = validate(document, options)?;
    compile_plan(document, options, &plan, None, editable, cache)
}

/// Compile a typed diagnostic view of one output and its dependencies. This does
/// not alter the source document, permanent output or normal export contract.
pub fn compile_preview(
    document: &GraphDocument,
    options: &CompileOptions,
    target: &PortRef,
) -> Result<CompiledGraph> {
    compile_preview_mode(document, options, target, false, None)
}

pub fn compile_preview_editable(
    document: &GraphDocument,
    options: &CompileOptions,
    target: &PortRef,
) -> Result<CompiledGraph> {
    compile_preview_mode(document, options, target, true, None)
}

pub(crate) fn compile_preview_mode(
    document: &GraphDocument,
    options: &CompileOptions,
    target: &PortRef,
    editable: bool,
    cache: Option<&mut crate::EditableCompiler>,
) -> Result<CompiledGraph> {
    if crate::groups::structured(document) {
        let flat = crate::groups::flatten(document, options)?;
        let target = flat.resolve(target)?;
        return compile_preview_mode(&flat.document, options, &target, editable, cache)
            .map_err(|error| flat.describe(error));
    }
    if document.nodes.len() > options.max_nodes
        || document.connections.len() > options.max_connections
    {
        return Err(Error::invalid(
            ErrorCode::Budget,
            None,
            None,
            "source graph exceeds preview budget",
        ));
    }
    let mut keep = BTreeSet::new();
    let mut pending = vec![target.node.clone()];
    while let Some(id) = pending.pop() {
        if keep.insert(id.clone()) {
            pending.extend(
                document
                    .connections
                    .iter()
                    .filter(|edge| edge.to.node == id)
                    .map(|edge| edge.from.node.clone()),
            );
        }
    }
    let mut view = document.clone();
    view.nodes.retain(|node| keep.contains(&node.id));
    view.connections
        .retain(|edge| keep.contains(&edge.from.node) && keep.contains(&edge.to.node));
    let plan = validate_root(&view, options, Some(target))?;
    compile_plan(&view, options, &plan, Some(target), editable, cache)
}

fn optional_path(op:&NodeOp)->bool {
    matches!(op,NodeOp::InstanceSpline { .. } | NodeOp::InstancePath | NodeOp::InstancePathField { .. } | NodeOp::PathShape { .. })
}

#[path = "collision.rs"]
mod collision;
#[path = "stages.rs"]
mod stages;
#[path = "filters.rs"]
mod filters;
const HALF_PASS: &str = "const ng_render_divisor:u32=2u;\n";
const QUARTER_PASS: &str = "const ng_render_divisor:u32=4u;\n";

pub fn image_pass_divisor(source: &[u8]) -> u32 {
    if source.starts_with(HALF_PASS.as_bytes()) { 2 }
    else if source.starts_with(QUARTER_PASS.as_bytes()) { 4 }
    else { 1 }
}

fn compile_plan(
    document: &GraphDocument,
    options: &CompileOptions,
    plan: &ValidationReport,
    target: Option<&PortRef>,
    editable: bool,
    cache: Option<&mut crate::EditableCompiler>,
) -> Result<CompiledGraph> {
    if document.nodes.iter().any(|n| stages::boundary(&n.operation) && plan.reachable_nodes.contains(&n.id)) {
        return stages::compile(document,options,plan,target);
    }
    compile_stage(document,options,plan,target,editable,cache,None)
}

fn compile_stage(
    document: &GraphDocument,
    options: &CompileOptions,
    plan: &ValidationReport,
    target: Option<&PortRef>,
    editable: bool,
    cache: Option<&mut crate::EditableCompiler>,
    stage: Option<&stages::Stage>,
) -> Result<CompiledGraph> {
    let mut manifest = make_manifest(document, options)?;
    let mut builder = Builder::new(document, plan, editable);
    let nodes: BTreeMap<_, _> = document.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    if let Some(target) = target {
        builder.code.push_str(&format!("    // preview {}.{}\n", target.node, target.port));
    }
    let root = target.map_or(plan.output_node.as_str(), |target| target.node.as_str());
    let emission = crate::compiler_order::emission_order(document,stage.map_or(root, |s| s.root));
    let mut scoped = BTreeSet::new();
    let mut splines = Vec::new();
    for id in stage.map_or(&emission[..], |s| s.order) {
        if optional_path(&nodes[id.as_str()].operation) && builder.incoming.contains_key(&PortRef::new(id,"path")) {continue;}
        if matches!(nodes[id.as_str()].operation, NodeOp::InstancePathField { .. } | NodeOp::PathShape { .. } | NodeOp::PathInput { .. } | NodeOp::InstanceSpline { .. }) {
            builder.path_rows.insert(id.clone(),splines.len()*2);
            splines.push(&nodes[id.as_str()].operation);
        }
    }
    for id in stage.map_or(&emission[..], |s| s.order) {
        if !optional_path(&nodes[id.as_str()].operation) {continue;}
        if let Some(path)=builder.incoming.get(&PortRef::new(id,"path")) {
            if !matches!(nodes[path.node.as_str()].operation,NodeOp::PathInput { .. }) {
                return Err(Error::invalid(ErrorCode::TypeMismatch,Some(id),Some("path"),"expected a host path input"));
            }
            let row=*builder.path_rows.get(&path.node).ok_or_else(||Error::invalid(ErrorCode::MissingInput,Some(id),Some("path"),"path input outside this pass"))?;
            builder.path_rows.insert(id.clone(),row);
        }
    }
    let mut local = BTreeSet::new();
    let mut scoped_paths = BTreeSet::new();
    let mut dense_paths = BTreeSet::new();
    let mut instance_kernel = None;
    let mut dynamics_kernel = None;
    let mut global_blocks = Vec::new();
    let has_dynamics = emission.iter().any(|id| matches!(nodes[id.as_str()].operation, NodeOp::InstanceCollision | NodeOp::InstanceBounds | NodeOp::InstanceHistory { .. }));
    let mut expanded = 0;
    for id in &emission {
        let node = nodes[id.as_str()];
        let block_start = builder.code.len();
        let mut dependent = !scoped.is_empty() && document.connections.iter().any(|e| e.to.node == *id && scoped.contains(&e.from.node));
        if matches!(node.operation,NodeOp::PathCoverage { .. } | NodeOp::PathSample | NodeOp::PathDeform { .. } | NodeOp::InstanceAlongPath) {
            let path=&builder.incoming[&PortRef::new(id,"path")].node;
            let deform=matches!(node.operation,NodeOp::PathDeform { .. });
            if matches!(nodes[path.as_str()].operation,NodeOp::PathShape { .. } | NodeOp::PathInput { .. }) {
                if deform {dense_paths.insert(builder.path_rows[path]);}
            } else if deform || !matches!(nodes[path.as_str()].operation,NodeOp::PathDeform { .. }) {
                return Err(Error::invalid(ErrorCode::TypeMismatch,Some(id),Some("path"),"connect a path shape directly; sampling also accepts a deformed path"));
            }
            dependent |= scoped_paths.contains(path);
        }
        if dependent && matches!(node.operation,NodeOp::PathShape { .. } | NodeOp::PathDeform { .. }) {
            scoped_paths.insert(id.clone());
        }
        let uses_local = !local.is_empty() && document.connections.iter().any(|e| e.to.node == *id && local.contains(&e.from.node));
        if matches!(node.operation,NodeOp::InstanceText { .. }) {
            if uses_local || document.connections.iter().any(|e|e.to.node==*id && e.to.port!="glyph" && scoped.contains(&e.from.node)) {
                return Err(Error::invalid(ErrorCode::TypeMismatch,Some(id),None,"use an effector for per-instance text transforms"));
            }
            builder.emit(node)?;
        } else if matches!(node.operation,NodeOp::ShapeMerge | NodeOp::ShapeSelect | NodeOp::ShapeTransform | NodeOp::PathShape { .. } | NodeOp::ShapeList { .. } | NodeOp::PathDeform { .. }) {
            if uses_local {
                return Err(Error::invalid(ErrorCode::TypeMismatch,Some(id),None,"shape placement cannot depend on its own local coordinates"));
            }
            builder.emit(node)?;
        } else if matches!(node.operation, NodeOp::InstanceSurface) {
            if document.connections.iter().any(|e| e.to.node == *id && e.to.port != "color" && scoped.contains(&e.from.node)) {
                return Err(Error::invalid(ErrorCode::TypeMismatch,Some(id),None,"surface size must be independent of instance coordinates"));
            }
            builder.emit(node)?;
        } else if matches!(node.operation, NodeOp::InstanceFieldPreview) {
            if uses_local || scoped.contains(&builder.incoming.get(&PortRef::new(id,"grid")).map(|r|r.node.clone()).unwrap_or_default()) {
                return Err(Error::invalid(ErrorCode::TypeMismatch,Some(id),None,"preview needs a fixed grid and a field independent of local material coordinates"));
            }
            let chain=crate::compiler_order::instance_order(document,id);
            let field_nodes=chain.iter().filter(|name| scoped.contains(*name));
            expanded+=field_nodes.clone().count();
            if expanded>HARD_MAX_NODES {return Err(Error::invalid(ErrorCode::Budget,Some(id),None,"field preview exceeds node budget"));}
            let grid=builder.input(id,"grid").expr;
            let result=format!("ng_preview{}",builder.values);
            builder.code.push_str(&format!("    var {result}=0.0;\n    {{\n        let dims=clamp(round({grid}),vec2<f32>(1.0),vec2<f32>(256.0));\n        let cell=clamp(floor(p/fx.size.xy*dims),vec2<f32>(0.0),dims-vec2<f32>(1.0));\n        let ng_i=u32(cell.y*dims.x+cell.x);\n        let ng_current=ng_new_instance(ng_shape(vec2<f32>(0.0),0.0,vec4<f32>(1.0)),p,vec2<f32>(0.0),dims.x,dims.x*dims.y,0.0,vec2<f32>(1.0));\n"));
            builder.code.push_str("        let ng_info=vec4<f32>(cell.y,0.0,0.0,0.0);\n        let ng_alphabet=1.0;\n");
            let outer=std::mem::take(&mut builder.cache);
            let original=builder.symbols.clone();
            for name in field_nodes { builder.emit(nodes[name.as_str()])?; }
            let weight=builder.input(id,"field").expr;
            builder.code.push_str(&format!("        {result}=clamp({weight},0.0,1.0);\n    }}\n"));
            builder.symbols=original;
            builder.cache=outer;
            builder.put(node,"color",ValueType::Color,format!("vec4<f32>(vec3<f32>({result}),1.0)"),None,false);
        } else if matches!(node.operation, NodeOp::InstanceRender | NodeOp::InstanceRead) {
            let reading=matches!(node.operation,NodeOp::InstanceRead);
            if reading && builder.incoming.get(&PortRef::new(id,"index")).is_some_and(|r|scoped.contains(&r.node)){
                return Err(Error::invalid(ErrorCode::TypeMismatch,Some(id),Some("index"),"use an index outside the instance context"));
            }
            let mut source=id.as_str();
            let mut links=None;
            let mut collision = None;
            let mut history = None;
            let mut transformed = false;
            loop {
                source=&nodes[builder.incoming[&PortRef::new(source,"instances")].node.as_str()].id;
                match nodes[source].operation {
                    NodeOp::InstanceTransform | NodeOp::InstanceMorph=>transformed=true,
                    NodeOp::InstanceHistory { ref mode } if history.is_none() && !transformed => {
                        if mode == "trail" && collision.is_some() {
                            return Err(Error::invalid(ErrorCode::InvalidValue,Some(source),None,"拖尾和碰撞不能串联，惯性或弹性跟随可接入碰撞"));
                        }
                        history = Some((source, mode.as_str()));
                    }
                    NodeOp::InstanceHistory { .. } => return Err(Error::invalid(ErrorCode::InvalidValue,Some(source),None,"请在实例变换与重映射后接入一次实例历史")),
                    NodeOp::InstanceCollision | NodeOp::InstanceBounds if collision.is_none() && history.is_none() && !transformed => collision=Some(source),
                    NodeOp::InstanceCollision | NodeOp::InstanceBounds => return Err(Error::invalid(ErrorCode::InvalidValue,Some(source),None,"请在所有实例变换和重映射后接入一次实例碰撞")),
                    NodeOp::InstanceConnect if links.is_none()=>links=Some(source),
                    NodeOp::InstanceConnect=>return Err(Error::invalid(ErrorCode::InvalidValue,Some(source),None,"use one connection node per instance chain")),
                    _=>break,
                }
            }
            let (shape,info,alphabet_len,limit,current)=builder.placement(&nodes,source);
            let globals_end = builder.code.len();
            let trail = matches!(history,Some((_, "trail"))) && !reading;
            let chain=crate::compiler_order::instance_order(document,id);
            let acc=format!("ng_acc{}",builder.values);
            let fallback=if info.is_empty() {"        let ng_info=vec4<f32>(0.0);\n"} else {""};
            if reading {
                let idx=builder.input(id,"index").expr;
                builder.code.push_str(&format!("    var {acc}:ng_instance;\n    {{\n        let ng_index_source=u32(clamp(floor({idx}),0.0,max(0.0,{limit}-1.0)));\n"));
            }else{
                if links.is_some(){
                    builder.code.push_str(&format!("    var {acc}_lines=vec4<f32>(0.0);\n    var {acc}_first=vec2<f32>(0.0);\n    var {acc}_prev=vec2<f32>(0.0);\n"));
                }
                builder.code.push_str(&format!("    var {acc}=vec4<f32>(0.0);\n"));
                if trail {
                    builder.code.push_str("    for(var ng_echo=0u;ng_echo<8u;ng_echo=ng_echo+1u){\n        let ng_age=7u-ng_echo;\n");
                }
                builder.code.push_str(&format!("    for(var ng_cursor=0u;ng_cursor<256u;ng_cursor=ng_cursor+1u){{\n        if f32(ng_cursor)>={limit} {{break;}}\n        let ng_index_source=ng_cursor;\n"));
            }
            let setup_start = builder.code.len();
            let mut goals=BTreeMap::new();
            for name in chain.iter().filter(|n|matches!(nodes[n.as_str()].operation,NodeOp::InstanceMorph)){
                let target=&nodes[builder.incoming[&PortRef::new(name,"target")].node.as_str()].id;
                if scoped.contains(target){
                    return Err(Error::invalid(ErrorCode::TypeMismatch,Some(name),Some("target"),"connect an unmodified distribution to target"));
                }
                let (_,setup,_,count,pose)=builder.placement(&nodes,target);
                let goal=format!("{acc}_goal{}",goals.len());
                builder.code.push_str(&format!("        var {goal}:ng_instance;\n        {{\n            let ng_i=u32(round(f32(ng_index_source)*max(0.0,{count}-1.0)/max(1.0,{limit}-1.0)));\n{setup}            {goal}={pose};\n        }}\n"));
                goals.insert(name,goal);
            }
            builder.code.push_str(&format!("        let ng_i=ng_index_source;\n{info}{fallback}        let ng_alphabet={alphabet_len}.0;\n        let ng_current={current};\n"));
            let outer = std::mem::take(&mut builder.cache);
            let original = builder.symbols.clone();
            builder.symbols.get_mut(&PortRef::new(source,"instances")).unwrap().expr = "ng_current".into();
            expanded += chain.iter().filter(|name| scoped.contains(*name)).count();
            if expanded > HARD_MAX_NODES {
                return Err(Error::invalid(ErrorCode::Budget,Some(id),None,"instance branches exceed the compiled node budget"));
            }
            for name in chain.iter().filter(|name| scoped.contains(*name) && !local.contains(*name)) {
                if let Some(goal)=goals.get(name){
                    let from=builder.input(name,"instances").expr;
                    let t=builder.input(name,"progress").expr;
                    builder.put(nodes[name.as_str()],"instances",ValueType::Instances,format!("ng_morph({from},{goal},{t})"),None,false);
                }else{builder.emit(nodes[name.as_str()])?;}
            }
            let item = builder.input(id, "instances").expr;
            let setup_end = builder.code.len();
            let item = if let Some(name) = collision.or(history.map(|h|h.0)) {
                let key = (collision, history);
                if let Some((previous, _)) = &dynamics_kernel {
                    if *previous != key {
                        return Err(Error::invalid(ErrorCode::InvalidValue,Some(name),None,"每张图支持一组历史与碰撞实例，请共享给读取、连线和渲染"));
                    }
                } else {
                    for control in [collision,history.map(|h|h.0)].into_iter().flatten() {
                        if document.connections.iter().any(|e| e.to.node == control && e.to.port != "instances" && scoped.contains(&e.from.node)) {
                            return Err(Error::invalid(ErrorCode::TypeMismatch,Some(control),None,"历史与碰撞参数须由所有实例共享"));
                        }
                    }
                    let bounds=collision.is_some_and(|n|matches!(nodes[n].operation,NodeOp::InstanceBounds));
                    let controls=collision.map(|n|if bounds {
                        [builder.input(n,"gap").expr,builder.input(n,"strength").expr,"0.0".into(),"0.0".into()]
                    }else{["radius","strength","range","force"].map(|p|builder.input(n,p).expr)});
                    let replay = history.map(|(n,mode)| (mode, ["samples","interval","decay","strength"].map(|p|builder.input(n,p).expr)));
                    let globals: Vec<&str> = global_blocks.iter().map(|range: &std::ops::Range<usize>| &builder.code[range.clone()]).collect();
                    let kernel = collision::kernel(name, &globals, &builder.code[setup_start..setup_end], &item, &limit, controls, bounds, replay)?;
                    dynamics_kernel = Some((key, kernel));
                }
                if trail {
                    builder.code.push_str("        let ng_contact=ng_instance_fetch(ng_index_source+256u*ng_age);\n        if ng_age>0u && ng_contact.opacity<=0.0 {continue;}\n");
                } else {
                    builder.code.push_str("        let ng_contact=ng_instance_fetch(ng_index_source);\n");
                }
                "ng_contact".to_owned()
            } else { item };
            if reading {
                builder.code.push_str(&format!("        {acc}={item};\n    }}\n"));
                builder.symbols=original;
                builder.cache=outer;
                for (port,ty,expr) in [
                    ("position",ValueType::Vec2,format!("{acc}.center")),
                    ("rotation",ValueType::Float,format!("degrees({acc}.angle)")),
                    ("scale",ValueType::Vec2,format!("{acc}.scale")),
                    ("count",ValueType::Float,format!("{acc}.count")),
                    ("color",ValueType::Color,format!("ng_from_straight(vec4<f32>({acc}.shape.color.rgb*(1.0-{acc}.overlay.a)+{acc}.overlay.rgb,{acc}.shape.color.a*{acc}.opacity))")),
                ]{builder.put(node,port,ty,expr,None,false);}
                continue;
            }
            if let Some(link)=links {
                if trail { builder.code.push_str("        if ng_age==0u {\n"); }
                let [width,limit_distance,closed,color]=["width","limit","closed","color"].map(|p|builder.input(link,p).expr);
                builder.code.push_str(&format!(r#"
        let link_center={item}.center;
        let link_color=ng_to_straight({color});
        if ng_i==0u {{ {acc}_first=link_center; }} else {{
            {acc}_lines=ng_link(p,{acc}_prev,link_center,{width},{limit_distance},link_color,{acc}_lines);
        }}
        if {closed} && ng_i>1u && f32(ng_i)+1.0>={limit} {{
            {acc}_lines=ng_link(p,link_center,{acc}_first,{width},{limit_distance},link_color,{acc}_lines);
        }}
        {acc}_prev=link_center;
"#));
                if trail { builder.code.push_str("        }\n"); }
            }
            if matches!(nodes[shape.as_str()].operation, NodeOp::ShapeMerge | NodeOp::ShapeSelect | NodeOp::ShapeTransform | NodeOp::PathShape { .. } | NodeOp::PathInput { .. } | NodeOp::ShapeList { .. } | NodeOp::PathDeform { .. }) {
                builder.code.push_str(&format!("        let child_p=ng_local_point({item},p);\n        let child_s=min(abs({item}.scale.x),abs({item}.scale.y));\n        if child_s<0.00001 {{continue;}}\n        let child_tint={item}.shape.color;\n"));
                builder.code.push_str(&format!("        let isolate={item}.opacity<1.0 || {item}.overlay.a>0.0;\n        var child_color=select({acc},vec4<f32>(0.0),isolate);\n"));
                builder.draw_shape(&nodes, &local, &shape, "child_color", "child_p", "child_s", &mut expanded, 0)?;
                builder.code.push_str(&format!("        {acc}=select(child_color,ng_over_instance({item},child_color,{acc}),isolate);\n    }}\n"));
            } else {
            let material = match nodes[shape.as_str()].operation {
                NodeOp::InstanceText {ref image,ref text,ref unit,ref alphabet,..} => {
                    let count=crate::text::instance_count(text,unit,alphabet).unwrap();
                    let glyph=builder.input(&shape,"glyph").expr;
                    let atlas=&document.images[image];
                    let (w,h)=(atlas.width(),atlas.height());
                    builder.code.push_str(&format!(r#"
        let ng_pick=select({count}+i32(floor(max(0.0,{glyph})))%i32(ng_alphabet),ng_char,{glyph}<0.0);
        let ng_bounds=vec2<f32>(ng_meta_{image}(ng_pick,1).x,176.0);
        let ng_q=ng_local_point({item},p)*(96.0/max(ng_em,0.0001))+ng_bounds*0.5;
        if ng_em<=0.0 || any(ng_q<vec2<f32>(0.5)) || any(ng_q>ng_bounds-vec2<f32>(0.5)) {{continue;}}
        let ng_alpha=ng_image_{image}((ng_meta_{image}(ng_pick,0)+ng_q)/vec2<f32>({w}.0,{h}.0)).a;
        let ng_size=abs({item}.scale);
        let ng_dist=ng_glyph_distance(ng_alpha,ng_em)*min(ng_size.x,ng_size.y);
        var ng_letter={item};
        ng_letter.shape.extent=ng_bounds*(ng_em/192.0);
"#));
                    builder.samples+=6;
                    "vec4<f32>(1.0,1.0,1.0,1.0-smoothstep(-0.55,0.55,ng_dist))".into()
                }
                NodeOp::InstanceSurface | NodeOp::InstanceImage => {
                    builder.code.push_str(&format!("        if ng_outside({item},p) {{continue;}}\n"));
                    builder.code.push_str(&format!("        let ng_local=ng_local_point({item},p);\n        let ng_uv=ng_local/(2.0*max(abs({item}.shape.extent),vec2<f32>(0.00001)))+vec2<f32>(0.5);\n"));
                    for name in chain.iter().filter(|name| local.contains(*name)) {
                        builder.emit(nodes[name.as_str()])?;
                    }
                    let pixel = if matches!(nodes[shape.as_str()].operation,NodeOp::InstanceImage) {
                        let image = builder.input(&shape,"image").image.unwrap();
                        builder.samples += if matches!(image, ImageHandle::Resource { .. }) {4} else {1};
                        image.sample("clamp(ng_uv,vec2<f32>(0.0),vec2<f32>(1.0))",SampleCoordinates::Uv)
                    } else { builder.input(&shape,"color").expr };
                    format!("ng_to_straight({pixel})")
                }
                _ => "vec4<f32>(1.0)".into(),
            };
            let item=if info.is_empty(){item.as_str()}else{"ng_letter"};
            builder.code.push_str(&format!("        {acc}=ng_draw({item},p,{acc},{material});\n    }}\n"));
            }
            if trail { builder.code.push_str("    }\n"); }
            if !has_dynamics && !editable && target.is_none() && instance_kernel.is_none() && cache.is_none() {
                let globals = &builder.code[..globals_end];
                let setup = &builder.code[setup_start..setup_end];
                let draw = &builder.code[setup_end..];
                let identifiers = |c: char| !c.is_ascii_alphanumeric() && c != '_';
                let pixel_dependent = globals.split(identifiers).chain(setup.split(identifiers))
                    .any(|s| matches!(s, "p" | "dpdx" | "dpdy" | "fwidth" | "discard" | "textureSample"));
                let draw_inputs: BTreeSet<_> = draw.split(identifiers).collect();
                let shared = setup.lines().filter_map(|line| line.trim().strip_prefix("let "))
                    .filter_map(|decl| decl.split(identifiers).next())
                    .any(|name| name != item && !matches!(name, "ng_i" | "ng_char" | "ng_em" | "ng_alphabet")
                        && draw_inputs.contains(name));
                if !pixel_dependent && !shared && !globals.contains('{') && !globals.contains("var ") {
                    let kernel = format!("fn ng_instance_eval(ng_index_source:u32)->ng_instance{{\n{globals}    if f32(ng_index_source)>={limit} {{return ng_instance();}}\n{setup}    return {item};\n}}\n{}\n", shader::INSTANCE_FETCH);
                    let mut fetch = "        let ng_i=ng_index_source;\n".to_owned();
                    if !info.is_empty() {
                        fetch.push_str(&format!("{info}        let ng_alphabet={alphabet_len}.0;\n"));
                    }
                    fetch.push_str(&format!("        let {item}=ng_instance_fetch(ng_index_source);\n"));
                    let grid = matches!(nodes[source].operation, NodeOp::InstanceGrid);
                    let mut work = shader::InstanceWorkload { count: 0, parameter: None, grid, weight: 1 };
                    for name in &chain {
                        work.weight += match nodes[name.as_str()].operation {
                            NodeOp::InstanceNoise | NodeOp::InstanceLayer { .. } | NodeOp::InstancePathField { .. } => 3,
                            NodeOp::InstanceTransform | NodeOp::InstanceMorph => 1,
                            _ => 0,
                        };
                    }
                    if let NodeOp::InstanceText { text, unit, alphabet, .. } = &nodes[source].operation {
                        work.count = crate::text::instance_count(text, unit, alphabet).unwrap() as u32;
                    } else {
                        let port = if grid { "grid" } else { "copies" };
                        if let Some(value) = builder.input(source, port).constant {
                            let size = |n: f32| n.round_ties_even().clamp(1., 256.) as u32;
                            work.count = (size(value[0]) * if grid { size(value[1]) } else { 1 }).min(256);
                        } else if let Some(from) = builder.incoming.get(&PortRef::new(source, port)) {
                            if let NodeOp::Parameter { parameter } = &nodes[from.node.as_str()].operation {
                                work.parameter = Some(builder.slots[parameter] as u32);
                            }
                        }
                    }
                    instance_kernel = Some((setup_start..setup_end, work.declaration() + &kernel, fetch));
                }
            }
            builder.symbols = original;
            builder.cache = outer;
            if links.is_some(){builder.code.push_str(&format!("    {acc}={acc}+{acc}_lines*(1.0-{acc}.a);\n"));}
            let result = if document.alpha_mode == AlphaMode::Premultiplied { acc } else { format!("vec4<f32>({acc}.rgb/max({acc}.a,1.0e-8),{acc}.a)") };
            builder.put(node,"color",ValueType::Color,result,None,false);
        } else if matches!(node.operation,NodeOp::InstanceLocal | NodeOp::InstanceContext | NodeOp::InstanceWave | NodeOp::InstanceRadial |
            NodeOp::InstanceSelector { .. } | NodeOp::CharacterContext | NodeOp::CharacterReplace { .. } |
            NodeOp::InstanceLinear | NodeOp::InstanceNoise | NodeOp::InstanceRandom | NodeOp::InstanceLayer { .. } |
            NodeOp::InstancePathField { .. } | NodeOp::InstanceSdf | NodeOp::InstanceTransform | NodeOp::InstanceConnect | NodeOp::InstanceCollision | NodeOp::InstanceBounds | NodeOp::InstanceHistory { .. } | NodeOp::InstanceMorph) || dependent {
            if uses_local && matches!(node.operation,NodeOp::InstanceTransform | NodeOp::InstanceConnect | NodeOp::InstanceCollision | NodeOp::InstanceBounds | NodeOp::InstanceHistory { .. } | NodeOp::InstanceMorph) {
                return Err(Error::invalid(ErrorCode::TypeMismatch,Some(id),None,"local coordinates cannot drive the transform that defines them"));
            }
            if uses_local || matches!(node.operation,NodeOp::InstanceLocal) { local.insert(id.clone()); }
            if matches!(node.operation,NodeOp::InstanceGrid | NodeOp::InstancePath | NodeOp::InstanceAlongPath | NodeOp::InstanceSpline { .. } | NodeOp::InstanceRing | NodeOp::ColorOutput) || target.is_some_and(|t| t.node == *id) {
                return Err(Error::invalid(ErrorCode::TypeMismatch,Some(id),None,"instance context requires an effector followed by an instance renderer"));
            }
            scoped.insert(id.clone());
        } else if !stage.is_some_and(|s| s.cut && s.root==id) {
            builder.emit(node)?;
        }
        if has_dynamics && builder.code.len() > block_start && !matches!(node.operation,NodeOp::InstanceRender | NodeOp::InstanceFieldPreview) {
            global_blocks.push(block_start..builder.code.len());
        }
    }
    let output = if let Some(s) = stage.filter(|s| s.cut) {
        s.result(&mut builder,nodes[s.root])?
    } else if let Some(target) = target {
        let symbol = &builder.symbols[target];
        let ty = node_ports(nodes[target.node.as_str()], &document.public_parameters)?.outputs
            [&target.port];
        match ty {
            ValueType::Shape | ValueType::Field | ValueType::Instances => return Err(Error::invalid(ErrorCode::UnsupportedNode, Some(&target.node), None, "preview the rendered instances output")),
            ValueType::Color => symbol.expr.clone(),
            ValueType::Float => format!("ng_from_straight(vec4<f32>(vec3<f32>(clamp({},0.0,1.0)),1.0))", symbol.expr),
            ValueType::Vec2 => format!("ng_from_straight(vec4<f32>({},0.0,1.0))", symbol.expr),
            ValueType::Vec3 => format!("ng_from_straight(vec4<f32>({},1.0))", symbol.expr),
            ValueType::Bool => format!("ng_from_straight(vec4<f32>(vec3<f32>(select(0.0,1.0,{})),1.0))", symbol.expr),
            ValueType::DistancePixels => format!("ng_from_straight(vec4<f32>(vec3<f32>(clamp(0.5+{}/max(max(fx.size.x,fx.size.y),1.0),0.0,1.0)),1.0))", symbol.expr),
            ValueType::Image => {
                builder.samples += 1;
                let image = symbol.image.as_ref().expect("validated image symbol");
                if matches!(image, ImageHandle::Resource { .. }) { builder.samples += 3; }
                match image {
                    ImageHandle::Host(_) => image.sample("p", SampleCoordinates::Pixels),
                    ImageHandle::Resource { .. } => image.sample("(p/fx.size.xy)", SampleCoordinates::Uv),
                }
            }
        }
    } else {
        builder.input(&plan.output_node, "color").expr
    };
    let mut support = helpers(document.alpha_mode);
    let used = |f: fn(&NodeOp) -> bool| plan.reachable_nodes.iter().any(|id| f(&nodes[id.as_str()].operation));
    if used(|op| matches!(op,NodeOp::InstanceRead | NodeOp::InstanceRender | NodeOp::InstanceFieldPreview | NodeOp::InstanceShape | NodeOp::InstanceRing | NodeOp::InstanceGrid | NodeOp::InstanceText { .. } | NodeOp::PathShape { .. } | NodeOp::PathInput { .. })) {
        support.push_str(r#"
struct ng_shape { extent:vec2<f32>, radius:f32, color:vec4<f32> }
struct ng_instance { shape:ng_shape, center:vec2<f32>, step_xy:vec2<f32>, columns:f32, count:f32, angle:f32, scale:vec2<f32>, opacity:f32, overlay:vec4<f32> }
fn ng_new_instance(shape:ng_shape,center:vec2<f32>,step_xy:vec2<f32>,columns:f32,count:f32,angle:f32,scale:vec2<f32>)->ng_instance{
    return ng_instance(shape,center,step_xy,columns,count,angle,scale,1.0,vec4<f32>(0.0));
}
fn ng_over_instance(item:ng_instance,src:vec4<f32>,dst:vec4<f32>)->vec4<f32>{
    let rgb=src.rgb*(1.0-item.overlay.a)+item.overlay.rgb*src.a;
    let layer=vec4<f32>(rgb,src.a)*item.opacity;
    return layer+dst*(1.0-layer.a);
}
fn ng_text_at(base:ng_instance,shift:vec2<f32>,info:vec4<f32>)->ng_instance{
    var item=base;
    item.center=base.center+shift;
    item.shape.extent=info.yz*0.5;
    return item;
}
fn ng_at(base:ng_instance,idx:f32)->ng_instance{
    var item=base;
    if base.columns>0.0 {
        let row=floor(idx/base.columns);
        let cell=vec2<f32>(idx-row*base.columns,row);
        item.center=base.center+(cell-0.5*(vec2<f32>(base.columns,ceil(base.count/base.columns))-vec2<f32>(1.0)))*base.step_xy;
    }else{
        let a=base.step_xy.y+idx*6.28318530718/base.count;
        item.center=base.center+base.step_xy.x*vec2<f32>(cos(a),sin(a));
    }
    return item;
}
fn ng_effect(base:ng_instance,w:f32,shift:vec2<f32>,angle:f32,scale:vec2<f32>,tint:vec4<f32>,amount:f32,opacity:f32,replace_color:bool)->ng_instance{
    var item=base;
    item.center=base.center+w*shift;
    item.angle=base.angle+w*radians(angle);
    item.scale=base.scale*mix(vec2<f32>(1.0),scale,w);
    let weight=clamp(w*amount,0.0,1.0);
    item.opacity=base.opacity*mix(1.0,clamp(opacity,0.0,1.0),clamp(w,0.0,1.0));
    if replace_color {
        item.overlay=mix(base.overlay,vec4<f32>(tint.rgb,1.0),weight*clamp(tint.a,0.0,1.0));
    } else {
        item.shape.color=mix(base.shape.color,tint,weight);
    }
    return item;
}
fn ng_local_point(item:ng_instance,p:vec2<f32>)->vec2<f32>{
    let v=p-item.center;
    let c=cos(item.angle);
    let s=sin(item.angle);
    return vec2<f32>(c*v.x+s*v.y,c*v.y-s*v.x)*sign(item.scale)/max(abs(item.scale),vec2<f32>(0.00001));
}
fn ng_outside(item:ng_instance,p:vec2<f32>)->bool{
    let size=abs(item.scale);
    let v=p-item.center;
    let bounds=abs(item.shape.extent)*size;
    return min(size.x,size.y)<0.00001 || dot(v,v)>dot(bounds,bounds)+2.0*length(bounds)+1.0;
}
fn ng_draw(item:ng_instance,p:vec2<f32>,dst:vec4<f32>,material:vec4<f32>)->vec4<f32>{
    if ng_outside(item,p) {return dst;}
    let size=abs(item.scale);
    let extent=abs(item.shape.extent);
    let q=ng_local_point(item,p);
    let d=ng_rounded_rect(q,extent,item.shape.radius)*min(size.x,size.y);
    let col=item.shape.color*material;
    let a=clamp(col.a,0.0,1.0)*(1.0-smoothstep(-0.65,0.65,d));
    return ng_over_instance(item,vec4<f32>(col.rgb*a,a),dst);
}
"#);
    }
    if used(|op| matches!(op,NodeOp::InstanceMorph)) {
        support.push_str(r#"
fn ng_morph(a:ng_instance,b:ng_instance,progress:f32)->ng_instance{
    var item=a;
    let t=clamp(progress,0.0,1.0);
    item.center=mix(a.center,b.center,t);
    let angle=b.angle-a.angle;
    item.angle=a.angle+atan2(sin(angle),cos(angle))*t;
    item.scale=mix(a.scale,b.scale,t);
    return item;
}
"#);
    }
    if used(|op| matches!(op,NodeOp::InstanceConnect)){
        support.push_str(r#"
fn ng_link(p:vec2<f32>,a:vec2<f32>,b:vec2<f32>,width:f32,maximum:f32,col:vec4<f32>,dst:vec4<f32>)->vec4<f32>{
    let v=b-a;
    let l=dot(v,v);
    if width<=0.0 || l<0.000001 || (maximum>0.0 && l>maximum*maximum) {return dst;}
    let d=length(p-a-v*clamp(dot(p-a,v)/l,0.0,1.0))-width*0.5;
    let alpha=clamp(col.a,0.0,1.0)*(1.0-smoothstep(-0.65,0.65,d));
    return vec4<f32>(col.rgb*alpha,alpha)+dst*(1.0-alpha);
}
"#);
    }
    if used(|op| matches!(op,NodeOp::InstancePath)) {
        support.push_str(r#"
fn ng_path_at(base:ng_instance,idx:f32,a:vec2<f32>,b:vec2<f32>,c:vec2<f32>,d:vec2<f32>,offset:f32,follow:bool)->ng_instance{
    var item=base;
    let t=fract(idx/base.count+offset);
    let u=1.0-t;
    item.center=(a*u*u*u+3.0*b*t*u*u+3.0*c*t*t*u+d*t*t*t)*fx.size.xy;
    let tangent=((b-a)*u*u+2.0*(c-b)*u*t+(d-c)*t*t)*fx.size.xy;
    if follow && dot(tangent,tangent)>1.0e-10 {item.angle=atan2(tangent.y,tangent.x);}
    return item;
}
"#);
    }
    if used(|op| matches!(op, NodeOp::Transform2D | NodeOp::Transform3D | NodeOp::Project3D | NodeOp::SdfTriangle | NodeOp::SdfPolygon)) {
        support.push_str("fn ng_rotate2(p:vec2<f32>,angle:f32)->vec2<f32>{let c=cos(angle);let s=sin(angle);return vec2<f32>(c*p.x-s*p.y,s*p.x+c*p.y);}\n");
    }
    if used(|op| matches!(op, NodeOp::Transform2D | NodeOp::Transform3D | NodeOp::Project3D)) {
        support.push_str(include_str!("transform.wgsl"));
    }
    if used(|op| matches!(op, NodeOp::Text { .. } | NodeOp::GlyphAt { .. } | NodeOp::InstanceText { .. })) {
        support.push_str(include_str!("text.wgsl"));
    }
    if used(|op| matches!(op, NodeOp::ColorRamp { .. })) {
        support.push_str(include_str!("ramp.wgsl"));
    }
    if plan.reachable_nodes.iter().any(|id| matches!(nodes[id.as_str()].operation, NodeOp::PathRepeat)) {
        support.push_str(r#"
fn ng_path_repeat(p:vec2<f32>,a:vec2<f32>,b:vec2<f32>,c:vec2<f32>,d:vec2<f32>,copies:f32,size:vec2<f32>)->vec4<f32>{
    let count=clamp(floor(copies+0.5),1.0,64.0);
    var result=vec4<f32>(a*size,0.0,count);
    var best=dot(p-result.xy,p-result.xy);
    for(var ng_repeat_step=1u;ng_repeat_step<64u;ng_repeat_step=ng_repeat_step+1u){
        let i=ng_repeat_step;
        if f32(i)<count {
            let t=f32(i)/max(count-1.0,1.0);
            let u=1.0-t;
            let point=(a*u*u*u+3.0*b*t*u*u+3.0*c*t*t*u+d*t*t*t)*size;
            let delta=p-point;
            let dist=dot(delta,delta);
            if dist<best {
                best=dist;
                result=vec4<f32>(point,f32(i),count);
            }
        }
    }
    return result;
}
"#);
    }
    if plan.reachable_nodes.iter().any(|id| matches!(nodes[id.as_str()].operation, NodeOp::Tile | NodeOp::IndexContext)) {
        support.push_str(r#"struct ng_tile_result{coordinate:vec2<f32>,cell:vec2<f32>,index:f32,count:f32,center:vec2<f32>,size:vec2<f32>,grid:vec2<f32>,}
struct ng_index_result{cell:vec2<f32>,index:f32,count:f32,progress:f32,}
fn ng_grid_count(value:vec2<f32>)->vec2<f32>{return clamp(floor(abs(value)+vec2<f32>(0.5)),vec2<f32>(1.0),vec2<f32>(4096.0));}
fn ng_index_context(cell_input:vec2<f32>,grid_input:vec2<f32>)->ng_index_result{let grid=ng_grid_count(grid_input);let cell=clamp(floor(cell_input+vec2<f32>(0.5)),vec2<f32>(0.0),grid-vec2<f32>(1.0));let count=grid.x*grid.y;let index=cell.y*grid.x+cell.x;return ng_index_result(cell,index,count,index/max(count-1.0,1.0));}
fn ng_index_repeat(index_input:f32,count_input:f32,cell_input:vec2<f32>,grid_input:vec2<f32>)->ng_index_result{let context=ng_index_context(cell_input,grid_input);let count=clamp(floor(abs(count_input)+0.5),1.0,16777216.0);let index=clamp(floor(index_input+0.5),0.0,count-1.0);return ng_index_result(context.cell,index,count,index/max(count-1.0,1.0));}
fn ng_tile(p:vec2<f32>,grid_input:vec2<f32>,size:vec2<f32>)->ng_tile_result{let grid=ng_grid_count(grid_input);let cell=clamp(floor(p/max(size,vec2<f32>(1.0e-6))*grid),vec2<f32>(0.0),grid-vec2<f32>(1.0));let center=(cell+vec2<f32>(0.5))*size/grid;let count=grid.x*grid.y;return ng_tile_result(p-center,cell,cell.y*grid.x+cell.x,count,center,size/grid,grid);}
"#);
    }
    if plan.reachable_nodes.iter().any(|id| matches!(nodes[id.as_str()].operation, NodeOp::PolarRepeat)) {
        support.push_str(r#"struct ng_polar_result{coordinate:vec2<f32>,index:f32,count:f32,}
fn ng_polar_repeat(p:vec2<f32>,center:vec2<f32>,segments_input:f32,rotation:f32)->ng_polar_result{let count=clamp(floor(abs(segments_input)+0.5),1.0,256.0);let step=6.283185307179586/count;let rotation_rad=rotation*0.017453292519943295;let delta=p-center;let radius=length(delta);let safe_x=select(delta.x,1.0,delta.x==0.0&&delta.y==0.0);let angle=select(0.0,atan2(delta.y,safe_x)-rotation_rad,radius>1.0e-6);let sector=floor((angle+3.141592653589793+step*0.5)/step);let index=ng_mod1(sector,count);let center_angle=-3.141592653589793+sector*step;let local=angle-center_angle;return ng_polar_result(center+radius*vec2<f32>(cos(local),sin(local)),index,count);}
"#);
    }
    if plan.reachable_nodes.iter().any(|id| matches!(nodes[id.as_str()].operation, NodeOp::SdfTriangle | NodeOp::SdfPolygon)) {
        support.push_str(r#"fn ng_polygon(p:vec2<f32>,radius_input:f32,sides_input:f32)->f32{let sides=clamp(floor(sides_input+0.5),3.0,64.0);let half=3.141592653589793/sides;let edge=6.283185307179586/sides;let angle=atan2(p.y,p.x);let sector=angle-floor(angle/edge+0.5)*edge;let radial=length(p);let q=radial*vec2<f32>(cos(sector),sin(sector));let radius=max(radius_input,0.0);let normal=radius*cos(half);let tangent=radius*sin(half);let a=vec2<f32>(normal,-tangent);let b=vec2<f32>(normal,tangent);let segment=b-a;let closest=a+segment*clamp(dot(q-a,segment)/max(dot(segment,segment),1.0e-12),0.0,1.0);let distance=length(q-closest);return select(distance,-distance,q.x<=normal);}
"#);
    }
    if plan.reachable_nodes.iter().any(|id| matches!(nodes[id.as_str()].operation, NodeOp::SdfArc)) {
        support.push_str(r#"fn ng_arc(p:vec2<f32>,radius_input:f32,start_input:f32,end_input:f32,width_input:f32)->f32{let radius=max(radius_input,0.0);let half_width=max(width_input,0.0)*0.5;let delta=end_input-start_input;let start=start_input*0.017453292519943295;let a=vec2<f32>(radius*cos(start),radius*sin(start));if abs(delta)<=1.0e-6{return length(p-a)-half_width;}if abs(delta)>=360.0{return abs(length(p)-radius)-half_width;}let sweep=delta-floor(delta/360.0)*360.0;let end=(start_input+sweep)*0.017453292519943295;let angle=atan2(p.y,p.x);let relative=ng_mod1(angle-start,6.283185307179586);let radial=abs(length(p)-radius);let b=vec2<f32>(radius*cos(end),radius*sin(end));let endpoint=min(length(p-a),length(p-b));let distance=select(endpoint,radial,relative<=sweep*0.017453292519943295);return distance-half_width;}
"#);
    }
    if used(|op| matches!(op,NodeOp::Random | NodeOp::InstanceContext | NodeOp::InstanceRandom | NodeOp::InstanceSelector { .. } | NodeOp::CharacterReplace { .. })) {
        support.push_str(r#"fn ng_random(index:f32,seed:f32,lane:u32)->f32{var state=(lane*0xd1b54a35u)^bitcast<u32>(i32(floor(clamp(index,-16777216.0,16777216.0))))^(bitcast<u32>(i32(floor(clamp(seed,-65535.0,65535.0))))*0x9e3779b9u);state=state^(state>>16u);state=state*0x7feb352du;state=state^(state>>15u);state=state*0x846ca68bu;state=state^(state>>16u);return f32(state>>8u)*(1.0/16777216.0);}
"#);
    }
    if used(|op|matches!(op,NodeOp::InstanceSelector { .. })) {
        support.push_str(r#"
fn ng_select_threshold(value:f32,edge:f32,width:f32)->f32{
    if width<=0.0 {return select(0.0,1.0,value>=edge);}
    return smoothstep(-width,width,value-edge);
}
"#);
    }
    if used(|op| matches!(op,NodeOp::EaseCurve)) {
        support.push_str(r#"
fn ng_cubic(t:f32,a:f32,b:f32)->f32{
    let u=1.0-t;
    return t*(3.0*u*(u*a+t*b)+t*t);
}
fn ng_ease(x:f32,a:vec2<f32>,b:vec2<f32>)->f32{
    if x<=0.0 {return 0.0;}
    if x>=1.0 {return 1.0;}
    let ax=clamp(a.x,0.0,1.0);
    let bx=clamp(b.x,0.0,1.0);
    if ax==a.y && bx==b.y {return x;}
    var lo=0.0;
    var hi=1.0;
    for(var ng_curve_step=0;ng_curve_step<16;ng_curve_step=ng_curve_step+1){
        let t=(lo+hi)*0.5;
        if ng_cubic(t,ax,bx)<x {lo=t;} else {hi=t;}
    }
    return ng_cubic((lo+hi)*0.5,a.y,b.y);
}
"#);
    }
    if used(|op| matches!(op,NodeOp::Dynamics { .. })) {
        support.push_str(r#"
fn ng_dynamics(progress:f32,strength:f32,decay:f32,frequency:f32,mode:u32)->f32{
    let t=clamp(progress,0.0,1.0);
    if t<=0.0 || t>=1.0 || strength==0.0 {return t;}
    let f=clamp(frequency,0.01,64.0);
    let d=clamp(decay,0.0,80.0);
    let envelope=exp(-d*t)*(1.0-smoothstep(0.7,1.0,t));
    var value=t;
    if mode==0u {
        let w=6.28318530718*f;
        value=1.0-envelope*(cos(w*t)+d*sin(w*t)/w);
    } else if mode==1u {
        value=1.0-(1.0-t)*(1.0-t)*exp(-d*t)*(1.0-f*t);
    } else if mode==2u {
        let rate=d+f;
        value=1.0-(1.0+rate*t)*exp(-rate*t)*(1.0-t*t*t);
    } else {
        let contact=1.0/(1.0+f);
        let phase=fract((t-contact)*f/(1.0-contact));
        value=select(1.0-4.0*phase*(1.0-phase)*envelope,t*t/(contact*contact),t<contact);
    }
    return mix(t,value,strength);
}
"#);
    }
    if plan.reachable_nodes.iter().any(|id| matches!(nodes[id.as_str()].operation, NodeOp::Oscillator { .. })) {
        support.push_str(r#"fn ng_oscillator(time:f32,frequency:f32,phase:f32,amplitude:f32,offset:f32,mode:u32)->f32{let cycle=fract(time*frequency+phase/360.0);var wave=sin(6.283185307179586*cycle);if mode==1u{wave=1.0-4.0*abs(cycle-0.5);}else if mode==2u{wave=2.0*cycle-1.0;}else if mode==3u{wave=select(-1.0,1.0,cycle<0.5);}return offset+amplitude*wave;}
"#);
    }
    if plan.reachable_nodes.iter().any(|id| matches!(nodes[id.as_str()].operation, NodeOp::Falloff { .. })) {
        support.push_str(r#"fn ng_falloff(distance:f32,start:f32,end:f32,mode:u32)->f32{let span=end-start;var factor=0.0;if abs(span)<=1.0e-6{factor=select(0.0,1.0,distance>=end);}else{factor=clamp((distance-start)/span,0.0,1.0);}if mode==1u{return factor*factor*(3.0-2.0*factor);}if mode==2u{if abs(span)<=1.0e-6{return select(0.0,1.0,distance>=end);}return select(0.0,1.0,select(distance>=end,distance<=end,span<0.0));}return factor;}
"#);
    }
    if plan.reachable_nodes.iter().any(|id| matches!(nodes[id.as_str()].operation, NodeOp::UvMapping)) {
        support.push_str(include_str!("uv_mapping.wgsl"));
    }
    if plan
        .reachable_nodes
        .iter()
        .any(|id| matches!(nodes[id.as_str()].operation, NodeOp::Blend { .. }))
    {
        support.push_str(include_str!("blend.wgsl"));
    }
    if plan
        .reachable_nodes
        .iter()
        .any(|id| matches!(nodes[id.as_str()].operation, NodeOp::Noise { .. } | NodeOp::InstanceNoise)
            || matches!(&nodes[id.as_str()].operation, NodeOp::UvWarp { mode } if mode=="turbulence"))
    {
        support.push_str(include_str!("noise.wgsl"));
    }
    if used(|op| matches!(op,NodeOp::UvWarp {mode} if mode=="turbulence")) {
        support.push_str(r#"
fn ng_warp_noise(q:vec2<f32>,s:u32)->vec2<f32>{
    return vec2<f32>(ng_noise(q,s,1u),ng_noise(q+vec2<f32>(19.35,5.73),s^789221u,1u))*2.0-vec2<f32>(1.0);
}
fn ng_turbulence(uv:vec2<f32>,size:f32,shift:vec2<f32>,seed:f32)->vec2<f32>{
    let q=(uv*fx.size.xy+shift)/max(abs(size),1.0);
    let s=u32(clamp(floor(seed),0.0,65535.0));
    return (4.0*ng_warp_noise(q,s)+2.0*ng_warp_noise(q*2.0,s+1u)+ng_warp_noise(q*4.0,s+2u))/7.0;
}
"#);
    }
    if used(|op| matches!(op,NodeOp::UvWarp {mode} if mode=="twirl" || mode=="lens")) {
        support.push_str(r#"
fn ng_warp_radial(uv:vec2<f32>,center:vec2<f32>,radius:f32,strength:f32,angle:f32,lens:bool)->vec2<f32>{
    let d=(uv-center)*fx.size.xy;
    let r=length(d);
    if strength==0.0 || r>=radius {return uv;}
    let t=r/radius;
    let w=(1.0-t*t)*(1.0-t*t);
    if lens {return uv-d*(clamp(strength,-1.0,1.0)*w)/fx.size.xy;}
    let a=radians(angle)*strength*w;
    let c=cos(a)-1.0;
    return uv+(c*d+sin(a)*vec2<f32>(-d.y,d.x))/fx.size.xy;
}
"#);
    }
    if plan
        .reachable_nodes
        .iter()
        .any(|id| matches!(nodes[id.as_str()].operation, NodeOp::Gradient { .. }))
    {
        support.push_str(include_str!("gradient.wgsl"));
    }
    let runtime = builder
        .data
        .as_ref()
        .map(|data| data.borrow().finish())
        .transpose()?;
    if builder
        .data
        .as_ref()
        .is_some_and(|data| data.borrow().has_overflow())
    {
        support.push_str(crate::runtime_data::HELPER);
    }
    let mut resources: BTreeMap<String, std::sync::Arc<[u8]>> = if let Some(runtime) = runtime {
        let definition = &mut manifest.effects[0];
        definition.shader_data = Some(runtime.declaration);
        definition.resources = runtime.resources.keys().cloned().collect();
        definition
            .required_capabilities
            .push(motion_effects::shader_data::SHADER_DATA_CAPABILITY.into());
        manifest
            .validate()
            .map_err(|cause| Error::effect(ErrorCode::Manifest, "", cause))?;
        runtime.resources.into_iter().map(|(path, bytes)| (path, bytes.into())).collect()
    } else {
        BTreeMap::new()
    };
    let images: BTreeSet<_> = plan.reachable_nodes.iter().filter_map(|id| match &nodes[id.as_str()].operation {
        NodeOp::ImageAsset { image }
        | NodeOp::Text { image, .. }
        | NodeOp::InstanceText { image, .. }
        | NodeOp::GlyphAt { image, .. } => Some(image),
        _ => None,
    }).collect();
    if !splines.is_empty() {
        let (png,helper) = crate::spline::atlas(&splines,resources.len(),&dense_paths,
            builder.code.contains("ng_paint_path("),builder.code.contains("ng_live_weight("))?;
        let mask=splines.iter().fold(0,|m,op|match op {
            NodeOp::PathInput {slot}=>m | if slot=="a" {1} else {2},
            _=>m
        });
        let name=if mask==0 {"assets/graph-paths.png".into()}else{format!("assets/graph-paths-live{mask}.png")};
        resources.insert(name,png.into());
        support.push_str(&helper);
    }
    if resources.len() + images.len() > 4 {
        return Err(Error::invalid(ErrorCode::Budget, None, Some("images"),
            "reachable images and numeric overflow exceed the four SDK resource slots"));
    }
    let first_slot = resources.len();
    for (slot, id) in images.into_iter().enumerate() {
        let image = &document.images[id];
        if plan.reachable_nodes.iter().any(|name|matches!(&nodes[name.as_str()].operation,NodeOp::InstanceText { image,.. } if image==id)) {
            let binding=slot+first_slot;
            support.push_str(&format!(r#"
fn ng_meta_{id}(i:i32,row:i32)->vec2<f32>{{
    let v=round(textureLoad(resource{binding},vec2<i32>(i,row),0)*255.0);
    return v.xz+v.yw*256.0;
}}
"#));
        }
        support.push_str(&crate::images::sample_helper(id, slot + first_slot, document.working_space, document.alpha_mode));
        resources.insert(image.resource_path(), image.shared_png());
    }
    manifest.effects[0].resources = resources.keys().cloned().collect();
    support.push_str(&builder.filter_helpers);
    if let Some((_, kernel)) = dynamics_kernel { support.push_str(&kernel); }
    manifest.validate().map_err(|cause| Error::effect(ErrorCode::Manifest, "", cause))?;
    let emit_source = |kernel: &str, code: &str| {
        let source = format!("{support}{kernel}\nfn graph_fx(p:vec2<f32>)->vec4<f32>{{\n{code}    return {output};\n}}\n");
        match stage {
            Some(s) => match &nodes[s.root].operation {
                NodeOp::Downsample { factor } if s.cut => {
                    let prefix = if factor == "2" { HALF_PASS } else { QUARTER_PASS };
                    format!("{prefix}{source}")
                }
                _ => s.source(source),
            },
            None => format!("// Motion Studio .msgraph format 1; SDK 6 single-pass image target.\n{source}"),
        }
    };
    let variant = instance_kernel.and_then(|(range, kernel, fetch)| {
        let mut code = builder.code.clone();
        code.replace_range(range, &fetch);
        let source = emit_source(&kernel, &code);
        if source.len() > options.max_shader_bytes { return None; }
        let shader = shader::compile(&source, "graph_fx").ok()?;
        (shader.loop_work <= options.max_loop_work).then_some((source, shader))
    });
    let (source, prepared) = match variant {
        Some((source, shader)) => (source, Some(shader)),
        None => (emit_source("", &builder.code), None),
    };
    if source.len() > options.max_shader_bytes {
        return Err(Error::invalid(
            ErrorCode::Budget,
            None,
            None,
            "generated shader exceeds source byte budget",
        ));
    }
    let (shader, portable_compilations, compiler_cache_code_bytes) = match cache {
        Some(cache) => cache.shader(&source)?,
        None => (
            prepared.map_or_else(|| shader::compile(&source, "graph_fx"), Ok)
                .map_err(|cause| Error::effect(ErrorCode::Shader, "", cause))?,
            1,
            0,
        ),
    };
    // This exact wrapper is shared with the effect package loader, not inferred
    // from loop_work (which is a separate portable-source validation metric).
    let host_sample_sites = 1;
    let data_samples = source.matches("ng_literal_f32(").count().saturating_sub(1) as u64;
    let total_sample_sites = builder.samples + data_samples + host_sample_sites;
    if shader.loop_work > options.max_loop_work
        || total_sample_sites > options.max_samples_per_fragment
    {
        return Err(Error::invalid(
            ErrorCode::Budget,
            None,
            None,
            format!(
                "compiled cost exceeds budget: loop_work={}, sample_sites={total_sample_sites}",
                shader.loop_work
            ),
        ));
    }
    let definition = &mut manifest.effects[0];
    definition.execution = Some(motion_effects::execution_template::ExecutionTemplate::single_pass(definition, &shader));
    definition.required_capabilities.push(motion_effects::execution_template::EXECUTION_TEMPLATE_CAPABILITY.into());
    manifest.validate().map_err(|cause| Error::effect(ErrorCode::Manifest, "", cause))?;
    let bindings: BTreeSet<_> = shader.glsl.textures.values().copied().collect();
    let report = CompileReport {
        target_sdk: 6,
        nodes: document.nodes.len(),
        reachable_nodes: plan.reachable_nodes.len(),
        unused_nodes: plan.unused_nodes.clone(),
        passes: manifest.effects[0].passes.len(),
        loop_work: shader.loop_work,
        graph_sample_sites: builder.samples + data_samples,
        host_sample_sites,
        total_sample_sites,
        reflected_texture_bindings: bindings.len(),
        package_resource_textures: manifest.effects[0].resources.len(),
        package_resource_bytes: resources.values().map(|bytes| bytes.len() as u64).sum(),
        shader_bytes: source.len(),
        portable_compilations,
        compiler_cache_code_bytes,
        emitted_values: builder.values,
        common_values_reused: builder.reused,
        folded_math_nodes: builder.folded,
        parameter_slots: plan.parameter_slots.clone(),
        pass_output_rgba8_bytes_4k: 3840 * 2160 * 4,
    };
    Ok(CompiledGraph {
        source,
        shader,
        manifest,
        report,
        resources,
    })
}
fn param_kind(ty: ValueType) -> Option<ParamKind> {
    Some(match ty {
        ValueType::Float => ParamKind::Float,
        ValueType::Vec2 => ParamKind::Vec2,
        ValueType::Vec3 => ParamKind::Vec3,
        ValueType::Color => ParamKind::Color,
        ValueType::Bool => ParamKind::Bool,
        _ => return None,
    })
}
fn make_manifest(document: &GraphDocument, options: &CompileOptions) -> Result<PluginManifest> {
    let params = public_parameter_definitions(document)?;
    make_manifest_with_parameters(document, options, params)
}

/// One conversion for graph publication and plugin-panel binding; the authoring
/// document never maintains a second, potentially divergent parameter table.
pub(crate) fn public_parameter_definitions(document: &GraphDocument) -> Result<Vec<ParamDefinition>> {
    document
        .public_parameters
        .iter()
        .map(|p| Ok(ParamDefinition {
            id: p.id.clone(),
            name: format!("{} / {}", p.name, p.english_name),
            kind: param_kind(p.value_type).ok_or_else(|| Error::invalid(
                ErrorCode::TypeMismatch, None, Some(&p.id),
                "public parameters support float, vec2, vec3, color and bool"))?,
            default: p.default,
            min: p.min,
            max: p.max,
            step: p.step,
            units: p.units.clone(),
            animatable: p.animatable,
            center_default: false,
            relative_default: None,
            implemented: true,
            options: vec![],
            reference_match_name: String::new(),
        }))
        .collect()
}

fn make_manifest_with_parameters(document: &GraphDocument, options: &CompileOptions,
    params: Vec<ParamDefinition>) -> Result<PluginManifest> {
    let effect_id = options.effect_id.as_ref().unwrap_or(&document.id);
    if effect_id.len() > 96 {
        return Err(Error::invalid(
            ErrorCode::Manifest,
            None,
            None,
            "effect ID exceeds 96 bytes",
        ));
    }
    let mut capabilities = vec!["single_frame", "color_profile"];
    let editor = if params.is_empty() {
        None
    } else {
        capabilities.push("native_plugin_editor");
        Some(motion_effects::NativeEditorDefinition {
            id: format!("{effect_id}.editor"),
            protocol: 1,
            title: document.name.clone(),
            sections: vec![
                motion_effects::NativeSection {
                    id: "preview".into(),
                    title: "预览 / Preview".into(),
                    slots: vec![
                        motion_effects::NativeSlot::Preview { max_size: 512 },
                        motion_effects::NativeSlot::Timeline,
                    ],
                },
                motion_effects::NativeSection {
                    id: "parameters".into(),
                    title: "参数 / Parameters".into(),
                    slots: vec![motion_effects::NativeSlot::Parameters {
                        params: params.iter().map(|p| p.id.clone()).collect(),
                    }],
                },
            ],
        })
    };
    let manifest: PluginManifest = serde_json::from_value(
        serde_json::json!({"format_version":1,"sdk_version":6,"id":options.plugin_id,"version":options.version,"name":format!("{} / {}",document.name,document.english_name),"author":options.author,"license":options.license,"effects":[{"id":effect_id,"name":document.name,"english_name":document.english_name,"category":"Graph","params":params,"passes":[{"shader":"shaders/graph.wgsl","entry":"graph_fx"}],"resources":[],"working_space":document.working_space,"alpha_mode":document.alpha_mode,"edge_mode":"transparent","required_capabilities":capabilities,"native_editor":editor,"compatibility":"approximate","compatibility_profile":"motion-graph-n1-desktop-tested","known_differences":["Android device image comparison remains pending; N1 produces validated GLSL ES 300."]}]}),
    )?;
    manifest
        .validate()
        .map_err(|cause| Error::effect(ErrorCode::Manifest, "", cause))?;
    if serde_json::to_vec_pretty(&manifest)?.len() > 512 * 1024 {
        return Err(Error::invalid(
            ErrorCode::Budget,
            None,
            None,
            "generated manifest exceeds the SDK 512 KiB limit",
        ));
    }
    Ok(manifest)
}

#[derive(Clone)]
enum ImageHandle {
    Host(ImageSource),
    Resource { id: String, width: u32, height: u32 },
}
impl ImageHandle {
    fn sample(&self, coordinate: &str, mode: SampleCoordinates) -> String {
        match self {
            Self::Host(source) => {
                let p = if mode == SampleCoordinates::Uv { format!("({coordinate}*fx.size.xy)") } else { coordinate.into() };
                format!("{}({p})", if *source == ImageSource::Input { "sample_input" } else { "sample_source" })
            }
            Self::Resource { id, width, height } => {
                let uv = if mode == SampleCoordinates::Pixels { format!("({coordinate}/vec2<f32>({width}.0,{height}.0))") } else { coordinate.into() };
                format!("ng_image_{id}({uv})")
            }
        }
    }
}
#[derive(Clone)]
struct Symbol {
    expr: String,
    constant: Option<Vec<f32>>,
    image: Option<ImageHandle>,
}
struct Builder<'a> {
    filter_helpers: String,
    path_rows: BTreeMap<String,usize>,
    document: &'a GraphDocument,
    slots: &'a BTreeMap<String, usize>,
    incoming: BTreeMap<PortRef, PortRef>,
    symbols: BTreeMap<PortRef, Symbol>,
    cache: BTreeMap<(ValueType, String), Symbol>,
    code: String,
    values: usize,
    reused: usize,
    folded: usize,
    samples: u64,
    data: Option<std::cell::RefCell<crate::runtime_data::NumericData>>,
}
impl<'a> Builder<'a> {
    fn new(document: &'a GraphDocument, plan: &'a ValidationReport, editable: bool) -> Self {
        Self {
            document,
            slots: &plan.parameter_slots,
            path_rows: BTreeMap::new(),
            incoming: document
                .connections
                .iter()
                .map(|c| (c.to.clone(), c.from.clone()))
                .collect(),
            symbols: BTreeMap::new(),
            cache: BTreeMap::new(),
            code: String::new(),
            values: 0,
            reused: 0,
            folded: 0,
            samples: 0,
            filter_helpers: String::new(),
            data: editable.then(|| {
                std::cell::RefCell::new(crate::runtime_data::NumericData::new(
                    document.public_parameters.len(),
                ))
            }),
        }
    }
    fn input(&self, node: &str, port: &str) -> Symbol {
        if let Some(source) = self.incoming.get(&PortRef::new(node, port)) {
            return self.symbols[source].clone();
        }
        let value = &self
            .document
            .nodes
            .iter()
            .find(|n| n.id == node)
            .unwrap()
            .input_defaults[port];
        if let InputValue::Bool(value) = value {
            return Symbol {
                expr: self.data.as_ref().map_or_else(
                    || value.to_string(),
                    |data| {
                        data.borrow_mut().expression(
                            node,
                            port,
                            true,
                            ValueType::Bool,
                            &[if *value { 1. } else { 0. }],
                        )
                    },
                ),
                constant: None,
                image: None,
            };
        }
        let mut components = value.components().to_vec();
        if value.value_type() == ValueType::Color
            && self.document.alpha_mode == AlphaMode::Premultiplied
        {
            for index in 0..3 {
                components[index] *= components[3];
            }
        }
        Symbol {
            expr: self.data.as_ref().map_or_else(
                || literal(value.value_type(), &components),
                |data| {
                    data.borrow_mut()
                        .expression(node, port, true, value.value_type(), &components)
                },
            ),
            constant: Some(components),
            image: None,
        }
    }
    fn put(
        &mut self,
        node: &Node,
        port: &str,
        ty: ValueType,
        expr: String,
        constant: Option<Vec<f32>>,
        sample: bool,
    ) {
        let key = (ty, expr.clone());
        let symbol = if let Some(existing) = self.cache.get(&key) {
            self.reused += 1;
            existing.clone()
        } else {
            let variable = format!("ng{}", self.values);
            self.values += 1;
            self.code.push_str(&format!(
                "    let {variable}:{}={expr};\n",
                ty.wgsl()
            ));
            if sample {
                self.samples += 1;
            }
            let value = Symbol {
                expr: variable,
                constant,
                image: None,
            };
            self.cache.insert(key, value.clone());
            value
        };
        self.symbols.insert(PortRef::new(&node.id, port), symbol);
    }
    fn literal(&mut self, node: &Node, port: &str, ty: ValueType, value: Vec<f32>) {
        let expr = self.data.as_ref().map_or_else(
            || literal(ty, &value),
            |data| {
                data.borrow_mut()
                    .expression(&node.id, port, false, ty, &value)
            },
        );
        self.put(node, port, ty, expr, Some(value), false);
    }
    fn path_source(&self,id:&str)->(String,String){
        if let NodeOp::PathDeform {mode}=&self.document.nodes.iter().find(|n|n.id==id).unwrap().operation {
            let [a,f,t]=["amplitude","frequency","phase"].map(|p|self.input(id,p).expr);
            let noise=if mode=="noise" {"1.0"} else {"0.0"};
            (self.incoming[&PortRef::new(id,"path")].node.clone(),format!("vec4<f32>({a},{f},{t},{noise})"))
        }else{(id.into(),"vec4<f32>(0.0)".into())}
    }

    fn draw_shape(&mut self, nodes: &BTreeMap<&str,&Node>, local: &BTreeSet<String>, id: &str,
        acc: &str, point: &str, scale: &str, expanded: &mut usize, depth: usize) -> Result<()> {
        *expanded += 1;
        if depth > 48 || *expanded > HARD_MAX_NODES || self.code.len() > 256*1024 {
            return Err(Error::invalid(ErrorCode::Budget,Some(id),None,"composite shape exceeds the expansion budget"));
        }
        let serial=*expanded;
        let source=|port| self.incoming[&PortRef::new(id,port)].node.clone();
        match &nodes[id].operation {
            NodeOp::ShapeList {count} => {
                let n=count.parse::<usize>().unwrap();
                let key=self.input(id,"index").expr;
                let choices=SHAPE_SLOTS[..n].iter().map(|&port|source(port)).collect::<Vec<_>>();
                self.code.push_str(&format!("        let pick{serial}=floor({key});\n        let slot{serial}=pick{serial}-floor(pick{serial}/{n}.0)*{n}.0;\n"));
                for (i,child) in choices.iter().enumerate() {
                    self.code.push_str(&format!("        if slot{serial}=={i}.0 {{\n"));
                    self.draw_shape(nodes,local,child,acc,point,scale,expanded,depth+1)?;
                    self.code.push_str("        }\n");
                }
            }
            NodeOp::ShapeMerge | NodeOp::ShapeSelect => {
                let (a,b)=(source("a"),source("b"));
                let choose=matches!(nodes[id].operation,NodeOp::ShapeSelect);
                if choose {
                    let key=self.input(id,"index").expr;
                    self.code.push_str(&format!("        if fract(floor({key})*0.5)<0.5 {{\n"));
                }
                self.draw_shape(nodes,local,&a,acc,point,scale,expanded,depth+1)?;
                if choose { self.code.push_str("        } else {\n"); }
                self.draw_shape(nodes,local,&b,acc,point,scale,expanded,depth+1)?;
                if choose { self.code.push_str("        }\n"); }
            }
            NodeOp::ShapeTransform => {
                let child=source("source");
                let [offset,angle,size]=["shift","rotation","scale"].map(|p|self.input(id,p).expr);
                let q=format!("child_p{serial}");
                let s=format!("child_s{serial}");
                self.code.push_str(&format!(r#"
        let {s}={scale}*min(abs(({size}).x),abs(({size}).y));
        if {s}>=0.00001 {{
            let v{serial}={point}-{offset};
            let r{serial}=radians({angle});
            let c{serial}=cos(r{serial});
            let t{serial}=sin(r{serial});
            let {q}=vec2<f32>(dot(v{serial},vec2<f32>(c{serial},t{serial})),dot(v{serial},vec2<f32>(-t{serial},c{serial})))/({size});
"#));
                self.draw_shape(nodes,local,&child,acc,&q,&s,expanded,depth+1)?;
                self.code.push_str("        }\n");
            }
            op => {
                let shape=&self.symbols[&PortRef::new(id,"shape")].expr;
                self.code.push_str(&format!(r#"
        {{
            var leaf=ng_new_instance({shape},vec2<f32>(0.0),vec2<f32>(0.0),1.0,1.0,0.0,vec2<f32>({scale}));
            leaf.shape.color=leaf.shape.color*child_tint;
            let ng_local={point};
            let leaf_p=ng_local*{scale};
"#));
                let (path,warp)=self.path_source(id);
                let material=match &nodes[path.as_str()].operation {
                    NodeOp::PathInput { .. } => {
                        let row=self.path_rows[&path];
                        self.code.push_str("            {\n");
                        format!("ng_paint_path(ng_local,{row},fx.size.xy*0.5,{scale},2.0,vec4<f32>(1.0),vec4<f32>(0.0),0.0,1.0,0.0,ng_axis(1024,{row}+1)>0.5,0,true,{warp})")
                    }
                    NodeOp::PathShape {knots,closed,cap,join,..} => {
                        let id=path.as_str();
                        let row=self.path_rows[id];
                        let live=self.incoming.contains_key(&PortRef::new(id,"path"));
                        let closed=if live {format!("(ng_axis(1024,{row}+1)>0.5)")} else {closed.to_string()};
                        let bounds=if live {[33.0;2]}else{knots.iter().flatten().fold([0.0f32;2],|b,k|[0,1].map(|i|b[i].max((2.0*k[i]-1.0).abs())))};
                        let [extent,width,stroke,fill,start,end,offset]=["half_size","width","stroke","fill","start","end","offset"].map(|p|self.input(id,p).expr);
                        let extent=if live {"fx.size.xy*0.5".into()}else{extent};
                        let cap=match cap.as_str() {"round"=>0,"square"=>2,_=>1};
                        let rounded=join=="round";
                        self.code.push_str(&format!(r#"
            let path_size=abs({extent});
            leaf.shape.extent=path_size*vec2<f32>({:?},{:?})+vec2<f32>(abs({width})+abs(({warp}).x)+2.0/{scale});
            if all(abs(ng_local)<=leaf.shape.extent) {{
"#,bounds[0],bounds[1]));
                        self.samples+=4;
                        format!("ng_paint_path(ng_local,{row},path_size,{scale},{width},ng_to_straight({stroke}),ng_to_straight({fill}),{start},{end},{offset},{closed},{cap},{rounded},{warp})")
                    }
                    NodeOp::InstanceSurface | NodeOp::InstanceImage => {
                        self.code.push_str("            if !ng_outside(leaf,leaf_p) {\n                let ng_uv=ng_local/(2.0*max(abs(leaf.shape.extent),vec2<f32>(0.00001)))+vec2<f32>(0.5);\n");
                        let outer=std::mem::take(&mut self.cache);
                        let saved=self.symbols.clone();
                        for name in crate::compiler_order::emission_order(self.document,id).iter().filter(|n|local.contains(*n)) {
                            *expanded+=1;
                            if *expanded>HARD_MAX_NODES {return Err(Error::invalid(ErrorCode::Budget,Some(id),None,"composite material exceeds node budget"));}
                            self.emit(nodes[name.as_str()])?;
                        }
                        let pixel=if matches!(op,NodeOp::InstanceImage) {
                            let image=self.input(id,"image").image.unwrap();
                            self.samples+=if matches!(image,ImageHandle::Resource { .. }) {4} else {1};
                            image.sample("clamp(ng_uv,vec2<f32>(0.0),vec2<f32>(1.0))",SampleCoordinates::Uv)
                        }else{self.input(id,"color").expr};
                        self.cache=outer;
                        self.symbols=saved;
                        format!("ng_to_straight({pixel})")
                    }
                    NodeOp::InstanceText {image,text,unit,alphabet,..} => {
                        let count=crate::text::instance_count(text,unit,alphabet).unwrap();
                        let glyph=self.input(id,"glyph").expr;
                        let size=self.input(id,"size").expr;
                        let atlas=&self.document.images[image];
                        let (w,h)=(atlas.width(),atlas.height());
                        let letters=alphabet.chars().count();
                        self.code.push_str(&format!(r#"
            let em=max(0.0,{size});
            let pick=select({count}+i32(floor(max(0.0,{glyph})))%{letters},i32(ng_i%{safe}u),{glyph}<0.0);
            let limits=vec2<f32>(ng_meta_{image}(pick,1).x,176.0);
            let uv_text=ng_local*(96.0/max(em,0.0001))+limits*0.5;
            leaf.shape.extent=limits*(em/192.0);
            if {count}>0 && em>0.0 && all(uv_text>=vec2<f32>(0.5)) && all(uv_text<=limits-vec2<f32>(0.5)) {{
                let alpha=ng_image_{image}((ng_meta_{image}(pick,0)+uv_text)/vec2<f32>({w}.0,{h}.0)).a;
                let dist=ng_glyph_distance(alpha,em)*{scale};
"#,safe=count.max(1)));
                        self.samples+=6;
                        "vec4<f32>(1.0,1.0,1.0,1.0-smoothstep(-0.55,0.55,dist))".into()
                    }
                    NodeOp::InstanceShape => "vec4<f32>(1.0)".into(),
                    _ => return Err(Error::invalid(ErrorCode::TypeMismatch,Some(id),None,"expected a drawable shape")),
                };
                self.code.push_str(&format!("            {acc}=ng_draw(leaf,leaf_p,{acc},{material});\n"));
                if !matches!(op,NodeOp::InstanceShape) {self.code.push_str("            }\n");}
                self.code.push_str("        }\n");
            }
        }
        Ok(())
    }

    fn placement(&mut self,nodes:&BTreeMap<&str,&Node>,source:&str)->(String,String,usize,String,String){
        let base = self.symbols[&PortRef::new(source, "instances")].expr.clone();
        let native_text=matches!(nodes[source].operation,NodeOp::InstanceText { .. });
        let shape = if native_text {source.to_owned()} else {self.incoming[&PortRef::new(source,"shape")].node.clone()};
        let mut info=String::new();
        let mut alphabet_len=1;
        let mut limit=format!("{base}.count");
        if let NodeOp::InstanceText {image,text,alphabet,unit,..}=&nodes[shape.as_str()].operation {
            let count=crate::text::instance_count(text,unit,alphabet).unwrap();
            if count==0 {limit="0.0".into();}
            let count=count.max(1);
            alphabet_len=alphabet.chars().count();
            let size=self.input(&shape,"size").expr;
            let leading=self.input(&shape,"leading").expr;
            let middle=(text.split('\n').count()-1) as f32*0.5;
            info=format!("        let ng_char=i32(ng_i%{count}u);\n        let ng_run=ng_meta_{image}(ng_char,2);\n        let ng_em=max(0.0,{size});\n        let ng_info=vec4<f32>(ng_run.y,ng_meta_{image}(ng_char,1).y*ng_em/768.0,ng_em,(ng_meta_{image}(ng_char,3).x-32768.0)*ng_em/6144.0);\n        let ng_shift=vec2<f32>((ng_run.x-32768.0)/192.0,(ng_run.y-{middle:?})*{leading})*ng_em;\n");
            self.samples+=3;
        }
        let current = if native_text {
            format!("ng_text_at({base},ng_shift,ng_info)")
        } else if matches!(nodes[source].operation,NodeOp::InstanceSpline { .. } | NodeOp::InstancePath) && self.incoming.contains_key(&PortRef::new(source,"path")) {
            let row=self.path_rows[source];
            let offset=self.input(source,"offset").expr;
            let follow=self.input(source,"align").expr;
            let cycle=if matches!(nodes[source].operation,NodeOp::InstanceSpline { .. }) {self.input(source,"cycle").expr} else {"false".into()};
            self.samples+=24;
            format!("ng_along_path({base},f32(ng_i),{row},fx.size.xy*0.5,vec4<f32>(0.0),{offset},0.0,0.0,{follow},ng_axis(1024,{row}+1)>0.5 || {cycle},fx.clock)")
        } else if matches!(nodes[source].operation,NodeOp::InstanceAlongPath) {
            let (path,warp)=self.path_source(&self.incoming[&PortRef::new(source,"path")].node);
            let row=self.path_rows[&path];
            let live=matches!(nodes[path.as_str()].operation,NodeOp::PathInput { .. }) || self.incoming.contains_key(&PortRef::new(&path,"path"));
            let size=if live {"fx.size.xy*0.5".into()} else {self.input(&path,"half_size").expr};
            let [offset,speed,delay,align,cycle]=["offset","speed","delay","align","cycle"].map(|p|self.input(source,p).expr);
            let closed=if live {format!("(ng_axis(1024,{row}+1)>0.5)")} else {matches!(nodes[path.as_str()].operation,NodeOp::PathShape {closed:true,..}).to_string()};
            self.samples+=24;
            format!("ng_along_path({base},f32(ng_i),{row},abs({size}),{warp},{offset},{speed},{delay},{align},{closed} || {cycle},fx.clock)")
        } else if let NodeOp::InstanceSpline { closed, .. } = &nodes[source].operation {
            let row=self.path_rows[source];
            let offset = self.input(source,"offset").expr;
            let follow = self.input(source,"align").expr;
            let cycle = if *closed {"true".to_owned()} else {self.input(source,"cycle").expr};
            self.samples += 4;
            format!("ng_spline_at({base},f32(ng_i),{row},{offset},{follow},{cycle})")
        } else if matches!(nodes[source].operation,NodeOp::InstancePath) {
            let args=["start","control_a","control_b","end","offset","align"].map(|port|self.input(source,port).expr);
            format!("ng_path_at({base},f32(ng_i),{})",args.join(","))
        } else { format!("ng_at({base},f32(ng_i))") };
        (shape,info,alphabet_len,limit,current)
    }

    fn emit(&mut self, node: &Node) -> Result<()> {
        use NodeOp::*;
        let input = |name: &str| self.input(&node.id, name);
        let from_straight = |expr: String| format!("ng_from_straight({expr})");
        match &node.operation {
            Group { .. } | GroupInput { .. } | GroupOutput { .. } => {
                return Err(Error::invalid(
                    ErrorCode::InvalidValue,
                    Some(&node.id),
                    None,
                    "group nodes must be lowered before shader generation",
                ))
            }
            Time => self.put(
                node,
                "value",
                ValueType::Float,
                "fx.clock.x".into(),
                None,
                false,
            ),
            Clock => {
                let start = input("start").expr;
                let duration = input("duration").expr;
                for (port, expr) in [("seconds", "fx.clock.x"), ("frame", "fx.clock.y"), ("fps", "fx.clock.z")] {
                    self.put(node, port, ValueType::Float, expr.into(), None, false);
                }
                self.put(node, "progress", ValueType::Float,
                    format!("clamp((fx.clock.x-({start}))/max(({duration}),1.0e-6),0.0,1.0)"), None, false);
            }
            ImageCoordinates => {
                for (port, expr) in [("uv", "p/fx.size.xy"), ("position", "p"), ("size", "fx.size.xy"), ("center", "fx.size.xy*0.5")] {
                    self.put(node, port, ValueType::Vec2, expr.into(), None, false);
                }
                self.put(node, "aspect", ValueType::Float, "fx.size.x/fx.size.y".into(), None, false);
            }
            FrameIndex => self.put(
                node,
                "value",
                ValueType::Float,
                "fx.clock.y".into(),
                None,
                false,
            ),
            Resolution => self.put(
                node,
                "value",
                ValueType::Vec2,
                "fx.size.xy".into(),
                None,
                false,
            ),
            Position => self.put(node, "value", ValueType::Vec2, "p".into(), None, false),
            Uv => self.put(
                node,
                "value",
                ValueType::Vec2,
                "p/fx.size.xy".into(),
                None,
                false,
            ),
            Float { value } => self.literal(node, "value", ValueType::Float, vec![*value]),
            Vec2 { value } => self.literal(node, "value", ValueType::Vec2, value.to_vec()),
            Vec3 { value } => self.literal(node, "value", ValueType::Vec3, value.to_vec()),
            Color { value } => {
                let mut value = value.to_vec();
                if self.document.alpha_mode == AlphaMode::Premultiplied {
                    for i in 0..3 {
                        value[i] *= value[3];
                    }
                }
                self.literal(node, "value", ValueType::Color, value);
            }
            Bool { value } if self.data.is_some() => self.literal(
                node,
                "value",
                ValueType::Bool,
                vec![if *value { 1. } else { 0. }],
            ),
            Bool { value } => self.put(
                node,
                "value",
                ValueType::Bool,
                value.to_string(),
                None,
                false,
            ),
            UvWarp { mode } => {
                let uv=input("coordinate").expr;
                let k=input("strength").expr;
                let expr=match mode.as_str() {
                    "vector"=>format!("({uv}+{}*{k}/fx.size.xy)",input("vector").expr),
                    "map"=>format!("({uv}+(ng_to_straight({0}).rg*2.0-vec2<f32>(1.0))*{0}.a*{1}*{k}/fx.size.xy)",input("map").expr,input("amount").expr),
                    "turbulence"=>format!("({uv}+ng_turbulence({uv},{},{},{})*{}*{k}/fx.size.xy)",input("size").expr,input("offset").expr,input("seed").expr,input("amount").expr),
                    _=>format!("ng_warp_radial({uv},{},{},{k},{},{})",input("center").expr,input("radius").expr,if mode=="lens" {"0.0".into()}else{input("angle").expr},mode=="lens"),
                };
                self.put(node,"value",ValueType::Vec2,expr,None,false);
            }
            UvMapping => {
                self.put(node, "value", ValueType::Vec2,
                    format!("ng_uv_mapping({},{},{},{},{})", input("coordinate").expr,
                        input("translation").expr, input("rotation").expr,
                        input("scale").expr, input("pivot").expr), None, false);
            }
            ImageFeedback { .. } => self.put(node,"color",ValueType::Color,"sample_input(p)".into(),None,true),
            Blur { mode } | Convolution { mode } | Morphology { mode } => {
                filters::emit(self,node,mode);
            }
            ImagePass | Downsample { .. } => {
                self.symbols.insert(PortRef::new(&node.id,"image"),Symbol{expr:String::new(),constant:None,image:Some(ImageHandle::Host(ImageSource::Input))});
            }
            Image { source } => {
                self.symbols.insert(
                    PortRef::new(&node.id, "image"),
                    Symbol {
                        expr: String::new(),
                        constant: None,
                        image: Some(ImageHandle::Host(*source)),
                    },
                );
            }
            ImageAsset { image } => {
                let resource = &self.document.images[image];
                self.symbols.insert(PortRef::new(&node.id, "image"), Symbol {
                    expr: String::new(), constant: None,
                    image: Some(ImageHandle::Resource { id: image.clone(), width: resource.width(), height: resource.height() }),
                });
            }
            SampleImage { coordinates } => {
                let image = input("image").image.unwrap();
                let coord = input("coordinate").expr;
                if matches!(image, ImageHandle::Resource { .. }) { self.samples += 3; }
                self.put(
                    node,
                    "color",
                    ValueType::Color,
                    image.sample(&coord, *coordinates),
                    None,
                    true,
                );
            }
            Parameter { parameter } => {
                let index = self.slots[parameter];
                let p = self
                    .document
                    .public_parameters
                    .iter()
                    .find(|p| p.id == *parameter)
                    .unwrap();
                let slot = format!("fx.params[{index}]");
                let expr = match p.value_type {
                    ValueType::Float => bounded(ValueType::Float, format!("{slot}.x")),
                    ValueType::Vec2 => bounded(ValueType::Vec2, format!("{slot}.xy")),
                    ValueType::Vec3 => bounded(ValueType::Vec3, format!("{slot}.xyz")),
                    ValueType::Bool => format!("({slot}.x>=0.5)"),
                    ValueType::Color => {
                        from_straight(format!("clamp({slot},vec4<f32>(0.0),vec4<f32>(1.0))"))
                    }
                    _ => unreachable!(),
                };
                self.put(node, "value", p.value_type, expr, None, false);
            }
            Math {
                operation,
                value_type,
            } => {
                let ports = node_ports(node, &self.document.public_parameters)?;
                let args: BTreeMap<_, _> = ports
                    .inputs
                    .keys()
                    .map(|name| (name.as_str(), input(name)))
                    .collect();
                let out = ports.outputs["value"];
                if let Some(value) = fold_math(*operation, *value_type, &args) {
                    self.folded += 1;
                    self.literal(node, "value", out, value);
                } else {
                    let expr = math_expr(*operation, *value_type, &args);
                    self.put(node, "value", out, bounded(out, expr), None, false);
                }
            }
            Splat { value_type } => {
                let value = input("value");
                if let Some(c) = value.constant {
                    self.literal(
                        node,
                        "value",
                        *value_type,
                        vec![c[0]; value_type.dimensions()],
                    );
                } else {
                    self.put(
                        node,
                        "value",
                        *value_type,
                        format!("{}({})", value_type.wgsl(), value.expr),
                        None,
                        false,
                    );
                }
            }
            CombineVec2 | CombineVec3 => {
                let names = if matches!(node.operation, CombineVec2) {
                    vec!["x", "y"]
                } else {
                    vec!["x", "y", "z"]
                };
                let ty = if names.len() == 2 {
                    ValueType::Vec2
                } else {
                    ValueType::Vec3
                };
                let args: Vec<_> = names.iter().map(|name| input(name)).collect();
                if args.iter().all(|a| a.constant.is_some()) {
                    self.literal(
                        node,
                        "value",
                        ty,
                        args.iter()
                            .map(|a| a.constant.as_ref().unwrap()[0])
                            .collect(),
                    );
                } else {
                    self.put(
                        node,
                        "value",
                        ty,
                        format!(
                            "{}({})",
                            ty.wgsl(),
                            args.iter()
                                .map(|a| a.expr.as_str())
                                .collect::<Vec<_>>()
                                .join(",")
                        ),
                        None,
                        false,
                    );
                }
            }
            CombineColor => {
                let args: Vec<_> = ["r", "g", "b", "a"].iter().map(|n| input(n).expr).collect();
                self.put(
                    node,
                    "color",
                    ValueType::Color,
                    from_straight(format!(
                        "clamp(vec4<f32>({}),vec4<f32>(0.0),vec4<f32>(1.0))",
                        args.join(",")
                    )),
                    None,
                    false,
                );
            }
            Transform2D => self.put(node, "position", ValueType::Vec2,
                format!("ng_transform2({}, {}, {}, {}, {})", input("position").expr, input("translation").expr, input("pivot").expr, input("scale").expr, input("rotation").expr), None, false),
            Transform3D => self.put(node, "position", ValueType::Vec3,
                format!("ng_transform3({}, {}, {}, {}, {})", input("position").expr, input("translation").expr, input("pivot").expr, input("scale").expr, input("rotation").expr), None, false),
            Project3D => {
                let expr = format!("ng_project({}, {}, {}, {}, {}, {})",input("position").expr, input("camera").expr, input("target").expr, input("up").expr, input("zoom").expr, input("center").expr);
                let v = format!("ng{}", self.values);
                self.values += 1;
                self.code.push_str(&format!("    let {v}={expr};\n"));
                for (port, ty, field) in [("position",ValueType::Vec2,"xy"),("depth",ValueType::Float,"z"),("visible",ValueType::Bool,"w>0.0")] {
                    self.put(node,port,ty,format!("{v}.{field}"),None,false);
                }
            }
            Atan2 => {
                let (y,x) = (input("y").expr,input("x").expr);
                self.put(node,"radians",ValueType::Float,format!("atan2({y},select({x},1.0,{x}==0.0&&{y}==0.0))"),None,false);
                let angle=&self.symbols[&PortRef::new(&node.id,"radians")].expr;
                self.put(node,"angle",ValueType::Float,format!("({angle}*57.29577951308232)"),None,false);
            }
            SplitVec2 | SplitVec3 => {
                let value=input("value").expr;
                let components=if matches!(node.operation,SplitVec2) {2} else {3};
                for port in ["x","y","z"].iter().take(components) {
                    self.put(node,port,ValueType::Float,format!("({value}).{port}"),None,false);
                }
            }
            Text { image, .. } | GlyphAt { image, .. } => {
                let atlas = &self.document.images[image];
                let index = match &node.operation {
                    GlyphAt { text, index_mode: GlyphIndexMode::Normalized, .. } => {
                        let count = text.chars().count().max(1);
                        let index = input("index").expr;
                        Some(format!("clamp(floor(clamp({index},0.0,1.0)*{count}.0),0.0,{}.0)", count - 1))
                    }
                    GlyphAt { .. } => Some(input("index").expr),
                    _ => None,
                };
                let expression = crate::text::distance_expression(
                    node, atlas, &input("position").expr, &input("center").expr,
                    &input("size").expr, index.as_deref(),
                );
                self.samples += 3;
                self.put(node, "distance", ValueType::DistancePixels, expression, None, true);
                let distance = &self.symbols[&PortRef::new(&node.id, "distance")].expr;
                self.put(node, "coverage", ValueType::Float, format!("ng_glyph_coverage({distance})"), None, false);
                if let GlyphAt { text, .. } = &node.operation {
                    let count = text.chars().count();
                    self.put(node, "count", ValueType::Float, format!("{count}.0"), None, false);
                }
            }
            SdfGlow => {
                let d=input("distance").expr;
                let r=input("radius").expr;
                let strength=input("intensity").expr;
                self.put(node,"coverage",ValueType::Float,format!("select(0.0,clamp(max({strength},0.0)*exp2(-4.0*max({d},0.0)/max({r},0.0001)),0.0,1.0),{r}>0.0)"),None,false);
            }
            ColorRamp { mode } => {
                let mode=match mode {FalloffMode::Linear=>0, FalloffMode::Smooth=>1, FalloffMode::Step=>2};
                self.put(node,"color",ValueType::Color,format!("ng_ramp({},{},{},{},{},{},{},{mode}u)",input("factor").expr,input("color_a").expr,input("color_b").expr,input("color_c").expr,input("color_d").expr,input("stop_b").expr,input("stop_c").expr),None,false);
            }
            SplitColor => {
                let c = input("color").expr;
                for channel in ["r", "g", "b", "a"] {
                    self.put(
                        node,
                        channel,
                        ValueType::Float,
                        format!("ng_to_straight({c}).{channel}"),
                        None,
                        false,
                    );
                }
            }
            ColorMath { operation } => {
                let expr = match operation {
                    ColorOp::Mix => format!(
                        "mix({},{},clamp({},0.0,1.0))",
                        input("a").expr,
                        input("b").expr,
                        input("factor").expr
                    ),
                    ColorOp::Multiply | ColorOp::Screen => {
                        let a = input("a").expr;
                        let b = input("b").expr;
                        let rgb = if *operation == ColorOp::Multiply {
                            format!("ng_to_straight({a}).rgb*ng_to_straight({b}).rgb")
                        } else {
                            format!("vec3<f32>(1.0)-(vec3<f32>(1.0)-ng_to_straight({a}).rgb)*(vec3<f32>(1.0)-ng_to_straight({b}).rgb)")
                        };
                        from_straight(format!("vec4<f32>({rgb},{a}.a*{b}.a)"))
                    }
                    _ => {
                        let c = input("color").expr;
                        let rgb = match operation {
                            ColorOp::Invert => format!("vec3<f32>(1.0)-ng_to_straight({c}).rgb"),
                            ColorOp::SrgbEncode => format!("srgb_encode(ng_to_straight({c}).rgb)"),
                            ColorOp::SrgbDecode => format!("srgb_decode(ng_to_straight({c}).rgb)"),
                            _ => unreachable!(),
                        };
                        from_straight(format!("vec4<f32>({rgb},{c}.a)"))
                    }
                };
                self.put(node, "color", ValueType::Color, expr, None, false);
            }
            Blend { mode } => {
                self.put(
                    node,
                    "color",
                    ValueType::Color,
                    format!(
                        "ng_blend({}u,{},{},{})",
                        *mode as u32,
                        input("backdrop").expr,
                        input("source").expr,
                        input("factor").expr
                    ),
                    None,
                    false,
                );
            }
            Noise { mode, octaves } => {
                let mode = u32::from(*mode == NoiseMode::Perlin);
                let position = format!(
                    "(({}+{})*clamp({},0.0,4096.0))",
                    input("coordinate").expr,
                    input("offset").expr,
                    input("scale").expr
                );
                let seed = format!("u32(floor(clamp({},0.0,65535.0)))", input("seed").expr);
                // Statically bounded work: no dynamic octave loop in exported shaders.
                let terms: Vec<_> = (0..*octaves)
                    .map(|i| {
                        let frequency = 1u32 << i;
                        let weight = 1. / frequency as f32;
                        format!(
                            "ng_noise({position}*{frequency}.0,({seed}+{}u),{mode}u)*{weight:?}",
                            u32::from(i) * 7919
                        )
                    })
                    .collect();
                let total: f32 = (0..*octaves).map(|i| 1. / (1u32 << i) as f32).sum();
                self.put(
                    node,
                    "factor",
                    ValueType::Float,
                    format!("(({})/{total:?})", terms.join("+")),
                    None,
                    false,
                );
                let factor = self.symbols[&PortRef::new(&node.id, "factor")].expr.clone();
                self.put(
                    node,
                    "color",
                    ValueType::Color,
                    format!("vec4<f32>(vec3<f32>({factor}),1.0)"),
                    None,
                    false,
                );
            }
            Mirror => {
                let p = input("coordinate").expr;
                let pivot = input("pivot").expr;
                let mirror_x = input("mirror_x").expr;
                let mirror_y = input("mirror_y").expr;
                self.put(
                    node,
                    "coordinate",
                    ValueType::Vec2,
                    format!(
                        "vec2<f32>(select({p}.x,{pivot}.x+abs({p}.x-{pivot}.x),{mirror_x}),select({p}.y,{pivot}.y+abs({p}.y-{pivot}.y),{mirror_y}))"
                    ),
                    None,
                    false,
                );
            }
            PolarRepeat => {
                let result = format!("ng_polar_repeat({},{},{},{})", input("coordinate").expr, input("center").expr, input("segments").expr, input("rotation").expr);
                let variable = format!("ng{}", self.values);
                self.values += 1;
                self.code.push_str(&format!("    let {variable}:ng_polar_result={result};\n"));
                for (port, field) in [
                    ("coordinate", "coordinate"),
                    ("index", "index"),
                    ("count", "count"),
                ] {
                    self.symbols.insert(PortRef::new(&node.id, port), Symbol {
                        expr: format!("{variable}.{field}"),
                        constant: None,
                        image: None,
                    });
                }
            }
            ShapeMerge | ShapeSelect | ShapeTransform | PathShape { .. } | PathDeform { .. } | ShapeList { .. } => self.put(node,"shape",ValueType::Shape,"ng_shape(vec2<f32>(0.0),0.0,vec4<f32>(1.0))".into(),None,false),
            PathInput { .. } => {
                let row=self.path_rows[&node.id];
                let [p,o,r,s]=["progress","offset","reverse","segment"].map(|port|input(port).expr);
                let closed=format!("(ng_axis(1024,{row}+1)>0.5)");
                let valid=format!("(ng_axis(1024,{row})>0.001)");
                let label=format!("ng_live{}",self.values);
                self.values+=1;
                self.samples+=40;
                self.code.push_str(&format!("    let {label}_u=select({p}+{o},1.0-({p}+{o}),{r});\n    let {label}=ng_sample_path({row},fx.size.xy*0.5,select({label}_u,fract({label}_u),{closed}),vec4<f32>(0.0));\n"));
                let dir=format!("({label}.zw*select(1.0,-1.0,{r}))");
                self.put(node,"path",ValueType::Shape,"ng_shape(fx.size.xy*0.5,0.0,vec4<f32>(1.0))".into(),None,false);
                self.put(node,"position",ValueType::Vec2,format!("select(vec2<f32>(0.0),{label}.xy+fx.size.xy*0.5,{valid})"),None,false);
                self.put(node,"tangent",ValueType::Vec2,format!("select(vec2<f32>(0.0),{dir},{valid})"),None,false);
                self.put(node,"angle",ValueType::Float,format!("select(0.0,degrees(atan2({dir}.y,{dir}.x)),{valid})"),None,false);
                self.put(node,"closed",ValueType::Bool,closed,None,false);
                self.put(node,"count",ValueType::Float,format!("round(ng_axis(1300,{row})*256.0)"),None,false);
                self.put(node,"length",ValueType::Float,format!("ng_path_length(1301,{row})"),None,false);
                self.put(node,"segment_length",ValueType::Float,format!("select(0.0,ng_path_length(1310+i32(clamp(floor({s}),0.0,255.0)),{row}),{s}>=0.0 && {s}<256.0)"),None,false);
                for (name,i) in [("minimum",1302),("maximum",1303)] {
                    self.put(node,name,ValueType::Vec2,format!("vec2<f32>(ng_axis({i},{row}),ng_axis({i},{row}+1))*fx.size.xy"),None,false);
                }
            }
            PathSample | PathCoverage { .. } => {
                let (path,warp)=self.path_source(&self.incoming[&PortRef::new(&node.id,"path")].node);
                let row=self.path_rows[&path];
                let size=if self.incoming.contains_key(&PortRef::new(&path,"path")) || self.document.nodes.iter().any(|n|n.id==path && matches!(n.operation,PathInput { .. })) {"fx.size.xy*0.5".into()} else {self.input(&path,"half_size").expr};
                if let PathCoverage {mode}=&node.operation {
                    let width=input("width").expr;
                    let feather=input("feather").expr;
                    let (stroke,fill)=if mode=="stroke" {("1.0","0.0")} else {("0.0","1.0")};
                    let scale=format!("(1.3/(1.3+max({feather},0.0)))");
                    let label=format!("ng_mask{}",self.values);
                    self.values+=1;
                    self.samples+=4;
                    self.code.push_str(&format!("    let {label}=ng_paint_path(p-fx.size.xy*0.5,{row},abs({size}),{scale},{width},vec4<f32>({stroke}),vec4<f32>({fill}),0.0,1.0,0.0,ng_axis(1024,{row}+1)>0.5,0,true,{warp}).a;\n"));
                    self.put(node,"coverage",ValueType::Float,label,None,false);
                    return Ok(());
                }
                let t=input("progress").expr;
                let label=format!("ng_sample{}",self.values);
                self.values+=1;
                self.samples+=24;
                self.code.push_str(&format!("    let {label}=ng_sample_path({row},abs({size}),{t},{warp});\n"));
                self.put(node,"position",ValueType::Vec2,format!("{label}.xy"),None,false);
                self.put(node,"tangent",ValueType::Vec2,format!("{label}.zw"),None,false);
                self.put(node,"normal",ValueType::Vec2,format!("vec2<f32>(-{label}.w,{label}.z)"),None,false);
                self.put(node,"angle",ValueType::Float,format!("degrees(atan2({label}.w,{label}.z))"),None,false);
            }
            InstanceShape => self.put(node,"shape",ValueType::Shape,format!("ng_shape({},{},ng_to_straight({}))",input("half_size").expr,input("radius").expr,input("color").expr),None,false),
            InstanceLocal => {
                self.put(node,"position",ValueType::Vec2,"ng_local".into(),None,false);
                self.put(node,"uv",ValueType::Vec2,"ng_uv".into(),None,false);
            }
            InstanceImage | InstanceSurface => self.put(node,"shape",ValueType::Shape,format!("ng_shape({},0.0,vec4<f32>(1.0))",input("half_size").expr),None,false),
            InstancePath | InstanceAlongPath | InstanceSpline { .. } => self.put(node,"instances",ValueType::Instances,format!("ng_new_instance({},vec2<f32>(0.0),vec2<f32>(0.0),0.0,clamp(round({}),1.0,256.0),0.0,vec2<f32>(1.0))",input("shape").expr,input("copies").expr),None,false),
            InstanceGrid | InstanceRing => {
                let shape=input("shape").expr;
                let center=input("center").expr;
                let layout=if matches!(node.operation,InstanceGrid) {
                    let grid=format!("clamp(round({}),vec2<f32>(1.0),vec2<f32>(256.0))",input("grid").expr);
                    format!("{},{grid}.x,min(256.0,{grid}.x*{grid}.y)",input("spacing").expr)
                }else{
                    format!("vec2<f32>({},radians({})),0.0,clamp(round({}),1.0,256.0)",input("radius").expr,input("angle").expr,input("copies").expr)
                };
                self.put(node,"instances",ValueType::Instances,format!("ng_new_instance({shape},{center}*fx.size.xy,{layout},0.0,vec2<f32>(1.0))"),None,false);
            }
            InstanceText {text,unit,alphabet,..} => {
                let count=crate::text::instance_count(text,unit,alphabet).unwrap();
                let [size,center,color]=["size","center","color"].map(|p|input(p).expr);
                self.put(node,"shape",ValueType::Shape,format!("ng_shape(vec2<f32>({size}),0.0,ng_to_straight({color}))"),None,false);
                let shape=&self.symbols[&PortRef::new(&node.id,"shape")].expr;
                self.put(node,"instances",ValueType::Instances,format!("ng_new_instance({shape},{center}*fx.size.xy,vec2<f32>(0.0),0.0,{count}.0,0.0,vec2<f32>(1.0))"),None,false);
                self.put(node,"count",ValueType::Float,format!("{count}.0"),None,false);
            }
            CharacterContext => {
                self.put(node,"index",ValueType::Float,"f32(ng_i)".into(),None,false);
                self.put(node,"line",ValueType::Float,"ng_info.x".into(),None,false);
                self.put(node,"extent",ValueType::Vec2,"ng_info.yz".into(),None,false);
                self.put(node,"baseline",ValueType::Vec2,"(ng_current.center+vec2<f32>(0.0,ng_info.w))".into(),None,false);
                self.put(node,"count",ValueType::Float,"ng_alphabet".into(),None,false);
            }
            CharacterReplace {mode} => {
                let [progress,speed,seed,index]=["progress","speed","seed","index"].map(|p|input(p).expr);
                let tick=format!("floor(fx.clock.x*max(0.0,{speed}))");
                let expr=match mode.as_str(){
                    "random"=>format!("floor(ng_random(f32(ng_i),{seed}+{tick},0u)*ng_alphabet)"),
                    "roll"=>format!("f32((ng_i+u32(abs({tick})))%10u)"),
                    _=>format!("floor({index})")
                };
                self.put(node,"glyph",ValueType::Float,format!("select({expr},-1.0,{progress}>=1.0)"),None,false);
            }
            InstanceSelector {mode} => {
                let [start,end,step,chance,seed,weight,threshold,soft,invert]=["start","end","step","chance","seed","weight","threshold","softness","invert"].map(|p|input(p).expr);
                let ix="f32(ng_i)";
                let width=format!("max(0.00001,{soft})");
                let expr=match mode.as_str(){
                    "even"|"odd"=>format!("select(0.0,1.0,ng_i%2u=={}u)",u32::from(mode=="odd")),
                    "step"=>format!("select(0.0,1.0,{ix}>=round({start}) && i32({ix}-round({start}))%max(1,i32(round({step})))==0)"),
                    "random"=>format!("select(0.0,1.0,ng_random({ix},{seed},0u)<clamp({chance},0.0,1.0))"),
                    "threshold"=>format!("ng_select_threshold({weight},{threshold},{soft})"),
                    _=>{
                        let x=match mode.as_str(){
                            "row"=>"floor(f32(ng_i)/max(ng_current.columns,1.0))",
                            "column"=>"f32(ng_i%max(1u,u32(ng_current.columns)))",
                            _=>ix
                        };
                        format!("(1.0-smoothstep(0.0,{width},max(({start})-{x},{x}-({end}))))")
                    }
                };
                self.put(node,"field",ValueType::Field,format!("select({expr},1.0-{expr},{invert})"),None,false);
                let field=self.symbols[&PortRef::new(&node.id,"field")].expr.clone();
                self.put(node,"value",ValueType::Float,field.clone(),None,false);
                self.put(node,"selected",ValueType::Bool,format!("{field}>=0.5"),None,false);
            }
            InstanceContext => {
                let seed=input("seed").expr;
                self.put(node,"index",ValueType::Float,"f32(ng_i)".into(),None,false);
                self.put(node,"count",ValueType::Float,"ng_current.count".into(),None,false);
                self.put(node,"center",ValueType::Vec2,"ng_current.center".into(),None,false);
                self.put(node,"random",ValueType::Float,format!("ng_random(f32(ng_i),{seed},0u)"),None,false);
            }
            InstanceWave | InstanceRadial | InstanceLinear | InstanceNoise | InstanceRandom | InstanceLayer { .. } |
            InstancePathField { .. } | InstanceSdf | InstanceFieldMix { .. } | InstanceRemap { .. } => {
                let expr=match &node.operation {
                    InstanceWave => format!("(0.5+0.5*sin((fx.clock.x-f32(ng_i)*{})*6.28318530718*{}+radians({})))",input("delay").expr,input("frequency").expr,input("phase").expr),
                    InstanceRadial => format!("(1.0-smoothstep(0.0,max({},0.00001),length(ng_current.center-{}*fx.size.xy)))",input("radius").expr,input("focus").expr),
                    InstanceLinear => {
                        let a=input("start").expr;
                        let delta=format!("(({}-{a})*fx.size.xy)",input("end").expr);
                        format!("clamp(dot(ng_current.center-{a}*fx.size.xy,{delta})/max(dot({delta},{delta}),1.0e-8),0.0,1.0)")
                    }
                    InstanceRandom => format!("ng_random(f32(ng_i),{},0u)",input("seed").expr),
                    InstanceNoise => format!("ng_noise(ng_current.center/fx.size.y*{}+vec2<f32>(fx.clock.x*{},0.0),bitcast<u32>(i32(clamp({},-65535.0,65535.0))),1u)",input("scale").expr,input("speed").expr,input("seed").expr),
                    InstancePathField { .. } => {
                        let helper=if self.incoming.contains_key(&PortRef::new(&node.id,"path")) {"ng_live_weight"}else{"ng_path_weight"};
                        let expr=format!("{helper}(ng_current.center,{},{})",self.path_rows[&node.id],input("radius").expr);
                        self.samples+=98;
                        expr
                    }
                    InstanceLayer { mode } => {
                        let image=input("image").image.unwrap();
                        let sample=image.sample("(ng_current.center/fx.size.xy)",SampleCoordinates::Uv);
                        self.samples+=if matches!(image,ImageHandle::Resource { .. }) {4} else {1};
                        let value=if mode=="alpha" {format!("{sample}.a")} else {format!("dot(ng_to_straight({sample}).rgb,vec3<f32>(0.2126,0.7152,0.0722))")};
                        format!("select(0.0,clamp({value},0.0,1.0),all(ng_current.center>=vec2<f32>(0.0)) && all(ng_current.center<fx.size.xy))")
                    }
                    InstanceSdf => format!("(1.0-smoothstep(0.0,max({},1.0e-5),{}))",input("feather").expr,input("distance").expr),
                    InstanceFieldMix { mode } => {
                        let a=input("a").expr;
                        let b=input("b").expr;
                        let value=match mode.as_str() {
                            "add"=>format!("{a}+{b}"),"multiply"=>format!("{a}*{b}"),"subtract"=>format!("{a}-{b}"),
                            "min"|"max"=>format!("{mode}({a},{b})"),_=>unreachable!()
                        };
                        format!("clamp({value},0.0,1.0)")
                    }
                    InstanceRemap { mode } => {
                        let [x,a,b,c,d]=["field","low","high","out_low","out_high"].map(|p|input(p).expr);
                        let t=format!("clamp(({x}-{a})*select(-1.0,1.0,{b}>={a})/max(abs({b}-{a}),1.0e-6),0.0,1.0)");
                        let u=match mode.as_str() {
                            "smooth"=>format!("smoothstep(0.0,1.0,{t})"),"in"=>format!("({t}*{t})"),
                            "out"=>format!("({t}*(2.0-{t}))"),_=>t
                        };
                        format!("clamp(mix({c},{d},{u}),0.0,1.0)")
                    }
                    _=>unreachable!()
                };
                self.put(node,"field",ValueType::Field,expr,None,false);
                let weight=self.symbols[&PortRef::new(&node.id,"field")].expr.clone();
                self.put(node,"weight",ValueType::Float,weight,None,false);
            }
            InstanceField => self.put(node,"field",ValueType::Field,format!("clamp({},0.0,1.0)",input("value").expr),None,false),
            InstanceTransform => {
                let args=["instances","field","shift","rotation","scale","tint","strength"].map(|id|input(id).expr);
                let [base,w,shift,angle,scale,tint,amount]=args;
                let optional=|key:&str,fallback:&str| if node.input_defaults.contains_key(key) || self.incoming.contains_key(&PortRef::new(&node.id,key)) {input(key).expr} else {fallback.to_owned()};
                let opacity=optional("opacity","1.0");
                let replace=optional("replace_color","false");
                self.put(node,"instances",ValueType::Instances,format!("ng_effect({base},{w},{shift},{angle},{scale},ng_to_straight({tint}),{amount},{opacity},{replace})"),None,false);
            }
            InstanceConnect | InstanceCollision | InstanceBounds | InstanceHistory { .. } => self.put(node,"instances",ValueType::Instances,input("instances").expr,None,false),
            InstanceRead | InstanceMorph | InstanceRender | InstanceFieldPreview => unreachable!(),
            PathRepeat => {
                let p = input("position").expr;
                let args = ["start", "control_a", "control_b", "end", "copies"].map(|port| input(port).expr);
                let var = format!("ng{}", self.values);
                self.values += 1;
                self.code.push_str(&format!("    let {var}=ng_path_repeat({p},{},fx.size.xy);\n", args.join(",")));
                self.put(node, "center", ValueType::Vec2, format!("{var}.xy"), None, false);
                self.put(node, "coordinate", ValueType::Vec2, format!("({p})-{var}.xy"), None, false);
                self.put(node, "index", ValueType::Float, format!("{var}.z"), None, false);
                self.put(node, "count", ValueType::Float, format!("{var}.w"), None, false);
            }
            Tile => {
                let result = format!("ng_tile({},{},fx.size.xy)", input("coordinate").expr, input("grid_count").expr);
                let variable = format!("ng{}", self.values);
                self.values += 1;
                self.code.push_str(&format!("    let {variable}:ng_tile_result={result};\n"));
                for (port, field) in [
                    ("coordinate", "coordinate"),
                    ("column", "cell.x"),
                    ("row", "cell.y"),
                    ("center", "center"),
                    ("size", "size"),
                    ("grid", "grid"),
                    ("cell", "cell"),
                    ("index", "index"),
                    ("count", "count"),
                ] {
                    self.symbols.insert(PortRef::new(&node.id, port), Symbol {
                        expr: format!("{variable}.{field}"),
                        constant: None,
                        image: None,
                    });
                }
            }
            IndexContext => {
                let grid = input("grid_count").expr;
                let cell = if self.incoming.contains_key(&PortRef::new(&node.id, "cell")) {
                    input("cell").expr
                } else {
                    format!("floor({}/max(fx.size.xy,vec2<f32>(1.0e-6))*clamp(floor(abs({grid})+vec2<f32>(0.5)),vec2<f32>(1.0),vec2<f32>(4096.0)))", input("position").expr)
                };
                let result = if self.incoming.contains_key(&PortRef::new(&node.id, "index")) {
                    format!("ng_index_repeat({}, {}, {cell}, {grid})", input("index").expr, input("count").expr)
                } else {
                    format!("ng_index_context({cell},{grid})")
                };
                let variable = format!("ng{}", self.values);
                self.values += 1;
                self.code.push_str(&format!("    let {variable}:ng_index_result={result};\n"));
                for (port, field) in [
                    ("cell", "cell"),
                    ("index", "index"),
                    ("count", "count"),
                    ("progress", "progress"),
                ] {
                    self.symbols.insert(PortRef::new(&node.id, port), Symbol {
                        expr: format!("{variable}.{field}"),
                        constant: None,
                        image: None,
                    });
                }
            }
            TimeControl { mode } => {
                let time=if self.incoming.contains_key(&PortRef::new(&node.id,"time")) || node.input_defaults.contains_key("time") {
                    input("time").expr
                } else { "fx.clock.x".into() };
                let [start,duration,index,delay,speed,reverse]=["start","duration","index","delay","speed","reverse"].map(|p|input(p).expr);
                let span=format!("max({duration},1.0e-6)");
                let raw=format!("(max(0.0,{time}-({start})-({index})*({delay}))*max(0.0,{speed})/{span})");
                let phase=match mode.as_str() {
                    "loop"=>format!("fract({raw})"),
                    "ping_pong"=>format!("(1.0-abs(2.0*fract(0.5*{raw})-1.0))"),
                    _=>format!("min(1.0,{raw})")
                };
                self.put(node,"progress",ValueType::Float,format!("select({phase},1.0-{phase},{reverse})"),None,false);
                let progress=&self.symbols[&PortRef::new(&node.id,"progress")].expr;
                self.put(node,"seconds",ValueType::Float,format!("{progress}*{span}"),None,false);
            }
            EaseCurve | Dynamics { .. } => {
                let p=input("progress").expr;
                let expr=if let Dynamics {mode}=&node.operation {
                    let kind=match mode.as_str() {"spring"=>0,"inertia"=>1,"damping"=>2,"bounce"=>3,_=>unreachable!()};
                    format!("ng_dynamics({p},{},{},{},{kind}u)",input("strength").expr,input("decay").expr,input("frequency").expr)
                } else {
                    format!("ng_ease({p},{},{})",input("control_a").expr,input("control_b").expr)
                };
                self.put(node,"value",ValueType::Float,expr,None,false);
                let value=self.symbols[&PortRef::new(&node.id,"value")].expr.clone();
                self.put(node,"field",ValueType::Field,value,None,false);
            }
            Stagger => self.put(
                node,
                "time",
                ValueType::Float,
                format!("({}-{}*{})", input("time").expr, input("index").expr, input("delay").expr),
                None,
                false,
            ),
            Random => {
                let (lo, hi) = (input("minimum").expr, input("maximum").expr);
                let (index, seed) = (input("index").expr, input("seed").expr);
                for (lane, port) in ["value", "value_b", "value_c", "value_d"].iter().enumerate() {
                    self.put(node, port, ValueType::Float, format!("mix({lo},{hi},ng_random({index},{seed},{lane}u))"), None, false);
                }
            }
            Oscillator { mode } => {
                let mode = match mode {
                    OscillatorMode::Sine => 0,
                    OscillatorMode::Triangle => 1,
                    OscillatorMode::Saw => 2,
                    OscillatorMode::Square => 3,
                };
                self.put(
                    node,
                    "value",
                    ValueType::Float,
                    format!("ng_oscillator({},{},{},{},{},{mode}u)", input("time").expr, input("frequency").expr, input("phase").expr, input("amplitude").expr, input("offset").expr),
                    None,
                    false,
                );
            }
            Falloff { mode } => {
                let mode = match mode {
                    FalloffMode::Linear => 0,
                    FalloffMode::Smooth => 1,
                    FalloffMode::Step => 2,
                };
                self.put(
                    node,
                    "factor",
                    ValueType::Float,
                    format!("ng_falloff({},{},{},{mode}u)", input("distance").expr, input("start").expr, input("end").expr),
                    None,
                    false,
                );
            }
            Compare { mode } => {
                let operator = match mode {
                    CompareMode::Equal => "==",
                    CompareMode::NotEqual => "!=",
                    CompareMode::Less => "<",
                    CompareMode::LessEqual => "<=",
                    CompareMode::Greater => ">",
                    CompareMode::GreaterEqual => ">=",
                };
                self.put(
                    node,
                    "value",
                    ValueType::Bool,
                    format!("({} {operator} {})", input("a").expr, input("b").expr),
                    None,
                    false,
                );
            }
            Timeline { unit, channels, keys } => {
                let time = if self.incoming.contains_key(&PortRef::new(&node.id, "time"))
                    || node.input_defaults.contains_key("time")
                {
                    input("time").expr
                } else {
                    match unit {
                        TimelineUnit::Frames => "fx.clock.y".into(),
                        TimelineUnit::Seconds => "fx.clock.x".into(),
                    }
                };
                let tag = format!("ngtl{}_", self.values);
                for (port, ty, expr) in crate::timeline::emit(&mut self.code, &tag, &time, *unit, channels, keys) {
                    self.put(node, port, ty, expr, None, false);
                }
            }
            SwitchTime => self.put(
                node,
                "value",
                ValueType::Float,
                format!("select({},{},{}<{})", input("after").expr, input("before").expr, input("time").expr, input("switch_time").expr),
                None,
                false,
            ),
            Gradient { mode } => {
                let mode = match mode {
                    GradientMode::Linear => 0,
                    GradientMode::Radial => 1,
                    GradientMode::Conic => 2,
                };
                let factor = format!(
                    "ng_gradient({},{},{},{},{mode}u)",
                    input("coordinate").expr,
                    input("start").expr,
                    input("end").expr,
                    input("falloff").expr,
                );
                let a = input("a").expr;
                let b = input("b").expr;
                self.put(node, "factor", ValueType::Float, factor, None, false);
                let factor = self.symbols[&PortRef::new(&node.id, "factor")].expr.clone();
                self.put(
                    node,
                    "color",
                    ValueType::Color,
                    format!("mix({a},{b},{factor})"),
                    None,
                    false,
                );
            }
            ApplyMask => {
                let c = input("color").expr;
                let mask = format!("clamp({},0.0,1.0)", input("coverage").expr);
                let expr = if self.document.alpha_mode == AlphaMode::Premultiplied {
                    format!("({c}*{mask})")
                } else {
                    format!("vec4<f32>({c}.rgb,{c}.a*{mask})")
                };
                self.put(node, "color", ValueType::Color, expr, None, false);
            }
            Select { value_type } => {
                let condition = input("condition").expr;
                let a = input("true_value").expr;
                let b = input("false_value").expr;
                let expr = if *value_type == ValueType::Bool {
                    format!("(({condition}&&{a})||(!{condition}&&{b}))")
                } else {
                    format!("select({b},{a},{condition})")
                };
                self.put(node, "value", *value_type, expr, None, false);
            }
            SdfCircle => self.put(
                node,
                "distance",
                ValueType::DistancePixels,
                format!(
                    "length({}-{})-max({},0.0)",
                    input("position").expr,
                    input("center").expr,
                    input("radius").expr
                ),
                None,
                false,
            ),
            SdfArc => self.put(
                node,
                "distance",
                ValueType::DistancePixels,
                format!("ng_arc({}-{},{},{},{},{})", input("position").expr, input("center").expr, input("radius").expr, input("start_angle").expr, input("end_angle").expr, input("width").expr),
                None,
                false,
            ),
            SdfTriangle => self.put(
                node,
                "distance",
                ValueType::DistancePixels,
                format!("ng_polygon(ng_rotate2({}-{},-{}*0.017453292519943295),{},3.0)", input("position").expr, input("center").expr, input("rotation").expr, input("radius").expr),
                None,
                false,
            ),
            SdfPolygon => self.put(
                node,
                "distance",
                ValueType::DistancePixels,
                format!("ng_polygon(ng_rotate2({}-{},-{}*0.017453292519943295),{}, {})", input("position").expr, input("center").expr, input("rotation").expr, input("radius").expr, input("sides").expr),
                None,
                false,
            ),
            SdfRoundedRectangle => self.put(
                node,
                "distance",
                ValueType::DistancePixels,
                format!(
                    "ng_rounded_rect({}-{}, {}, {})",
                    input("position").expr,
                    input("center").expr,
                    input("half_size").expr,
                    input("radius").expr
                ),
                None,
                false,
            ),
            SdfLine | SdfCapsule => {
                let radius = if matches!(node.operation, SdfLine) {
                    format!("({}*0.5)", input("width").expr)
                } else {
                    input("radius").expr
                };
                self.put(
                    node,
                    "distance",
                    ValueType::DistancePixels,
                    format!(
                        "ng_segment({}, {}, {})-max({radius},0.0)",
                        input("position").expr,
                        input("a").expr,
                        input("b").expr
                    ),
                    None,
                    false,
                );
            }
            SdfUnion | SdfIntersection | SdfDifference => {
                let a = input("a").expr;
                let b = input("b").expr;
                let expr = match node.operation {
                    SdfUnion => format!("min({a},{b})"),
                    SdfIntersection => format!("max({a},{b})"),
                    _ => format!("max({a},-{b})"),
                };
                self.put(
                    node,
                    "distance",
                    ValueType::DistancePixels,
                    expr,
                    None,
                    false,
                );
            }
            SdfSmoothUnion => self.put(
                node,
                "distance",
                ValueType::DistancePixels,
                format!(
                    "ng_smooth_union({}, {}, {})",
                    input("a").expr,
                    input("b").expr,
                    input("smoothness").expr
                ),
                None,
                false,
            ),
            SdfFill => self.put(
                node,
                "coverage",
                ValueType::Float,
                format!("ng_fill({})", input("distance").expr),
                None,
                false,
            ),
            SdfStroke => self.put(
                node,
                "coverage",
                ValueType::Float,
                format!(
                    "ng_stroke({}, {})",
                    input("distance").expr,
                    input("width").expr
                ),
                None,
                false,
            ),
            ColorOutput => {}
            Unsupported { .. } => unreachable!(),
        }
        Ok(())
    }
}
fn literal(ty: ValueType, value: &[f32]) -> String {
    if ty.dimensions() == 1 {
        format!("{:?}", value[0])
    } else {
        format!(
            "{}({})",
            ty.wgsl(),
            value
                .iter()
                .map(|v| format!("{v:?}"))
                .collect::<Vec<_>>()
                .join(",")
        )
    }
}
fn bounded(ty: ValueType, expr: String) -> String {
    format!("clamp({expr},{}(-1.0e12),{}(1.0e12))", ty.wgsl(), ty.wgsl())
}
fn math_expr(op: MathOp, ty: ValueType, args: &BTreeMap<&str, Symbol>) -> String {
    let get = |n: &str| args[n].expr.as_str();
    use MathOp::*;
    match op {
        Add | Subtract | Multiply => format!(
            "({}{}{})",
            get("a"),
            match op {
                Add => "+",
                Subtract => "-",
                _ => "*",
            },
            get("b")
        ),
        Divide => format!("ng_div{}({}, {})", ty.dimensions(), get("a"), get("b")),
        Modulo => format!("ng_mod{}({}, {})", ty.dimensions(), get("a"), get("b")),
        Min | Max | Dot => format!(
            "{}({}, {})",
            match op {
                Min => "min",
                Max => "max",
                _ => "dot",
            },
            get("a"),
            get("b")
        ),
        Abs | Sin | Cos | Floor | Fract | Length => format!(
            "{}({})",
            match op {
                Abs => "abs",
                Sin => "sin",
                Cos => "cos",
                Floor => "floor",
                Fract => "fract",
                _ => "length",
            },
            get("value")
        ),
        Sqrt => format!("sqrt(max({},{}(0.0)))", get("value"), ty.wgsl()),
        Normalize => format!("({}/max(length({}),1.0e-6))", get("value"), get("value")),
        Clamp => format!(
            "clamp({},min({},{}),max({},{}))",
            get("value"),
            get("min"),
            get("max"),
            get("min"),
            get("max")
        ),
        Lerp => format!("mix({},{},{})", get("a"), get("b"), get("factor")),
        Smoothstep => format!(
            "ng_smooth{}({},{},{})",
            ty.dimensions(),
            get("edge0"),
            get("edge1"),
            get("value")
        ),
    }
}
fn fold_math(op: MathOp, ty: ValueType, args: &BTreeMap<&str, Symbol>) -> Option<Vec<f32>> {
    if args.values().any(|s| s.constant.is_none()) {
        return None;
    }
    let at = |n: &str, i: usize| args[n].constant.as_ref().unwrap()[i];
    let mut values = vec![];
    use MathOp::*;
    if matches!(op, Dot | Length | Normalize) {
        let names = if op == Dot {
            ("a", "b")
        } else {
            ("value", "value")
        };
        let sum = (0..ty.dimensions())
            .map(|i| at(names.0, i) * at(names.1, i))
            .sum::<f32>();
        return Some(if op == Dot {
            vec![sum.clamp(-NUMBER_LIMIT, NUMBER_LIMIT)]
        } else if op == Length {
            vec![sum.sqrt().min(NUMBER_LIMIT)]
        } else {
            (0..ty.dimensions())
                .map(|i| {
                    (at("value", i) / sum.sqrt().max(DIV_EPSILON))
                        .clamp(-NUMBER_LIMIT, NUMBER_LIMIT)
                })
                .collect()
        });
    }
    for i in 0..ty.dimensions() {
        let value = match op {
            Add => at("a", i) + at("b", i),
            Subtract => at("a", i) - at("b", i),
            Multiply => at("a", i) * at("b", i),
            Divide => {
                if at("b", i).abs() <= DIV_EPSILON {
                    0.0
                } else {
                    at("a", i) / at("b", i)
                }
            }
            Modulo => {
                let divisor = at("b", i).abs();
                if divisor <= DIV_EPSILON {
                    0.0
                } else {
                    at("a", i) - (at("a", i) / divisor).floor() * divisor
                }
            }
            Min => at("a", i).min(at("b", i)),
            Max => at("a", i).max(at("b", i)),
            Abs => at("value", i).abs(),
            Sin => at("value", i).sin(),
            Cos => at("value", i).cos(),
            Sqrt => at("value", i).max(0.0).sqrt(),
            Floor => at("value", i).floor(),
            Fract => at("value", i) - at("value", i).floor(),
            Clamp => at("value", i).clamp(
                at("min", i).min(at("max", i)),
                at("min", i).max(at("max", i)),
            ),
            Lerp => motion_effects::scalar::lerp(at("a", i), at("b", i), at("factor", 0)),
            Smoothstep => {
                let lo = at("edge0", i).min(at("edge1", i));
                let hi = at("edge0", i).max(at("edge1", i));
                if hi - lo <= DIV_EPSILON {
                    if at("value", i) >= lo {
                        1.0
                    } else {
                        0.0
                    }
                } else {
                    let t = ((at("value", i) - lo) / (hi - lo)).clamp(0.0, 1.0);
                    t * t * (3.0 - 2.0 * t)
                }
            }
            _ => unreachable!(),
        };
        values.push(value.clamp(-NUMBER_LIMIT, NUMBER_LIMIT));
    }
    Some(values)
}
fn helpers(alpha: AlphaMode) -> String {
    let mut code = String::new();
    for (n, ty) in [(1, "f32"), (2, "vec2<f32>"), (3, "vec3<f32>")] {
        code.push_str(&format!("fn ng_div{n}(a:{ty},b:{ty})->{ty}{{let d=select(max(b,{ty}(1.0e-6)),min(b,{ty}(-1.0e-6)),b<{ty}(0.0));return select(a/d,{ty}(0.0),abs(b)<={ty}(1.0e-6));}}\nfn ng_mod{n}(a:{ty},b:{ty})->{ty}{{let d=max(abs(b),{ty}(1.0e-6));return select(a-floor(a/d)*d,{ty}(0.0),abs(b)<={ty}(1.0e-6));}}\nfn ng_smooth{n}(a:{ty},b:{ty},v:{ty})->{ty}{{let lo=min(a,b);let hi=max(a,b);let t=clamp((v-lo)/max(hi-lo,{ty}(1.0e-6)),{ty}(0.0),{ty}(1.0));return select(t*t*({ty}(3.0)-{ty}(2.0)*t),select({ty}(0.0),{ty}(1.0),v>=lo),hi-lo<={ty}(1.0e-6));}}\n"));
    }
    code.push_str(if alpha==AlphaMode::Premultiplied{"fn ng_to_straight(c:vec4<f32>)->vec4<f32>{return straight(c);}\nfn ng_from_straight(c:vec4<f32>)->vec4<f32>{return vec4<f32>(c.rgb*c.a,c.a);}\n"}else{"fn ng_to_straight(c:vec4<f32>)->vec4<f32>{return c;}\nfn ng_from_straight(c:vec4<f32>)->vec4<f32>{return c;}\n"});
    code.push_str(r#"fn ng_rounded_rect(p:vec2<f32>,half_size:vec2<f32>,radius:f32)->f32{let h=max(half_size,vec2<f32>(0.0));let r=clamp(radius,0.0,min(h.x,h.y));let q=abs(p)-h+vec2<f32>(r);return length(max(q,vec2<f32>(0.0)))+min(max(q.x,q.y),0.0)-r;}
fn ng_segment(p:vec2<f32>,a:vec2<f32>,b:vec2<f32>)->f32{let ba=b-a;let h=clamp(dot(p-a,ba)/max(dot(ba,ba),1.0e-12),0.0,1.0);return length(p-a-ba*h);}
fn ng_smooth_union(a:f32,b:f32,k:f32)->f32{if k<=1.0e-6{return min(a,b);}let h=clamp(0.5+0.5*(b-a)/k,0.0,1.0);return mix(b,a,h)-k*h*(1.0-h);}
fn ng_fill(d:f32)->f32{let w=max(fwidth(d),1.0e-5);return 1.0-smoothstep(-w*0.5,w*0.5,d);}
fn ng_stroke(d:f32,width:f32)->f32{let w=max(fwidth(d),1.0e-5);let edge=abs(d)-max(width,0.0)*0.5;return 1.0-smoothstep(-w*0.5,w*0.5,edge);}
"#);
    code
}
