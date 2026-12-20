use crate::{ColorBlendMode, Error, ErrorCode, Result};
use motion_effects::{AlphaMode, WorkingSpace};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs::File, io::Read, path::Path};

pub const GRAPH_FORMAT_VERSION: u32 = 1;
pub const INPUT_DEFAULTS_FORMAT_VERSION: u32 = 2;
pub const MAX_DOCUMENT_BYTES: usize = crate::images::MAX_GRAPH_FILE_BYTES;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueType {
    Shape,
    Instances,
    Field,
    Float,
    Vec2,
    Vec3,
    Color,
    Bool,
    Image,
    DistancePixels,
}
impl ValueType {
    pub(crate) fn wgsl(self) -> &'static str {
        match self {
            Self::Shape => "ng_shape",
            Self::Instances => "ng_instance",
            Self::Field => "f32",
            Self::Float | Self::DistancePixels => "f32",
            Self::Vec2 => "vec2<f32>",
            Self::Vec3 => "vec3<f32>",
            Self::Color => "vec4<f32>",
            Self::Bool => "bool",
            Self::Image => "image",
        }
    }
    pub(crate) fn dimensions(self) -> usize {
        match self {
            Self::Vec2 => 2,
            Self::Vec3 => 3,
            Self::Color => 4,
            _ => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageSource {
    Input,
    Source,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SampleCoordinates {
    Pixels,
    Uv,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MathOp {
    Add,
    Subtract,
    Multiply,
    Divide,
    Min,
    Max,
    Abs,
    Sin,
    Cos,
    Sqrt,
    Floor,
    Fract,
    Clamp,
    Lerp,
    Smoothstep,
    Dot,
    Length,
    Normalize,
    Modulo,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompareMode {
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OscillatorMode {
    Sine,
    Triangle,
    Saw,
    Square,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FalloffMode {
    Linear,
    Smooth,
    Step,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorOp {
    Invert,
    Mix,
    Multiply,
    Screen,
    SrgbEncode,
    SrgbDecode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GradientMode {
    Linear,
    Radial,
    Conic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoiseMode {
    Value,
    Perlin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GlyphIndexMode {
    #[default]
    Integer,
    Normalized,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum NodeOp {
    Group {
        graph: Box<NodeGroup>,
    },
    GroupInput {
        ports: BTreeMap<String, GroupPort>,
    },
    GroupOutput {
        ports: BTreeMap<String, GroupPort>,
    },
    Time,
    Clock,
    ImageCoordinates,
    FrameIndex,
    Resolution,
    Position,
    Uv,
    UvMapping,
    UvWarp { mode: String },
    Image {
        source: ImageSource,
    },
    ImageAsset {
        image: String,
    },
    Text {
        text: String,
        font: String,
        align: TextAlign,
        image: String,
    },
    GlyphAt {
        text: String,
        font: String,
        image: String,
        #[serde(default)]
        index_mode: GlyphIndexMode,
    },
    SampleImage {
        coordinates: SampleCoordinates,
    },
    Float {
        value: f32,
    },
    Vec2 {
        value: [f32; 2],
    },
    Vec3 {
        value: [f32; 3],
    },
    Color {
        value: [f32; 4],
    },
    Bool {
        value: bool,
    },
    Parameter {
        parameter: String,
    },
    Math {
        operation: MathOp,
        value_type: ValueType,
    },
    Splat {
        value_type: ValueType,
    },
    CombineVec2,
    CombineVec3,
    CombineColor,
    SplitColor,
    ColorMath {
        operation: ColorOp,
    },
    Gradient {
        mode: GradientMode,
    },
    Noise {
        mode: NoiseMode,
        octaves: u8,
    },
    #[serde(rename = "transform_2d")]
    Transform2D,
    Atan2,
    SplitVec2,
    SplitVec3,
    SdfGlow,
    ColorRamp { mode: FalloffMode },
    #[serde(rename = "transform_3d")]
    Transform3D,
    #[serde(rename = "project_3d")]
    Project3D,
    Mirror,
    PolarRepeat,
    Tile,
    PathRepeat,
    InstanceShape,
    PathShape { knots: Vec<[[f32; 2]; 3]>, closed: bool, uniform: bool, aspect: f32, cap: String, join: String },
    ShapeMerge,
    ShapeSelect,
    ShapeList { count: String },
    PathDeform { mode: String },
    PathInput { slot: String },
    PathCoverage { mode: String },
    PathSample,
    ShapeTransform,
    InstanceLocal,
    InstanceSurface,
    InstanceImage,
    InstancePath,
    InstanceAlongPath,
    InstanceSpline { knots: Vec<[[f32; 2]; 3]>, closed: bool, uniform: bool, aspect: f32 },
    InstanceGrid,
    InstanceRing,
    InstanceSelector { mode: String },
    InstanceText { text: String, font: String, image: String, unit: String, alphabet: String },
    CharacterContext,
    CharacterReplace { mode: String },
    InstanceContext,
    InstanceLinear,
    InstanceNoise,
    InstanceRandom,
    InstanceLayer { mode: String },
    InstancePathField { knots: Vec<[[f32; 2]; 3]>, closed: bool, uniform: bool, aspect: f32 },
    InstanceSdf,
    InstanceFieldMix { mode: String },
    InstanceRemap { mode: String },
    InstanceFieldPreview,
    InstanceWave,
    InstanceRadial,
    InstanceField,
    InstanceTransform,
    InstanceRead,
    InstanceConnect,
    InstanceCollision,
    InstanceBounds,
    InstanceHistory { mode: String },
    InstanceMorph,
    InstanceRender,
    IndexContext,
    TimeControl { mode: String },
    EaseCurve,
    Dynamics { mode: String },
    Stagger,
    Random,
    Oscillator {
        mode: OscillatorMode,
    },
    Falloff {
        mode: FalloffMode,
    },
    Compare {
        mode: CompareMode,
    },
    SwitchTime,
    Timeline {
        unit: crate::TimelineUnit,
        channels: Vec<crate::TimelineChannel>,
        keys: Vec<crate::TimelineKey>,
    },
    Blend {
        mode: ColorBlendMode,
    },
    ApplyMask,
    Select {
        value_type: ValueType,
    },
    SdfCircle,
    SdfArc,
    SdfTriangle,
    SdfPolygon,
    SdfRoundedRectangle,
    SdfLine,
    SdfCapsule,
    SdfUnion,
    SdfIntersection,
    SdfDifference,
    SdfSmoothUnion,
    SdfFill,
    SdfStroke,
    ImagePass,
    Blur { mode: String },
    Convolution { mode: String },
    Morphology { mode: String },
    Downsample { factor: String },
    ImageFeedback { count: String, interval: String, mode: String },
    ColorOutput,
    /// Known future/PC capabilities remain explicit and block N1 compilation.
    Unsupported {
        feature: String,
    },
}
impl NodeOp {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Group { .. } => "group",
            Self::GroupInput { .. } => "group_input",
            Self::GroupOutput { .. } => "group_output",
            Self::Time => "time",
            Self::Clock => "clock",
            Self::ImageCoordinates => "image_coordinates",
            Self::FrameIndex => "frame_index",
            Self::Resolution => "resolution",
            Self::Position => "position",
            Self::Uv => "uv",
            Self::UvMapping => "uv_mapping",
            Self::UvWarp { .. } => "uv_warp",
            Self::Image { .. } => "image",
            Self::ImageAsset { .. } => "image_asset",
            Self::Text { .. } => "text",
            Self::GlyphAt { .. } => "glyph_at",
            Self::SampleImage { .. } => "sample_image",
            Self::Float { .. } => "float",
            Self::Vec2 { .. } => "vec2",
            Self::Vec3 { .. } => "vec3",
            Self::Color { .. } => "color",
            Self::Bool { .. } => "bool",
            Self::Parameter { .. } => "parameter",
            Self::Math { .. } => "math",
            Self::Splat { .. } => "splat",
            Self::CombineVec2 => "combine_vec2",
            Self::CombineVec3 => "combine_vec3",
            Self::CombineColor => "combine_color",
            Self::SplitColor => "split_color",
            Self::ColorMath { .. } => "color_math",
            Self::Gradient { .. } => "gradient",
            Self::Noise { .. } => "noise",
            Self::Transform2D => "transform_2d",
            Self::Atan2 => "atan2",
            Self::SplitVec2 => "split_vec2",
            Self::SplitVec3 => "split_vec3",
            Self::SdfGlow => "sdf_glow",
            Self::ColorRamp { .. } => "color_ramp",
            Self::Transform3D => "transform_3d",
            Self::Project3D => "project_3d",
            Self::Mirror => "mirror",
            Self::PolarRepeat => "polar_repeat",
            Self::Tile => "tile",
            Self::PathRepeat => "path_repeat",
            Self::InstanceShape => "instance_shape",
            Self::PathShape { .. } => "path_shape",
            Self::ShapeMerge => "shape_merge",
            Self::ShapeSelect => "shape_select",
            Self::ShapeList { .. } => "shape_list",
            Self::PathDeform { .. } => "path_deform",
            Self::PathInput { .. } => "path_input",
            Self::PathCoverage { .. } => "path_coverage",
            Self::PathSample => "path_sample",
            Self::ShapeTransform => "shape_transform",
            Self::InstanceLocal => "instance_local",
            Self::InstanceSurface => "instance_surface",
            Self::InstanceImage => "instance_image",
            Self::InstancePath => "instance_path",
            Self::InstanceAlongPath => "instance_along_path",
            Self::InstanceSpline { .. } => "instance_spline",
            Self::InstanceGrid => "instance_grid",
            Self::InstanceRing => "instance_ring",
            Self::InstanceSelector { .. } => "instance_selector",
            Self::InstanceText { .. } => "instance_text",
            Self::CharacterContext => "character_context",
            Self::CharacterReplace { .. } => "character_replace",
            Self::InstanceContext => "instance_context",
            Self::InstanceLinear => "instance_linear",
            Self::InstanceNoise => "instance_noise",
            Self::InstanceRandom => "instance_random",
            Self::InstanceLayer { .. } => "instance_layer",
            Self::InstancePathField { .. } => "instance_path_field",
            Self::InstanceSdf => "instance_sdf",
            Self::InstanceFieldMix { .. } => "instance_field_mix",
            Self::InstanceRemap { .. } => "instance_remap",
            Self::InstanceFieldPreview => "instance_field_preview",
            Self::InstanceWave => "instance_wave",
            Self::InstanceRadial => "instance_radial",
            Self::InstanceField => "instance_field",
            Self::InstanceTransform => "instance_transform",
            Self::InstanceRead => "instance_read",
            Self::InstanceConnect => "instance_connect",
            Self::InstanceCollision => "instance_collision",
            Self::InstanceBounds => "instance_bounds",
            Self::InstanceHistory { .. } => "instance_history",
            Self::InstanceMorph => "instance_morph",
            Self::InstanceRender => "instance_render",
            Self::IndexContext => "index_context",
            Self::TimeControl { .. } => "time_control",
            Self::EaseCurve => "ease_curve",
            Self::Dynamics { .. } => "dynamics",
            Self::Stagger => "stagger",
            Self::Random => "random",
            Self::Oscillator { .. } => "oscillator",
            Self::Falloff { .. } => "falloff",
            Self::Compare { .. } => "compare",
            Self::SwitchTime => "switch_time",
            Self::Timeline { .. } => "timeline",
            Self::Blend { .. } => "blend",
            Self::ApplyMask => "apply_mask",
            Self::Select { .. } => "select",
            Self::SdfCircle => "sdf_circle",
            Self::SdfArc => "sdf_arc",
            Self::SdfTriangle => "sdf_triangle",
            Self::SdfPolygon => "sdf_polygon",
            Self::SdfRoundedRectangle => "sdf_rounded_rectangle",
            Self::SdfLine => "sdf_line",
            Self::SdfCapsule => "sdf_capsule",
            Self::SdfUnion => "sdf_union",
            Self::SdfIntersection => "sdf_intersection",
            Self::SdfDifference => "sdf_difference",
            Self::SdfSmoothUnion => "sdf_smooth_union",
            Self::SdfFill => "sdf_fill",
            Self::SdfStroke => "sdf_stroke",
            Self::ImagePass => "image_pass",
            Self::Blur { .. } => "blur",
            Self::Convolution { .. } => "convolution",
            Self::Morphology { .. } => "morphology",
            Self::Downsample { .. } => "downsample",
            Self::ImageFeedback { .. } => "image_feedback",
            Self::ColorOutput => "color_output",
            Self::Unsupported { .. } => "unsupported",
        }
    }
    pub fn title(&self) -> (&'static str, &'static str) {
        match self {
            Self::Group { .. } => ("节点组", "Node Group"),
            Self::GroupInput { .. } => ("组输入", "Group Input"),
            Self::GroupOutput { .. } => ("组输出", "Group Output"),
            Self::Time => ("时间", "Time"),
            Self::Clock => ("时间", "Clock"),
            Self::ImageCoordinates => ("图像坐标", "Image Coordinates"),
            Self::FrameIndex => ("帧（含小数）", "Frame Index"),
            Self::Resolution => ("图层尺寸", "Resolution"),
            Self::Position => ("位置（像素）", "Position (pixels)"),
            Self::Uv => ("UV", "UV"),
            Self::UvMapping => ("UV 映射", "UV Mapping"),
            Self::UvWarp { .. } => ("位移与扭曲", "UV Warp"),
            Self::Image { .. } => ("图层图像", "Image"),
            Self::ImageAsset { .. } => ("图像资源", "Image Asset"),
            Self::Text { .. } => ("文本", "Text"),
            Self::GlyphAt { .. } => ("按索引取字形", "Glyph At"),
            Self::SampleImage { .. } => ("采样图像", "Sample Image"),
            Self::Float { .. } => ("浮点常量", "Float"),
            Self::Vec2 { .. } => ("二维向量", "Vector 2"),
            Self::Vec3 { .. } => ("三维向量", "Vector 3"),
            Self::Color { .. } => ("颜色常量", "Color"),
            Self::Bool { .. } => ("开关常量", "Boolean"),
            Self::Parameter { .. } => ("公开参数", "Public Parameter"),
            Self::Math { .. } => ("数学", "Math"),
            Self::Splat { .. } => ("标量扩展", "Splat"),
            Self::CombineVec2 => ("组合二维向量", "Combine Vector 2"),
            Self::CombineVec3 => ("组合三维向量", "Combine Vector 3"),
            Self::CombineColor => ("组合颜色", "Combine Color"),
            Self::SplitColor => ("拆分颜色", "Split Color"),
            Self::ColorMath { .. } => ("颜色运算", "Color Math"),
            Self::Gradient { .. } => ("渐变", "Gradient"),
            Self::Noise { .. } => ("噪声", "Noise"),
            Self::Transform2D => ("像素变换", "Transform 2D"),
            Self::Atan2 => ("极角", "Atan2"),
            Self::SplitVec2 => ("拆分二维向量", "Split Vector 2"),
            Self::SplitVec3 => ("拆分三维向量", "Split Vector 3"),
            Self::SdfGlow => ("距离场发光", "SDF Glow"),
            Self::ColorRamp { .. } => ("多色色阶", "Color Ramp"),
            Self::Transform3D => ("三维变换", "Transform 3D"),
            Self::Project3D => ("透视投影", "Perspective Projection"),
            Self::Mirror => ("镜像", "Mirror"),
            Self::PolarRepeat => ("极坐标重复", "Polar Repeat"),
            Self::Tile => ("网格重复", "Tile"),
            Self::PathRepeat => ("曲线重复", "Path Repeat"),
            Self::InstanceShape => ("实例图元", "Instance Shape"),
            Self::PathShape { .. } => ("路径图元", "Path Shape"),
            Self::ShapeMerge => ("图元合并", "Shape Merge"),
            Self::ShapeSelect => ("图元选择器", "Shape Selector"),
            Self::ShapeList { .. } => ("图元列表", "Shape List"),
            Self::PathDeform { .. } => ("路径变形", "Path Deform"),
            Self::PathInput { .. } => ("路径输入", "Path Input"),
            Self::PathCoverage { .. } => ("路径遮罩", "Path Coverage"),
            Self::PathSample => ("路径采样", "Path Sample"),
            Self::ShapeTransform => ("图元变换", "Shape Transform"),
            Self::InstanceLocal => ("图元坐标", "Instance Local Coordinates"),
            Self::InstanceSurface => ("自定义图元", "Instance Surface"),
            Self::InstanceImage => ("图像图元", "Instance Image"),
            Self::InstancePath => ("实例路径", "Instance Path"),
            Self::InstanceAlongPath => ("沿路径分布", "Distribute Along Path"),
            Self::InstanceSpline { .. } => ("多段路径", "Instance Spline"),
            Self::InstanceGrid => ("实例网格", "Instance Grid"),
            Self::InstanceRing => ("实例环形", "Instance Ring"),
            Self::InstanceSelector { .. } => ("实例选择器", "Instance Selector"),
            Self::InstanceText { .. } => ("文字实例", "Text Instances"),
            Self::CharacterContext => ("字符属性", "Character Attributes"),
            Self::CharacterReplace { .. } => ("字符替换", "Character Replacement"),
            Self::InstanceContext => ("实例上下文", "Instance Context"),
            Self::InstanceLinear => ("实例线性场", "Instance Linear"),
            Self::InstanceNoise => ("实例噪声场", "Instance Noise"),
            Self::InstanceRandom => ("实例随机场", "Instance Random"),
            Self::InstanceLayer { .. } => ("实例图层场", "Instance Layer"),
            Self::InstancePathField { .. } => ("实例路径场", "Instance PathField"),
            Self::InstanceSdf => ("实例形状场", "Instance Sdf"),
            Self::InstanceFieldMix { .. } => ("混合场", "Instance FieldMix"),
            Self::InstanceRemap { .. } => ("场重映射", "Instance Remap"),
            Self::InstanceFieldPreview => ("场预览", "Instance FieldPreview"),
            Self::InstanceWave => ("实例波浪场", "Instance Wave Field"),
            Self::InstanceRadial => ("实例距离场", "Instance Radial Field"),
            Self::InstanceField => ("数值转场权重", "Instance Field"),
            Self::InstanceTransform => ("实例影响器", "Instance Transform"),
            Self::InstanceRead => ("实例属性", "Read Instance"),
            Self::InstanceConnect => ("实例连接", "Connect Instances"),
            Self::InstanceCollision => ("实例碰撞", "Instance Collision"),
            Self::InstanceBounds => ("边界避让", "Bounds Separation"),
            Self::InstanceHistory { .. } => ("实例历史", "Instance History"),
            Self::InstanceMorph => ("实例重映射", "Remap Instances"),
            Self::InstanceRender => ("渲染实例", "Instance Render"),
            Self::IndexContext => ("索引上下文", "Index Context"),
            Self::TimeControl { .. } => ("时间控制", "Time Control"),
            Self::EaseCurve => ("缓动曲线", "Ease Curve"),
            Self::Dynamics { .. } => ("动态行为", "Dynamics"),
            Self::Stagger => ("错帧", "Stagger"),
            Self::Random => ("随机", "Random"),
            Self::Oscillator { .. } => ("振荡器", "Oscillator"),
            Self::Falloff { .. } => ("衰减", "Falloff"),
            Self::Compare { .. } => ("比较", "Compare"),
            Self::SwitchTime => ("时间切换", "Switch (Time)"),
            Self::Timeline { .. } => ("时间表", "Timeline"),
            Self::Blend { .. } => ("颜色合成", "Blend"),
            Self::ApplyMask => ("应用覆盖率", "Apply Mask"),
            Self::Select { .. } => ("选择", "Select"),
            Self::SdfCircle => ("SDF圆", "SDF Circle"),
            Self::SdfArc => ("SDF圆弧", "SDF Arc"),
            Self::SdfTriangle => ("SDF三角形", "SDF Triangle"),
            Self::SdfPolygon => ("SDF多边形", "SDF Polygon"),
            Self::SdfRoundedRectangle => ("SDF圆角矩形", "SDF Rounded Rectangle"),
            Self::SdfLine => ("SDF线段", "SDF Line"),
            Self::SdfCapsule => ("SDF胶囊", "SDF Capsule"),
            Self::SdfUnion => ("SDF并集", "SDF Union"),
            Self::SdfIntersection => ("SDF交集", "SDF Intersection"),
            Self::SdfDifference => ("SDF差集", "SDF Difference"),
            Self::SdfSmoothUnion => ("SDF平滑并集", "SDF Smooth Union"),
            Self::SdfFill => ("SDF填充", "SDF Fill"),
            Self::SdfStroke => ("SDF描边", "SDF Stroke"),
            Self::ImagePass => ("图像缓存", "Image Pass"),
            Self::Blur { .. } => ("模糊", "Blur"),
            Self::Convolution { .. } => ("卷积", "Convolution"),
            Self::Morphology { .. } => ("形态学", "Morphology"),
            Self::Downsample { .. } => ("降采样", "Downsample"),
            Self::ImageFeedback { .. } => ("图像反馈", "Image Feedback"),
            Self::ColorOutput => ("颜色输出", "Color Output"),
            Self::Unsupported { .. } => ("尚不支持", "Unsupported"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub id: String,
    /// Optional author-facing title; never used as a node or socket identity.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub display_name: String,
    pub version: u32,
    pub operation: NodeOp,
    #[serde(default)]
    pub position: [f32; 2],
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub collapsed: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub input_defaults: BTreeMap<String, InputValue>,
}
impl Node {
    pub fn new(id: impl Into<String>, operation: NodeOp) -> Self {
        Self {
            id: id.into(),
            display_name: String::new(),
            version: 1,
            operation,
            position: [0.0; 2],
            collapsed: false,
            input_defaults: BTreeMap::new(),
        }
    }
}

/// Stored fallback values. Connections always take precedence; values stay in
/// authoring space (straight RGBA for Color), just like constant nodes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum InputValue {
    Float(f32),
    Vec2([f32; 2]),
    Vec3([f32; 3]),
    Color([f32; 4]),
    Bool(bool),
    DistancePixels(f32),
}
impl InputValue {
    pub fn value_type(&self) -> ValueType {
        match self {
            Self::Float(_) => ValueType::Float,
            Self::Vec2(_) => ValueType::Vec2,
            Self::Vec3(_) => ValueType::Vec3,
            Self::Color(_) => ValueType::Color,
            Self::Bool(_) => ValueType::Bool,
            Self::DistancePixels(_) => ValueType::DistancePixels,
        }
    }
    pub fn components(&self) -> &[f32] {
        match self {
            Self::Float(v) | Self::DistancePixels(v) => std::slice::from_ref(v),
            Self::Vec2(v) => v,
            Self::Vec3(v) => v,
            Self::Color(v) => v,
            Self::Bool(_) => &[],
        }
    }
    pub fn set_component(&mut self, component: usize, value: f32) -> bool {
        let values: &mut [f32] = match self {
            Self::Float(v) | Self::DistancePixels(v) => std::slice::from_mut(v),
            Self::Vec2(v) => v,
            Self::Vec3(v) => v,
            Self::Color(v) => v,
            Self::Bool(v) => {
                if component != 0 || !matches!(value, 0.0 | 1.0) {
                    return false;
                }
                *v = value == 1.0;
                return true;
            }
        };
        if let Some(slot) = values.get_mut(component) {
            *slot = value;
            true
        } else {
            false
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroupPort {
    pub name: String,
    pub english_name: String,
    pub value_type: ValueType,
    pub semantic: crate::PortSemantic,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeGroup {
    pub name: String,
    pub english_name: String,
    pub nodes: Vec<Node>,
    pub connections: Vec<Connection>,
    pub input_node: String,
    pub output_node: String,
}
impl NodeGroup {
    pub fn ports(&self, output: bool) -> Result<&BTreeMap<String, GroupPort>> {
        let id = if output {
            &self.output_node
        } else {
            &self.input_node
        };
        match self
            .nodes
            .iter()
            .find(|node| node.id == *id)
            .map(|node| &node.operation)
        {
            Some(NodeOp::GroupInput { ports }) if !output => Ok(ports),
            Some(NodeOp::GroupOutput { ports }) if output => Ok(ports),
            _ => Err(Error::invalid(
                ErrorCode::UnknownNode,
                Some(id),
                None,
                "group boundary node is missing or has the wrong kind",
            )),
        }
    }
}
pub fn group_port<'a>(operation: &'a NodeOp, id: &str, output: bool) -> Option<&'a GroupPort> {
    match operation {
        NodeOp::Group { graph } => graph.ports(output).ok()?.get(id),
        NodeOp::GroupInput { ports } if output => ports.get(id),
        NodeOp::GroupOutput { ports } if !output => ports.get(id),
        _ => None,
    }
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PortRef {
    pub node: String,
    pub port: String,
}
impl PortRef {
    pub fn new(node: impl Into<String>, port: impl Into<String>) -> Self {
        Self {
            node: node.into(),
            port: port.into(),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Connection {
    pub from: PortRef,
    pub to: PortRef,
}
impl Connection {
    pub fn new(from_node: &str, from_port: &str, to_node: &str, to_port: &str) -> Self {
        Self {
            from: PortRef::new(from_node, from_port),
            to: PortRef::new(to_node, to_port),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicParameter {
    pub id: String,
    pub name: String,
    pub english_name: String,
    pub value_type: ValueType,
    pub default: [f32; 4],
    pub min: f32,
    pub max: f32,
    pub step: f32,
    #[serde(default)]
    pub units: String,
    #[serde(default)]
    pub animatable: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraphDocument {
    pub format_version: u32,
    pub id: String,
    pub name: String,
    pub english_name: String,
    pub working_space: WorkingSpace,
    pub alpha_mode: AlphaMode,
    pub nodes: Vec<Node>,
    pub connections: Vec<Connection>,
    pub public_parameters: Vec<PublicParameter>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub images: BTreeMap<String, crate::GraphImage>,
}
impl GraphDocument {
    pub fn minimum_format_version(&self) -> u32 {
        if !self.images.is_empty() || !self.referenced_images().is_empty() {
            return crate::IMAGE_ASSETS_FORMAT_VERSION;
        }
        fn uses_defaults(nodes: &[Node]) -> bool {
            nodes.iter().any(|node| !node.input_defaults.is_empty()
                || matches!(&node.operation, NodeOp::Group { graph } if uses_defaults(&graph.nodes)))
        }
        if uses_defaults(&self.nodes) {
            INPUT_DEFAULTS_FORMAT_VERSION
        } else {
            GRAPH_FORMAT_VERSION
        }
    }
    pub fn from_json(text: &str) -> Result<Self> {
        if text.len() > MAX_DOCUMENT_BYTES {
            return Err(Error::invalid(
                ErrorCode::Budget,
                None,
                None,
                "graph document exceeds its metadata and image file budget",
            ));
        }
        let mut value: serde_json::Value = serde_json::from_str(text)?;
        crate::images::preflight_json(&value, text.len())?;
        if let Some(version) = value.get("format_version").and_then(|v| v.as_u64()) {
            if !(GRAPH_FORMAT_VERSION as u64..=crate::IMAGE_ASSETS_FORMAT_VERSION as u64)
                .contains(&version)
            {
                return Err(Error::invalid(
                    ErrorCode::DocumentVersion,
                    None,
                    None,
                    "supported .msgraph versions are 1 through 3 (typed input defaults and embedded images)",
                ));
            }
        }
        if let Some(nodes) = value.get("nodes").and_then(|v| v.as_array()) {
            for node in nodes {
                let id = node.get("id").and_then(|v| v.as_str());
                if let Some(kind) = node.pointer("/operation/kind").and_then(|v| v.as_str()) {
                    let known = [
                        "group",
                        "group_input",
                        "group_output",
                        "time",
                        "frame_index",
                        "clock",
                        "image_coordinates",
                        "resolution",
                        "position",
                        "uv",
                        "uv_mapping",
                        "uv_warp",
                        "image",
                        "image_asset",
                        "text",
                        "glyph_at",
                        "sample_image",
                        "float",
                        "vec2",
                        "vec3",
                        "color",
                        "bool",
                        "parameter",
                        "math",
                        "splat",
                        "combine_vec2",
                        "combine_vec3",
                        "combine_color",
                        "split_color",
                        "color_math",
                        "gradient",
                        "noise",
                        "transform_2d",
                        "atan2",
                        "split_vec2",
                        "split_vec3",
                        "sdf_glow",
                        "color_ramp",
                        "transform_3d",
                        "project_3d",
                        "mirror",
                        "polar_repeat",
                        "tile",
                        "path_repeat",
                        "instance_shape",
                        "path_shape",
                        "shape_merge",
                        "shape_select",
                        "shape_list",
                        "path_deform",
                        "path_input",
                        "path_coverage",
                        "path_sample",
                        "shape_transform",
                        "instance_local",
                        "instance_surface",
                        "instance_image",
                        "instance_path",
                        "instance_along_path",
                        "instance_spline",
                        "instance_grid",
                        "instance_ring",
                        "instance_selector",
                        "instance_text",
                        "character_context",
                        "character_replace",
                        "instance_context",
                        "instance_linear",
                        "instance_noise",
                        "instance_random",
                        "instance_layer",
                        "instance_path_field",
                        "instance_sdf",
                        "instance_field_mix",
                        "instance_remap",
                        "instance_field_preview",
                        "instance_wave",
                        "instance_radial",
                        "instance_field",
                        "instance_transform",
                        "instance_read",
                        "instance_connect",
                        "instance_collision",
                        "instance_bounds",
                        "instance_history",
                        "instance_morph",
                        "instance_render",
                        "index_context",
                        "time_control",
                        "ease_curve",
                        "dynamics",
                        "stagger",
                        "random",
                        "oscillator",
                        "falloff",
                        "compare",
                        "switch_time",
                        "timeline",
                        "blend",
                        "apply_mask",
                        "select",
                        "sdf_circle",
                        "sdf_arc",
                        "sdf_triangle",
                        "sdf_polygon",
                        "sdf_rounded_rectangle",
                        "sdf_line",
                        "sdf_capsule",
                        "sdf_union",
                        "sdf_intersection",
                        "sdf_difference",
                        "sdf_smooth_union",
                        "sdf_fill",
                        "sdf_stroke",
                        "image_pass",
                        "blur",
                        "convolution",
                        "morphology",
                        "downsample",
                        "image_feedback",
                        "color_output",
                        "unsupported",
                    ];
                    if !known.contains(&kind) {
                        let (code, reason) = unsupported_reason(kind);
                        return Err(Error::invalid(
                            code,
                            id,
                            Some("operation.kind"),
                            format!("{kind}: {reason}"),
                        ));
                    }
                }
            }
        }
        // Preserve native codec/base64 causes across document loading.
        let images = crate::images::take_json_images(&mut value)?;
        let mut document: Self = serde_json::from_value(value)?;
        document.images = images;
        document.validate_images()?;
        if document.format_version < document.minimum_format_version() {
            return Err(Error::invalid(
                ErrorCode::DocumentVersion,
                None,
                None,
                "stored input defaults require .msgraph version 2",
            ));
        }
        Ok(document)
    }
    pub fn load(path: &Path) -> Result<Self> {
        let file = File::open(path)?;
        if file.metadata()?.len() > MAX_DOCUMENT_BYTES as u64 {
            return Err(Error::invalid(
                ErrorCode::Budget,
                None,
                None,
                "graph document exceeds its metadata and image file budget",
            ));
        }
        let mut text = String::new();
        file.take(MAX_DOCUMENT_BYTES as u64 + 1).read_to_string(&mut text)?;
        Self::from_json(&text)
    }
    pub fn to_json(&self) -> Result<String> {
        self.validate_images()?;
        self.validate_metadata_budget()?;
        let text = serde_json::to_string_pretty(self)? + "\n";
        // Reject NaN/Infinity serialized as null before touching source files.
        Self::from_json(&text)?;
        Ok(text)
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        crate::export::save_source(self, path)
    }
}
pub(crate) fn unsupported_reason(kind: &str) -> (ErrorCode, &'static str) {
    let reason = match kind {
        "world_position" | "normal" | "tangent" | "camera_distance" => {
            "SDK 6 image passes do not provide world-space fragment or mesh context"
        }
        "depth" | "depth_output" => {
            "scene depth input/output requires a host ABI that N1 does not implement"
        }
        "pbr" | "pbr_output" | "pbr_material_output" => {
            "material output requires the mesh/material renderer ABI"
        }
        "volume" | "ray_march" | "path_trace" | "sdf_3d" => {
            "PC-only/3D execution is outside the N1 portable image target"
        }
        _ => {
            return (
                ErrorCode::UnknownNode,
                "unknown node kind; nothing is silently removed",
            )
        }
    };
    (ErrorCode::UnsupportedNode, reason)
}
