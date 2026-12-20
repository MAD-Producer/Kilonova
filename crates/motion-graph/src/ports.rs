//! Additive port meaning and help. ValueType remains the shader's storage shape;
//! semantic units are known only for declared inputs and explicit source nodes.
use crate::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PortSemantic {
    Shape,
    Instances,
    Field,
    PositionPixels,
    Uv,
    SizePixels,
    DistancePixels,
    Color,
    Seconds,
    Frame,
    Angle,
    Index,
    CellIndex,
    Count,
    Scalar,
    Vector,
    Bool,
    Image,
}
impl PortSemantic {
    pub fn label(self) -> (&'static str, &'static str) {
        match self {
            Self::Shape => ("图形", "Shape"),
            Self::Instances => ("实例", "Instances"),
            Self::Field => ("场", "Field"),
            Self::PositionPixels => ("像素位置", "Position · px"),
            Self::Uv => ("归一化 UV", "Normalized UV"),
            Self::SizePixels => ("像素长度/尺寸", "Length / size · px"),
            Self::DistancePixels => ("有符号像素距离", "Signed distance · px"),
            Self::Color => ("颜色", "Color"),
            Self::Seconds => ("秒", "Seconds"),
            Self::Frame => ("帧（含小数）", "Frames · fractional"),
            Self::Angle => ("角度（度）", "Angle · degrees"),
            Self::Index => ("重复单元序号", "Repeat index"),
            Self::CellIndex => ("网格单元坐标", "Grid cell coordinate"),
            Self::Count => ("数量", "Count"),
            Self::Scalar => ("普通标量（单位未声明）", "Scalar · unspecified units"),
            Self::Vector => ("普通向量（单位未声明）", "Vector · unspecified units"),
            Self::Bool => ("开关", "Boolean"),
            Self::Image => ("图像句柄", "Image handle"),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct PortSpec {
    pub id: String,
    pub name: &'static str,
    pub english_name: &'static str,
    pub description: &'static str,
    pub english_description: &'static str,
    pub value_type: ValueType,
    pub semantic: PortSemantic,
}
#[derive(Clone, Debug, Serialize)]
pub struct PortSpecs {
    pub inputs: BTreeMap<String, PortSpec>,
    pub outputs: BTreeMap<String, PortSpec>,
}

/// Metadata is derived from the same node_ports shape contract used by N1.
pub fn node_port_specs(node: &Node, parameters: &[PublicParameter]) -> Result<PortSpecs> {
    let ports = node_ports(node, parameters)?;
    let build = |entries: BTreeMap<String, ValueType>, output| {
        entries
            .into_iter()
            .map(|(id, value_type)| {
                let semantic = semantic(&node.operation, &id, output, value_type, parameters);
                let (name, english_name, description, english_description) =
                    help(&node.operation, &id, output, semantic);
                (
                    id.clone(),
                    PortSpec {
                        id,
                        name,
                        english_name,
                        description,
                        english_description,
                        value_type,
                        semantic,
                    },
                )
            })
            .collect()
    };
    Ok(PortSpecs {
        inputs: build(ports.inputs, false),
        outputs: build(ports.outputs, true),
    })
}

fn generic(value_type: ValueType) -> PortSemantic {
    match value_type {
        ValueType::Shape => PortSemantic::Shape,
        ValueType::Instances => PortSemantic::Instances,
        ValueType::Field => PortSemantic::Field,
        ValueType::Float => PortSemantic::Scalar,
        ValueType::Vec2 | ValueType::Vec3 => PortSemantic::Vector,
        ValueType::Color => PortSemantic::Color,
        ValueType::Bool => PortSemantic::Bool,
        ValueType::Image => PortSemantic::Image,
        ValueType::DistancePixels => PortSemantic::DistancePixels,
    }
}
fn semantic(
    op: &NodeOp,
    id: &str,
    output: bool,
    value_type: ValueType,
    parameters: &[PublicParameter],
) -> PortSemantic {
    if let Some(port) = group_port(op, id, output) {
        return port.semantic;
    }
    use PortSemantic::*;
    match (op,id) {
        (NodeOp::InstanceLocal, "position") => return PositionPixels,
        (NodeOp::InstanceLocal, "uv") => return Uv,
        (NodeOp::InstanceSurface, "color") => return Color,
        (NodeOp::InstanceSurface, "half_size") => return SizePixels,
        (NodeOp::InstanceSurface, "shape") => return Shape,
        (NodeOp::InstanceImage, "image") => return Image,
        (NodeOp::InstanceImage, "half_size") => return SizePixels,
        (NodeOp::InstanceImage, "shape") => return Shape,
        (NodeOp::InstancePath | NodeOp::InstanceSpline { .. } | NodeOp::InstanceAlongPath, "shape") => return Shape,
        (NodeOp::InstanceAlongPath, "path") => return Shape,
        (NodeOp::InstanceAlongPath, "delay") => return Frame,
        (NodeOp::InstanceAlongPath, "speed") => return Scalar,
        (NodeOp::InstancePath, "start") => return Uv,
        (NodeOp::InstancePath, "control_a") => return Uv,
        (NodeOp::InstancePath, "control_b") => return Uv,
        (NodeOp::InstancePath, "end") => return Uv,
        (NodeOp::InstancePath | NodeOp::InstanceSpline { .. } | NodeOp::InstanceAlongPath, "copies") => return Count,
        (NodeOp::InstancePath | NodeOp::InstanceSpline { .. } | NodeOp::InstanceAlongPath, "offset") => return Scalar,
        (NodeOp::InstancePath | NodeOp::InstanceSpline { .. } | NodeOp::InstanceAlongPath, "align") => return Bool,
        (NodeOp::InstanceSpline { .. } | NodeOp::InstanceAlongPath, "cycle") => return Bool,
        (NodeOp::InstancePath | NodeOp::InstanceSpline { .. } | NodeOp::InstanceAlongPath, "instances") => return Instances,
        (NodeOp::ShapeMerge | NodeOp::ShapeSelect | NodeOp::ShapeTransform, "shape" | "a" | "b" | "source") => return Shape,
        (NodeOp::ShapeList { .. }, "index") => return Scalar,
        (NodeOp::ShapeList { .. }, _) | (NodeOp::PathSample | NodeOp::PathDeform { .. }, "path" | "shape") => return Shape,
        (NodeOp::PathDeform { .. }, "amplitude") => return SizePixels,
        (NodeOp::PathDeform { .. }, _) | (NodeOp::PathSample, "progress") => return Scalar,
        (NodeOp::PathSample, "position") => return SizePixels,
        (NodeOp::PathSample, "angle") => return Angle,
        (NodeOp::PathSample, "normal" | "tangent") => return Vector,
        (NodeOp::ShapeSelect, "index") => return Scalar,
        (NodeOp::ShapeTransform, "shift") => return SizePixels,
        (NodeOp::ShapeTransform, "rotation") => return Angle,
        (NodeOp::ShapeTransform, "scale") => return Vector,
        (NodeOp::PathShape { .. }, "shape") => return Shape,
        (NodeOp::PathShape { .. }, "half_size" | "width") => return SizePixels,
        (NodeOp::PathShape { .. }, "stroke" | "fill") => return Color,
        (NodeOp::PathShape { .. }, "start" | "end" | "offset") => return Scalar,
        (NodeOp::InstanceShape, "half_size") => return SizePixels,
        (NodeOp::InstanceShape, "radius") => return SizePixels,
        (NodeOp::InstanceShape, "color") => return Color,
        (NodeOp::InstanceShape, "shape") => return Shape,
        (NodeOp::InstanceGrid, "shape") => return Shape,
        (NodeOp::InstanceGrid, "grid") => return Count,
        (NodeOp::InstanceGrid, "spacing") => return SizePixels,
        (NodeOp::InstanceGrid, "center") => return Uv,
        (NodeOp::InstanceGrid, "instances") => return Instances,
        (NodeOp::InstanceRing, "shape") => return Shape,
        (NodeOp::InstanceRing, "copies") => return Count,
        (NodeOp::InstanceRing, "radius") => return SizePixels,
        (NodeOp::InstanceRing, "center") => return Uv,
        (NodeOp::InstanceRing, "angle") => return Angle,
        (NodeOp::InstanceRing, "instances") => return Instances,
        (NodeOp::InstanceContext, "seed") => return Scalar,
        (NodeOp::InstanceContext, "index") => return Index,
        (NodeOp::InstanceContext, "count") => return Count,
        (NodeOp::InstanceContext, "center") => return PositionPixels,
        (NodeOp::InstanceContext, "random") => return Scalar,
        (NodeOp::InstanceLinear, "start") => return Uv,
        (NodeOp::InstanceLinear, "end") => return Uv,
        (NodeOp::InstanceLinear, "field") => return Field,
        (NodeOp::InstanceLinear, "weight") => return Scalar,
        (NodeOp::InstanceNoise, "scale") => return Scalar,
        (NodeOp::InstanceNoise, "speed") => return Scalar,
        (NodeOp::InstanceNoise, "seed") => return Scalar,
        (NodeOp::InstanceNoise, "field") => return Field,
        (NodeOp::InstanceNoise, "weight") => return Scalar,
        (NodeOp::InstanceRandom, "seed") => return Scalar,
        (NodeOp::InstanceRandom, "field") => return Field,
        (NodeOp::InstanceRandom, "weight") => return Scalar,
        (NodeOp::InstanceLayer { .. }, "image") => return Image,
        (NodeOp::InstanceLayer { .. }, "field") => return Field,
        (NodeOp::InstanceLayer { .. }, "weight") => return Scalar,
        (NodeOp::InstancePathField { .. }, "radius") => return SizePixels,
        (NodeOp::InstancePathField { .. }, "field") => return Field,
        (NodeOp::InstancePathField { .. }, "weight") => return Scalar,
        (NodeOp::InstanceSdf, "distance") => return DistancePixels,
        (NodeOp::InstanceSdf, "feather") => return SizePixels,
        (NodeOp::InstanceSdf, "field") => return Field,
        (NodeOp::InstanceSdf, "weight") => return Scalar,
        (NodeOp::InstanceFieldMix { .. }, "a") => return Field,
        (NodeOp::InstanceFieldMix { .. }, "b") => return Field,
        (NodeOp::InstanceFieldMix { .. }, "field") => return Field,
        (NodeOp::InstanceFieldMix { .. }, "weight") => return Scalar,
        (NodeOp::InstanceRemap { .. }, "field") => return Field,
        (NodeOp::InstanceRemap { .. }, "low") => return Scalar,
        (NodeOp::InstanceRemap { .. }, "high") => return Scalar,
        (NodeOp::InstanceRemap { .. }, "out_low") => return Scalar,
        (NodeOp::InstanceRemap { .. }, "out_high") => return Scalar,
        (NodeOp::InstanceRemap { .. }, "weight") => return Scalar,
        (NodeOp::InstanceFieldPreview, "field") => return Field,
        (NodeOp::InstanceFieldPreview, "grid") => return Count,
        (NodeOp::InstanceFieldPreview, "color") => return Color,
        (NodeOp::InstanceWave, "frequency") => return Scalar,
        (NodeOp::InstanceWave, "delay") => return Seconds,
        (NodeOp::InstanceWave, "phase") => return Angle,
        (NodeOp::InstanceWave, "field") => return Field,
        (NodeOp::InstanceWave, "weight") => return Scalar,
        (NodeOp::InstanceRadial, "focus") => return Uv,
        (NodeOp::InstanceRadial, "radius") => return SizePixels,
        (NodeOp::InstanceRadial, "field") => return Field,
        (NodeOp::InstanceRadial, "weight") => return Scalar,
        (NodeOp::TimeControl { .. }, "time") => return Seconds,
        (NodeOp::TimeControl { .. }, "start") => return Seconds,
        (NodeOp::TimeControl { .. }, "duration") => return Seconds,
        (NodeOp::TimeControl { .. }, "index") => return Index,
        (NodeOp::TimeControl { .. }, "delay") => return Seconds,
        (NodeOp::TimeControl { .. }, "speed") => return Scalar,
        (NodeOp::TimeControl { .. }, "reverse") => return Bool,
        (NodeOp::TimeControl { .. }, "progress") => return Scalar,
        (NodeOp::TimeControl { .. }, "seconds") => return Seconds,
        (NodeOp::EaseCurve, "progress") => return Scalar,
        (NodeOp::EaseCurve, "control_a") => return Vector,
        (NodeOp::EaseCurve, "control_b") => return Vector,
        (NodeOp::EaseCurve, "value") => return Scalar,
        (NodeOp::EaseCurve, "field") => return Field,
        (NodeOp::Dynamics { .. }, "progress") => return Scalar,
        (NodeOp::Dynamics { .. }, "strength") => return Scalar,
        (NodeOp::Dynamics { .. }, "decay") => return Scalar,
        (NodeOp::Dynamics { .. }, "frequency") => return Scalar,
        (NodeOp::Dynamics { .. }, "value") => return Scalar,
        (NodeOp::Dynamics { .. }, "field") => return Field,
        (NodeOp::InstanceSelector { .. }, "start") => return Scalar,
        (NodeOp::InstanceSelector { .. }, "end") => return Scalar,
        (NodeOp::InstanceSelector { .. }, "step") => return Count,
        (NodeOp::InstanceSelector { .. }, "chance") => return Scalar,
        (NodeOp::InstanceSelector { .. }, "seed") => return Scalar,
        (NodeOp::InstanceSelector { .. }, "weight") => return Scalar,
        (NodeOp::InstanceSelector { .. }, "threshold") => return Scalar,
        (NodeOp::InstanceSelector { .. }, "softness") => return Scalar,
        (NodeOp::InstanceSelector { .. }, "invert") => return Bool,
        (NodeOp::InstanceSelector { .. }, "field") => return Field,
        (NodeOp::InstanceSelector { .. }, "value") => return Scalar,
        (NodeOp::InstanceSelector { .. }, "selected") => return Bool,
        (NodeOp::InstanceText { .. }, "size") => return SizePixels,
        (NodeOp::InstanceText { .. }, "center") => return Uv,
        (NodeOp::InstanceText { .. }, "leading") => return Scalar,
        (NodeOp::InstanceText { .. }, "color") => return Color,
        (NodeOp::InstanceText { .. }, "glyph") => return Index,
        (NodeOp::InstanceText { .. }, "instances") => return Instances,
        (NodeOp::InstanceText { .. }, "shape") => return Shape,
        (NodeOp::InstanceText { .. }, "count") => return Count,
        (NodeOp::CharacterContext, "index") => return Index,
        (NodeOp::CharacterContext, "line") => return Index,
        (NodeOp::CharacterContext, "extent") => return SizePixels,
        (NodeOp::CharacterContext, "baseline") => return PositionPixels,
        (NodeOp::CharacterContext, "count") => return Count,
        (NodeOp::CharacterReplace { .. }, "progress") => return Scalar,
        (NodeOp::CharacterReplace { .. }, "speed") => return Scalar,
        (NodeOp::CharacterReplace { .. }, "seed") => return Scalar,
        (NodeOp::CharacterReplace { .. }, "index") => return Index,
        (NodeOp::CharacterReplace { .. }, "glyph") => return Index,
        (NodeOp::InstanceField, "value") => return Scalar,
        (NodeOp::InstanceField, "field") => return Field,
        (NodeOp::InstanceTransform, "instances") => return Instances,
        (NodeOp::InstanceTransform, "field") => return Field,
        (NodeOp::InstanceTransform, "shift") => return SizePixels,
        (NodeOp::InstanceTransform, "rotation") => return Angle,
        (NodeOp::InstanceTransform, "scale") => return Vector,
        (NodeOp::InstanceTransform, "tint") => return Color,
        (NodeOp::InstanceTransform, "opacity") => return Scalar,
        (NodeOp::InstanceTransform, "replace_color") => return Bool,
        (NodeOp::InstanceTransform, "strength") => return Scalar,
        (NodeOp::InstanceRender, "instances") => return Instances,
        (NodeOp::InstanceRender, "color") => return Color,
        _ => {}
    }
    if output {
        return match op {
            NodeOp::Position | NodeOp::Transform2D => PositionPixels,
            NodeOp::Atan2 if id == "angle" => Angle,
            NodeOp::Project3D if id == "position" => PositionPixels,
            NodeOp::Project3D if id == "depth" => SizePixels,
            NodeOp::Uv | NodeOp::UvMapping => Uv,
            NodeOp::Resolution => SizePixels,
            NodeOp::Clock if id == "seconds" => Seconds,
            NodeOp::Clock if id == "frame" => Frame,
            NodeOp::ImageCoordinates if id == "uv" => Uv,
            NodeOp::ImageCoordinates if id == "position" => PositionPixels,
            NodeOp::ImageCoordinates | NodeOp::Tile if id == "center" => PositionPixels,
            NodeOp::ImageCoordinates | NodeOp::Tile if id == "size" => SizePixels,
            NodeOp::Tile if matches!(id, "column" | "row") => Index,
            NodeOp::Tile if id == "grid" => Count,
            NodeOp::Time => Seconds,
            NodeOp::FrameIndex => Frame,
            NodeOp::Mirror | NodeOp::PolarRepeat if id == "coordinate" => Vector,
            NodeOp::PathRepeat if matches!(id, "coordinate" | "center") => PositionPixels,
            NodeOp::PathRepeat if id == "index" => Index,
            NodeOp::PathRepeat if id == "count" => Count,
            NodeOp::Tile if id == "coordinate" => PositionPixels,
            NodeOp::Tile | NodeOp::IndexContext if id == "cell" => CellIndex,
            NodeOp::Tile | NodeOp::PolarRepeat | NodeOp::IndexContext if id == "index" => Index,
            NodeOp::Tile | NodeOp::PolarRepeat | NodeOp::IndexContext if id == "count" => Count,
            NodeOp::IndexContext if id == "progress" => Scalar,
            NodeOp::GlyphAt { .. } if id == "count" => Count,
            NodeOp::Timeline { .. } if id == "segment" => Index,
            NodeOp::Stagger if id == "time" => Seconds,
            NodeOp::Parameter { parameter } => {
                let units = parameters
                    .iter()
                    .find(|p| p.id == *parameter)
                    .map(|p| p.units.as_str())
                    .unwrap_or("");
                match (value_type, units) {
                    (ValueType::Float | ValueType::Vec2 | ValueType::Vec3, "px") => SizePixels,
                    (ValueType::Float, "s" | "seconds") => Seconds,
                    (ValueType::Float, "frame" | "frames") => Frame,
                    (ValueType::Float, "deg") => Angle,
                    (ValueType::Float, "index") => Index,
                    (ValueType::Vec2, "cell") => CellIndex,
                    (ValueType::Vec2, "position_px") => PositionPixels,
                    (ValueType::Float, "count") | (ValueType::Vec2, "count") => Count,
                    _ => generic(value_type),
                }
            }
            // Math and component construction do not prove or propagate units.
            _ => generic(value_type),
        };
    }
    match (op, id) {
        (NodeOp::UvMapping, "coordinate" | "translation" | "pivot") => Uv,
        (NodeOp::UvMapping, "rotation") => Angle,
        (NodeOp::Gradient { .. }, "coordinate" | "start" | "end") => Uv,
        (NodeOp::Noise { .. }, "coordinate" | "offset") => Uv,
        (NodeOp::Transform2D, "position" | "pivot") | (NodeOp::Project3D, "center") => PositionPixels,
        (NodeOp::Transform2D, "translation") | (NodeOp::Project3D, "zoom") | (NodeOp::SdfGlow, "radius") => SizePixels,
        (NodeOp::Transform2D, "rotation") => Angle,
        (NodeOp::Mirror | NodeOp::PolarRepeat, "coordinate" | "pivot" | "center") => Vector,
        (NodeOp::Clock, "start" | "duration") => Seconds,
        (NodeOp::PathRepeat, "position") => PositionPixels,
        (NodeOp::PathRepeat, "copies") => Count,
        (NodeOp::PathRepeat, _) => Uv,
        (NodeOp::Tile, "coordinate") => PositionPixels,
        (NodeOp::PolarRepeat, "segments") | (NodeOp::Tile | NodeOp::IndexContext, "grid_count") => Count,
        (NodeOp::Text { .. } | NodeOp::GlyphAt { .. }, "position" | "center") => PositionPixels,
        (NodeOp::Text { .. } | NodeOp::GlyphAt { .. }, "size") => SizePixels,
        (NodeOp::GlyphAt { index_mode: GlyphIndexMode::Normalized, .. }, "index") => Scalar,
        (NodeOp::GlyphAt { .. }, "index") => Index,
        (NodeOp::IndexContext, "cell") => CellIndex,
        (NodeOp::IndexContext, "position") => PositionPixels,
        (NodeOp::IndexContext, "index") | (NodeOp::Random | NodeOp::Stagger, "index") => Index,
        (NodeOp::IndexContext, "count") => Count,
        (NodeOp::Random, "seed") => Count,
        (NodeOp::Timeline { unit: TimelineUnit::Frames, .. }, "time") => Frame,
        (NodeOp::Timeline { unit: TimelineUnit::Seconds, .. }, "time") => Seconds,
        (NodeOp::Stagger, "time" | "delay") | (NodeOp::SwitchTime, "time" | "switch_time") => Seconds,
        (NodeOp::Oscillator { .. }, "time") => Seconds,
        (NodeOp::Oscillator { .. }, "phase")
        | (NodeOp::PolarRepeat, "rotation")
        | (NodeOp::SdfArc, "start_angle" | "end_angle")
        | (NodeOp::SdfTriangle | NodeOp::SdfPolygon, "rotation") => Angle,
        (NodeOp::Oscillator { .. }, "frequency") => Scalar,
        (NodeOp::Falloff { .. }, "distance") => DistancePixels,
        (NodeOp::Falloff { .. }, "start" | "end")
        | (NodeOp::SdfArc, "radius" | "width")
        | (NodeOp::SdfTriangle | NodeOp::SdfPolygon, "radius") => SizePixels,
        (NodeOp::SdfPolygon, "sides") => Count,
        (
            NodeOp::SampleImage {
                coordinates: SampleCoordinates::Pixels,
            },
            "coordinate",
        ) => PositionPixels,
        (
            NodeOp::SampleImage {
                coordinates: SampleCoordinates::Uv,
            },
            "coordinate",
        ) => Uv,
        (NodeOp::SdfCircle | NodeOp::SdfArc | NodeOp::SdfTriangle | NodeOp::SdfPolygon | NodeOp::SdfRoundedRectangle, "position" | "center") => PositionPixels,
        (NodeOp::SdfLine | NodeOp::SdfCapsule, "position" | "a" | "b") => PositionPixels,
        (NodeOp::SdfCircle | NodeOp::SdfRoundedRectangle | NodeOp::SdfCapsule, "radius") => {
            SizePixels
        }
        (NodeOp::SdfRoundedRectangle, "half_size") => SizePixels,
        (NodeOp::SdfLine | NodeOp::SdfStroke, "width") => SizePixels,
        (NodeOp::SdfSmoothUnion, "smoothness") => SizePixels,
        _ => generic(value_type),
    }
}

/// Generic numeric ports accept explicit constants/arithmetic. Pixel position and
/// pixel size share a coordinate unit; their *role* is documented by PortSpec.
/// UV, seconds and frames cannot directly enter a different declared unit.
pub fn port_semantics_compatible(source: PortSemantic, target: PortSemantic) -> bool {
    use PortSemantic::*;
    if source == Scalar {
        return matches!(target, Scalar | SizePixels | Seconds | Frame | Angle | Index | Count);
    }
    if target == Scalar {
        return matches!(source, Scalar | SizePixels | Seconds | Frame | Angle | Index | Count);
    }
    if source == Vector {
        return matches!(target, Vector | PositionPixels | Uv | SizePixels | CellIndex | Count);
    }
    if target == Vector {
        return matches!(source, Vector | PositionPixels | Uv | SizePixels | CellIndex | Count);
    }
    if source == CellIndex || target == CellIndex {
        return source == target;
    }
    if matches!(source, Angle | Index | Count) || matches!(target, Angle | Index | Count) {
        return source == target;
    }
    source == target
        || matches!(
            (source, target),
            (PositionPixels, SizePixels) | (SizePixels, PositionPixels)
        )
}
pub fn ports_compatible(source: &PortSpec, target: &PortSpec) -> bool {
    source.value_type == target.value_type
        && port_semantics_compatible(source.semantic, target.semantic)
}

/// Shared by authoring UI and N1 validation/compilation. Checks endpoints, storage
/// shapes and known units; does not insert an edge or perform DAG cycle checks.
pub fn check_connection(document: &GraphDocument, from: &PortRef, to: &PortRef) -> Result<()> {
    let source_node = document
        .nodes
        .iter()
        .find(|n| n.id == from.node)
        .ok_or_else(|| {
            Error::invalid(
                ErrorCode::UnknownNode,
                Some(&from.node),
                Some(&from.port),
                "connection source node is missing",
            )
        })?;
    let target_node = document
        .nodes
        .iter()
        .find(|n| n.id == to.node)
        .ok_or_else(|| {
            Error::invalid(
                ErrorCode::UnknownNode,
                Some(&to.node),
                Some(&to.port),
                "connection destination node is missing",
            )
        })?;
    let source = node_port_specs(source_node, &document.public_parameters)?
        .outputs
        .remove(&from.port)
        .ok_or_else(|| {
            Error::invalid(
                ErrorCode::UnknownPort,
                Some(&from.node),
                Some(&from.port),
                "unknown output port",
            )
        })?;
    let target = node_port_specs(target_node, &document.public_parameters)?
        .inputs
        .remove(&to.port)
        .ok_or_else(|| {
            Error::invalid(
                ErrorCode::UnknownPort,
                Some(&to.node),
                Some(&to.port),
                "unknown input port",
            )
        })?;
    check_specs(from, to, &source, &target)
}
pub(crate) fn check_specs(
    from: &PortRef,
    to: &PortRef,
    source: &PortSpec,
    target: &PortSpec,
) -> Result<()> {
    if source.value_type != target.value_type {
        return Err(Error::invalid(
            ErrorCode::TypeMismatch,
            Some(&to.node),
            Some(&to.port),
            format!(
                "{:?} from {}.{} cannot connect to {:?}; no implicit conversion",
                source.value_type, from.node, from.port, target.value_type
            ),
        ));
    }
    if !port_semantics_compatible(source.semantic, target.semantic) {
        return Err(Error::invalid(ErrorCode::TypeMismatch,Some(&to.node),Some(&to.port),format!("{} from {}.{} cannot connect to {} at {}.{}; use an explicit unit conversion (arithmetic outputs have unspecified units)",source.semantic.label().1,from.node,from.port,target.semantic.label().1,to.node,to.port)));
    }
    Ok(())
}

type Help = (&'static str, &'static str, &'static str, &'static str);
fn help(op: &NodeOp, id: &str, output: bool, semantic: PortSemantic) -> Help {
    match (op,id) {
        (NodeOp::InstanceLocal, "position") => return ("局部位置", "position", "局部位置", "position"),
        (NodeOp::InstanceLocal, "uv") => return ("局部UV", "uv", "局部UV", "uv"),
        (NodeOp::InstanceSurface, "color") => return ("内容", "color", "内容", "color"),
        (NodeOp::InstanceSurface, "half_size") => return ("半尺寸", "half_size", "半尺寸", "half_size"),
        (NodeOp::InstanceSurface, "shape") => return ("图形", "shape", "图形", "shape"),
        (NodeOp::InstanceImage, "image") => return ("图像", "image", "图像", "image"),
        (NodeOp::InstanceImage, "half_size") => return ("半尺寸", "half_size", "半尺寸", "half_size"),
        (NodeOp::InstanceImage, "shape") => return ("图形", "shape", "图形", "shape"),
        (NodeOp::InstancePath | NodeOp::InstanceSpline { .. } | NodeOp::InstanceAlongPath, "shape") => return ("图形", "shape", "图形", "shape"),
        (NodeOp::InstancePath, "start") => return ("起点", "start", "起点", "start"),
        (NodeOp::InstancePath, "control_a") => return ("起点手柄", "control_a", "起点手柄", "control_a"),
        (NodeOp::InstancePath, "control_b") => return ("终点手柄", "control_b", "终点手柄", "control_b"),
        (NodeOp::InstancePath, "end") => return ("终点", "end", "终点", "end"),
        (NodeOp::InstancePath | NodeOp::InstanceSpline { .. } | NodeOp::InstanceAlongPath, "copies") => return ("数量", "copies", "数量", "copies"),
        (NodeOp::InstancePath | NodeOp::InstanceSpline { .. } | NodeOp::InstanceAlongPath, "offset") => return ("偏移", "offset", "偏移", "offset"),
        (NodeOp::InstancePath | NodeOp::InstanceSpline { .. } | NodeOp::InstanceAlongPath, "align") => return ("跟随切线", "align", "跟随切线", "align"),
        (NodeOp::InstanceAlongPath, "path") => return ("路径","Path","连接路径图元或路径变形。","Connect a path shape or a deformed path."),
        (NodeOp::InstanceAlongPath, "delay") => return ("逐个延迟","Delay","每个实例推迟的帧数，配合速度使用。","Delay per copy in frames at the current speed."),
        (NodeOp::InstanceAlongPath, "speed") => return ("速度","Speed","每秒走过的路径圈数，负值反向。","Cycles per second. Negative values reverse travel."),
        (NodeOp::InstanceSpline { .. } | NodeOp::InstanceAlongPath, "cycle") => return ("循环", "Cycle", "开放路径上循环排列。闭合路径始终循环。", "Wrap along an open path."),
        (NodeOp::InstancePath | NodeOp::InstanceSpline { .. } | NodeOp::InstanceAlongPath, "instances") => return ("实例", "instances", "实例", "instances"),
        (NodeOp::ShapeMerge | NodeOp::ShapeSelect | NodeOp::ShapeTransform, "shape") => return ("图形","shape","图形","shape"),
        (NodeOp::ShapeMerge, "a") => return ("底层","a","底层","a"),
        (NodeOp::ShapeMerge, "b") => return ("上层","b","上层","b"),
        (NodeOp::ShapeSelect, "a") => return ("图元 A","a","图元 A","a"),
        (NodeOp::ShapeSelect, "b") => return ("图元 B","b","图元 B","b"),
        (NodeOp::ShapeList { .. } | NodeOp::PathDeform { .. }, "shape") => return ("图形","shape","图形","shape"),
        (NodeOp::ShapeList { .. }, "index") => return ("序号","index","序号","index"),
        (NodeOp::ShapeList { .. }, "a") => return ("图元 A","a","图元 A","a"),
        (NodeOp::ShapeList { .. }, "b") => return ("图元 B","b","图元 B","b"),
        (NodeOp::ShapeList { .. }, "c") => return ("图元 C","c","图元 C","c"),
        (NodeOp::ShapeList { .. }, "d") => return ("图元 D","d","图元 D","d"),
        (NodeOp::ShapeList { .. }, "e") => return ("图元 E","e","图元 E","e"),
        (NodeOp::ShapeList { .. }, "f") => return ("图元 F","f","图元 F","f"),
        (NodeOp::ShapeList { .. }, "g") => return ("图元 G","g","图元 G","g"),
        (NodeOp::ShapeList { .. }, "h") => return ("图元 H","h","图元 H","h"),
        (NodeOp::PathSample | NodeOp::PathDeform { .. }, "path") => return ("路径","path","路径","path"),
        (NodeOp::PathSample, "progress") => return ("进度","progress","进度","progress"),
        (NodeOp::PathSample, "position") => return ("局部位置","position","局部位置","position"),
        (NodeOp::PathSample, "angle") => return ("朝向","angle","朝向","angle"),
        (NodeOp::PathSample, "tangent") => return ("切线","tangent","切线","tangent"),
        (NodeOp::PathSample, "normal") => return ("法线","normal","法线","normal"),
        (NodeOp::PathDeform { .. }, "amplitude") => return ("振幅","amplitude","振幅","amplitude"),
        (NodeOp::PathDeform { .. }, "frequency") => return ("频率","frequency","频率","frequency"),
        (NodeOp::PathDeform { .. }, "phase") => return ("相位","phase","相位","phase"),
        (NodeOp::ShapeSelect, "index") => return ("序号","index","序号","index"),
        (NodeOp::ShapeTransform, "source") => return ("图形","source","图形","source"),
        (NodeOp::ShapeTransform, "shift") => return ("位移","shift","位移","shift"),
        (NodeOp::ShapeTransform, "rotation") => return ("旋转","rotation","旋转","rotation"),
        (NodeOp::ShapeTransform, "scale") => return ("缩放","scale","缩放","scale"),
        (NodeOp::PathShape { .. }, "shape") => return ("图形","shape","图形","shape"),
        (NodeOp::PathShape { .. }, "half_size") => return ("半尺寸","half_size","半尺寸","half_size"),
        (NodeOp::PathShape { .. }, "width") => return ("线宽","width","线宽","width"),
        (NodeOp::PathShape { .. }, "stroke") => return ("描边","stroke","描边","stroke"),
        (NodeOp::PathShape { .. }, "fill") => return ("闭合填充","fill","闭合填充","fill"),
        (NodeOp::PathShape { .. }, "start") => return ("修剪起点","start","修剪起点","start"),
        (NodeOp::PathShape { .. }, "end") => return ("修剪终点","end","修剪终点","end"),
        (NodeOp::PathShape { .. }, "offset") => return ("循环偏移","offset","循环偏移","offset"),
        (NodeOp::InstanceShape, "half_size") => return ("半尺寸", "half_size", "半尺寸", "half_size"),
        (NodeOp::InstanceShape, "radius") => return ("圆角", "radius", "圆角", "radius"),
        (NodeOp::InstanceShape, "color") => return ("颜色", "color", "颜色", "color"),
        (NodeOp::InstanceShape, "shape") => return ("图形", "shape", "图形", "shape"),
        (NodeOp::InstanceGrid, "shape") => return ("图形", "shape", "图形", "shape"),
        (NodeOp::InstanceGrid, "grid") => return ("列与行", "grid", "列与行", "grid"),
        (NodeOp::InstanceGrid, "spacing") => return ("间距", "spacing", "间距", "spacing"),
        (NodeOp::InstanceGrid, "center") => return ("中心", "center", "中心", "center"),
        (NodeOp::InstanceGrid, "instances") => return ("实例", "instances", "实例", "instances"),
        (NodeOp::InstanceRing, "shape") => return ("图形", "shape", "图形", "shape"),
        (NodeOp::InstanceRing, "copies") => return ("数量", "copies", "数量", "copies"),
        (NodeOp::InstanceRing, "radius") => return ("半径", "radius", "半径", "radius"),
        (NodeOp::InstanceRing, "center") => return ("中心", "center", "中心", "center"),
        (NodeOp::InstanceRing, "angle") => return ("起始角度", "angle", "起始角度", "angle"),
        (NodeOp::InstanceRing, "instances") => return ("实例", "instances", "实例", "instances"),
        (NodeOp::InstanceContext, "seed") => return ("随机种子", "seed", "随机种子", "seed"),
        (NodeOp::InstanceContext, "index") => return ("实例序号", "index", "实例序号", "index"),
        (NodeOp::InstanceContext, "count") => return ("总数", "count", "总数", "count"),
        (NodeOp::InstanceContext, "center") => return ("初始中心", "center", "初始中心", "center"),
        (NodeOp::InstanceContext, "random") => return ("随机值", "random", "随机值", "random"),
        (NodeOp::InstanceLinear, "start") => return ("起点", "start", "起点", "start"),
        (NodeOp::InstanceLinear, "end") => return ("终点", "end", "终点", "end"),
        (NodeOp::InstanceLinear, "field") => return ("场", "field", "场", "field"),
        (NodeOp::InstanceLinear, "weight") => return ("权重", "weight", "权重", "weight"),
        (NodeOp::InstanceNoise, "scale") => return ("频率", "scale", "频率", "scale"),
        (NodeOp::InstanceNoise, "speed") => return ("速度", "speed", "速度", "speed"),
        (NodeOp::InstanceNoise, "seed") => return ("种子", "seed", "种子", "seed"),
        (NodeOp::InstanceNoise, "field") => return ("场", "field", "场", "field"),
        (NodeOp::InstanceNoise, "weight") => return ("权重", "weight", "权重", "weight"),
        (NodeOp::InstanceRandom, "seed") => return ("种子", "seed", "种子", "seed"),
        (NodeOp::InstanceRandom, "field") => return ("场", "field", "场", "field"),
        (NodeOp::InstanceRandom, "weight") => return ("权重", "weight", "权重", "weight"),
        (NodeOp::InstanceLayer { .. }, "image") => return ("图像", "image", "图像", "image"),
        (NodeOp::InstanceLayer { .. }, "field") => return ("场", "field", "场", "field"),
        (NodeOp::InstanceLayer { .. }, "weight") => return ("权重", "weight", "权重", "weight"),
        (NodeOp::InstancePathField { .. }, "radius") => return ("影响半径", "radius", "影响半径", "radius"),
        (NodeOp::InstancePathField { .. }, "field") => return ("场", "field", "场", "field"),
        (NodeOp::InstancePathField { .. }, "weight") => return ("权重", "weight", "权重", "weight"),
        (NodeOp::InstanceSdf, "distance") => return ("距离", "distance", "距离", "distance"),
        (NodeOp::InstanceSdf, "feather") => return ("羽化", "feather", "羽化", "feather"),
        (NodeOp::InstanceSdf, "field") => return ("场", "field", "场", "field"),
        (NodeOp::InstanceSdf, "weight") => return ("权重", "weight", "权重", "weight"),
        (NodeOp::InstanceFieldMix { .. }, "a") => return ("场 A", "a", "场 A", "a"),
        (NodeOp::InstanceFieldMix { .. }, "b") => return ("场 B", "b", "场 B", "b"),
        (NodeOp::InstanceFieldMix { .. }, "field") => return ("场", "field", "场", "field"),
        (NodeOp::InstanceFieldMix { .. }, "weight") => return ("权重", "weight", "权重", "weight"),
        (NodeOp::InstanceRemap { .. }, "field") => return ("场", "field", "场", "field"),
        (NodeOp::InstanceRemap { .. }, "low") => return ("输入起点", "low", "输入起点", "low"),
        (NodeOp::InstanceRemap { .. }, "high") => return ("输入终点", "high", "输入终点", "high"),
        (NodeOp::InstanceRemap { .. }, "out_low") => return ("输出起点", "out_low", "输出起点", "out_low"),
        (NodeOp::InstanceRemap { .. }, "out_high") => return ("输出终点", "out_high", "输出终点", "out_high"),
        (NodeOp::InstanceRemap { .. }, "weight") => return ("权重", "weight", "权重", "weight"),
        (NodeOp::InstanceFieldPreview, "field") => return ("场", "field", "场", "field"),
        (NodeOp::InstanceFieldPreview, "grid") => return ("网格", "grid", "网格", "grid"),
        (NodeOp::InstanceFieldPreview, "color") => return ("颜色", "color", "颜色", "color"),
        (NodeOp::InstanceWave, "frequency") => return ("频率", "frequency", "频率", "frequency"),
        (NodeOp::InstanceWave, "delay") => return ("间隔", "delay", "间隔", "delay"),
        (NodeOp::InstanceWave, "phase") => return ("相位", "phase", "相位", "phase"),
        (NodeOp::InstanceWave, "field") => return ("场", "field", "场", "field"),
        (NodeOp::InstanceWave, "weight") => return ("权重", "weight", "权重", "weight"),
        (NodeOp::InstanceRadial, "focus") => return ("焦点", "focus", "焦点", "focus"),
        (NodeOp::InstanceRadial, "radius") => return ("影响半径", "radius", "影响半径", "radius"),
        (NodeOp::InstanceRadial, "field") => return ("场", "field", "场", "field"),
        (NodeOp::InstanceRadial, "weight") => return ("权重", "weight", "权重", "weight"),
        (NodeOp::TimeControl { .. }, "time") => return ("时间", "time", "时间", "time"),
        (NodeOp::TimeControl { .. }, "start") => return ("开始时间", "start", "开始时间", "start"),
        (NodeOp::TimeControl { .. }, "duration") => return ("时长", "duration", "时长", "duration"),
        (NodeOp::TimeControl { .. }, "index") => return ("序号", "index", "序号", "index"),
        (NodeOp::TimeControl { .. }, "delay") => return ("间隔", "delay", "间隔", "delay"),
        (NodeOp::TimeControl { .. }, "speed") => return ("速度", "speed", "速度", "speed"),
        (NodeOp::TimeControl { .. }, "reverse") => return ("反向", "reverse", "反向", "reverse"),
        (NodeOp::TimeControl { .. }, "progress") => return ("进度", "progress", "进度", "progress"),
        (NodeOp::TimeControl { .. }, "seconds") => return ("局部秒", "seconds", "局部秒", "seconds"),
        (NodeOp::EaseCurve, "progress") => return ("进度", "progress", "进度", "progress"),
        (NodeOp::EaseCurve, "control_a") => return ("起始手柄", "control_a", "起始手柄", "control_a"),
        (NodeOp::EaseCurve, "control_b") => return ("结束手柄", "control_b", "结束手柄", "control_b"),
        (NodeOp::EaseCurve, "value") => return ("数值", "value", "数值", "value"),
        (NodeOp::EaseCurve, "field") => return ("场", "field", "场", "field"),
        (NodeOp::Dynamics { .. }, "progress") => return ("进度", "progress", "进度", "progress"),
        (NodeOp::Dynamics { .. }, "strength") => return ("强度", "strength", "强度", "strength"),
        (NodeOp::Dynamics { .. }, "decay") => return ("衰减", "decay", "衰减", "decay"),
        (NodeOp::Dynamics { .. }, "frequency") => return ("频率", "frequency", "频率", "frequency"),
        (NodeOp::Dynamics { .. }, "value") => return ("数值", "value", "数值", "value"),
        (NodeOp::Dynamics { .. }, "field") => return ("场", "field", "场", "field"),
        (NodeOp::InstanceSelector { .. }, "start") => return ("起点", "start", "起点", "start"),
        (NodeOp::InstanceSelector { .. }, "end") => return ("终点", "end", "终点", "end"),
        (NodeOp::InstanceSelector { .. }, "step") => return ("每隔", "step", "每隔", "step"),
        (NodeOp::InstanceSelector { .. }, "chance") => return ("比例", "chance", "比例", "chance"),
        (NodeOp::InstanceSelector { .. }, "seed") => return ("种子", "seed", "种子", "seed"),
        (NodeOp::InstanceSelector { .. }, "weight") => return ("场权重", "weight", "场权重", "weight"),
        (NodeOp::InstanceSelector { .. }, "threshold") => return ("阈值", "threshold", "阈值", "threshold"),
        (NodeOp::InstanceSelector { .. }, "softness") => return ("柔化", "softness", "柔化", "softness"),
        (NodeOp::InstanceSelector { .. }, "invert") => return ("反选", "invert", "反选", "invert"),
        (NodeOp::InstanceSelector { .. }, "field") => return ("场", "field", "场", "field"),
        (NodeOp::InstanceSelector { .. }, "value") => return ("权重", "value", "权重", "value"),
        (NodeOp::InstanceSelector { .. }, "selected") => return ("选中", "selected", "选中", "selected"),
        (NodeOp::InstanceText { .. }, "size") => return ("字号", "size", "字号", "size"),
        (NodeOp::InstanceText { .. }, "center") => return ("中心", "center", "中心", "center"),
        (NodeOp::InstanceText { .. }, "leading") => return ("行距倍数", "leading", "行距倍数", "leading"),
        (NodeOp::InstanceText { .. }, "color") => return ("颜色", "color", "颜色", "color"),
        (NodeOp::InstanceText { .. }, "glyph") => return ("替换序号", "glyph", "替换序号", "glyph"),
        (NodeOp::InstanceText { .. }, "instances") => return ("实例", "instances", "实例", "instances"),
        (NodeOp::InstanceText { .. }, "shape") => return ("图元", "shape", "图元", "shape"),
        (NodeOp::InstanceText { .. }, "count") => return ("数量", "count", "数量", "count"),
        (NodeOp::CharacterContext, "index") => return ("序号", "index", "序号", "index"),
        (NodeOp::CharacterContext, "line") => return ("行号", "line", "行号", "line"),
        (NodeOp::CharacterContext, "extent") => return ("排版尺寸", "extent", "排版尺寸", "extent"),
        (NodeOp::CharacterContext, "baseline") => return ("基线位置", "baseline", "基线位置", "baseline"),
        (NodeOp::CharacterContext, "count") => return ("替换字符数", "count", "替换字符数", "count"),
        (NodeOp::CharacterReplace { .. }, "progress") => return ("还原进度", "progress", "还原进度", "progress"),
        (NodeOp::CharacterReplace { .. }, "speed") => return ("每秒切换", "speed", "每秒切换", "speed"),
        (NodeOp::CharacterReplace { .. }, "seed") => return ("种子", "seed", "种子", "seed"),
        (NodeOp::CharacterReplace { .. }, "index") => return ("指定序号", "index", "指定序号", "index"),
        (NodeOp::CharacterReplace { .. }, "glyph") => return ("替换序号", "glyph", "替换序号", "glyph"),
        (NodeOp::InstanceField, "value") => return ("权重", "value", "权重", "value"),
        (NodeOp::InstanceField, "field") => return ("场", "field", "场", "field"),
        (NodeOp::InstanceTransform, "instances") => return ("实例", "instances", "实例", "instances"),
        (NodeOp::InstanceTransform, "field") => return ("场", "field", "场", "field"),
        (NodeOp::InstanceTransform, "shift") => return ("位移", "shift", "位移", "shift"),
        (NodeOp::InstanceTransform, "rotation") => return ("旋转", "rotation", "旋转", "rotation"),
        (NodeOp::InstanceTransform, "scale") => return ("目标缩放", "scale", "目标缩放", "scale"),
        (NodeOp::InstanceTransform, "tint") => return ("目标颜色", "tint", "目标颜色", "tint"),
        (NodeOp::InstanceTransform, "opacity") => return ("不透明度", "Opacity", "场权重为 1 时的不透明度倍率，0 完全透明，1 保留原值。", "Opacity multiplier at full field weight, from zero to one."),
        (NodeOp::InstanceTransform, "replace_color") => return ("覆盖原色", "Replace color", "在完整图形上着色，保留透明轮廓。关闭时沿用原来的着色方式。", "Recolor the assembled shape while preserving coverage. Disable for legacy tint."),
        (NodeOp::InstanceTransform, "strength") => return ("着色强度", "strength", "着色强度", "strength"),
        (NodeOp::InstanceRender, "instances") => return ("实例", "instances", "实例", "instances"),
        (NodeOp::InstanceRender, "color") => return ("颜色", "color", "颜色", "color"),
        _ => {}
    }
    if let NodeOp::Timeline { unit, .. } = op {
        return match (id, unit) {
            ("time", TimelineUnit::Frames) => ("帧号", "Frame", "留空时读取当前帧号，连接后使用输入的帧号。", "Defaults to the current frame when disconnected."),
            ("time", TimelineUnit::Seconds) => ("时间", "Time", "留空时读取当前秒数，连接后使用输入的秒数。", "Defaults to the current time in seconds when disconnected."),
            ("segment", _) => ("段序号", "Segment", "当前关键点序号，从 0 开始。", "Zero-based index of the current key."),
            ("progress", _) => ("段内进度", "Progress", "当前段的线性进度，首点前为 0，末点起为 1。", "Linear segment progress clamped to zero before the first key and one at and after the last."),
            ("event", _) => ("事件沿", "Event", "到达关键点时开启一帧，按输入时间求值。", "Active for one frame at each key, evaluated in the input time domain."),
            _ => ("通道", "Channel", "按此列的插值方式读取关键点表。", "Channel value evaluated using this column's interpolation."),
        };
    }
    if matches!(op, NodeOp::UvMapping) {
        return match (output, id) {
            (false, "coordinate") => ("采样 UV", "Sample UV", "归一化采样坐标，X 向右、Y 向下；必须显式连接。", "Normalized sample coordinates, X right and Y down; connect explicitly."),
            (false, "translation") => ("平移 UV", "Translation UV", "在缩放和旋转之后加入的归一化偏移。", "Normalized offset added after scale and rotation."),
            (false, "rotation") => ("旋转角度", "Rotation (degrees)", "以度为单位绕轴心旋转采样坐标；正角度在向下的 Y 轴中为顺时针。", "Rotate sample coordinates around the pivot in degrees; positive is clockwise with a downward Y axis."),
            (false, "scale") => ("坐标缩放", "Coordinate scale", "先缩放采样坐标；数值越大纹理越小，负值镜像，零固定该轴。", "Scale sample coordinates first; larger values shrink the texture, negative values mirror, and zero fixes an axis."),
            (false, "pivot") => ("轴心 UV", "Pivot UV", "缩放和旋转的归一化轴心，默认为图像中心。", "Normalized pivot for scale and rotation, defaulting to image center."),
            _ => ("映射 UV", "Mapped UV", "映射后的归一化坐标，可连接 UV 模式的采样图像。", "Mapped normalized coordinates for Sample Image in UV mode."),
        };
    }
    if matches!(op, NodeOp::Blend { .. }) {
        return match (output, id) {
            (false, "backdrop") => ("底色", "Backdrop", "被覆盖的颜色，遵循图的工作空间与 Alpha 模式；运算限制在 0..1。", "Color below the source, in the graph working space and alpha mode; bounded to 0..1."),
            (false, "source") => ("源颜色", "Source", "叠加在底色上的颜色；透明部分保留底色，不读取其他图层。", "Color over the backdrop. Transparent regions preserve it; does not read other layers."),
            (false, "factor") => ("强度", "Strength", "限制为 0..1 并乘到源 Alpha；零保留底色，一使用完整源不透明度。", "Clamped to 0..1 and multiplied by source alpha. Zero keeps the backdrop; one uses full source opacity."),
            _ => ("颜色", "Color", "按当前混合模式进行 source-over 合成；输出遵循图的 Alpha 模式。", "Source-over result using the selected transfer; output follows the graph alpha mode."),
        };
    }
    if matches!(op, NodeOp::Noise { .. }) {
        return match (output, id) {
            (false, "coordinate") => ("坐标", "Coordinate", "连接归一化 UV；噪声域限制为正负一百万以保证整数安全。", "Connect normalized UV. Each octave's noise domain is clamped to +/-1,000,000 for integer safety."),
            (false, "offset") => ("偏移", "Offset", "缩放前加入坐标的 UV 偏移，可连接动画。", "UV offset added before scale; may be animated by a connection."),
            (false, "scale") => ("缩放", "Scale", "每单位 UV 的频率，限制为 0..4096；数值越大图案越细。", "Frequency per UV unit, clamped to 0..4096. Higher values produce finer detail."),
            (false, "seed") => ("种子", "Seed", "限制为 0..65535 后向下取整；相同种子与坐标得到相同结果。", "Clamped to 0..65535, then floored. Equal seed and coordinates produce equal results."),
            (true, "factor") => ("因子", "Factor", "归一化到 0..1；层数 1..4，频率逐层翻倍、权重逐层减半。", "0..1 factor. One to four octaves, doubling frequency and halving weight, normalized by total weight."),
            _ => ("颜色", "Color", "工作空间中的不透明灰度颜色，可直接连接颜色输出。", "Opaque grayscale in the graph working space; connect directly to Color Output."),
        };
    }
    if matches!(op, NodeOp::Gradient { .. }) {
        return match (output, id) {
            (false, "coordinate") => ("坐标", "Coordinate", "连接 UV；X 向右、Y 向下，按归一化坐标计算，不自动校正宽高比。", "Connect UV; X right, Y down. Uses normalized coordinates without automatic aspect correction."),
            (false, "start") => ("起点", "Start", "线性渐变起点，或径向/角向渐变中心；UV 坐标。", "Linear start or radial/conic center, in UV coordinates."),
            (false, "end") => ("终点", "End", "线性终点；径向半径由两点距离确定；角向零度由起点指向终点确定。", "Linear end; radial radius is the endpoint distance; conic zero points from start to end."),
            (false, "falloff") => ("衰减指数", "Falloff", "因子取 0..1 后乘幂；指数限制在 0.001..1000，1 为原始渐变。", "Exponent applied to the clamped factor; bounded to 0.001..1000, with 1 preserving the gradient."),
            (false, "a") => ("起始颜色", "Start color", "因子为零时的颜色，遵循图的工作空间和 Alpha 模式。", "Color at factor zero, in the graph working space and alpha mode."),
            (false, "b") => ("结束颜色", "End color", "因子为一时的颜色，遵循图的工作空间和 Alpha 模式。", "Color at factor one, in the graph working space and alpha mode."),
            (true, "factor") => ("因子", "Factor", "0..1 渐变因子；角向沿顺时针增加，中心和重合端点返回零。", "0..1 gradient factor; conic increases clockwise. The conic center and coincident endpoints return zero."),
            _ => ("颜色", "Color", "按因子混合起始/结束颜色，可直接连接颜色输出。", "Mixes the endpoint colors by the factor; connect directly to Color Output."),
        };
    }
    if output {
        let specific = match (op, id) {
            (NodeOp::Transform2D, "position") => Some(("局部位置","Local position","用于采样或距离场计算的局部像素坐标。","Local pixel position for sampling or distance evaluation.")),
            (NodeOp::Atan2,"angle") => Some(("角度","Degrees","从正 X 轴起算的角度，可连接旋转。","Angle in degrees from positive X.")),
            (NodeOp::Atan2,"radians") => Some(("弧度","Radians","从负 π 到正 π 的方向角。","Angle in radians between negative and positive pi.")),
            (NodeOp::Project3D,"position") => Some(("投影位置","Projected position","投影平面上的像素坐标。","Position on the projection plane in pixels.")),
            (NodeOp::Project3D,"depth") => Some(("视深","Depth","沿摄影机前方的有符号距离。","Signed depth along the camera forward vector.")),
            (NodeOp::Project3D,"visible") => Some(("画幅内","In frame","在镜头前方且位于画幅内。","True for points in front of the camera within the frame.")),
            (NodeOp::Transform3D,"position") => Some(("三维位置","3D position","变换后的三维点。","Transformed three-dimensional point.")),
            (NodeOp::SplitVec2 | NodeOp::SplitVec3,"x") => Some(("X","X","向量的第一分量。","First component.")),
            (NodeOp::SplitVec2 | NodeOp::SplitVec3,"y") => Some(("Y","Y","向量的第二分量。","Second component.")),
            (NodeOp::SplitVec3,"z") => Some(("Z","Z","向量的第三分量。","Third component.")),
            (NodeOp::Text { .. } | NodeOp::GlyphAt { .. }, "coverage") => Some(("覆盖率", "Coverage", "字形内部为 1，外部为 0，边缘抗锯齿。", "Antialiased glyph mask from zero to one.")),
            (NodeOp::GlyphAt { .. }, "count") => Some(("字符数", "Count", "按 Unicode 标量计数，保留重复字符和空格。", "Unicode scalar count including duplicates and spaces.")),
            (NodeOp::SdfGlow,"coverage") => Some(("发光遮罩","Glow mask","从内部到外缘逐渐衰减的覆盖率。","Coverage decreasing from the shape to the outside.")),
            (NodeOp::Random,"value_b") => Some(("随机 B","Random B","第二路稳定随机值。","Second stable random channel.")),
            (NodeOp::Random,"value_c") => Some(("随机 C","Random C","第三路稳定随机值。","Third stable random channel.")),
            (NodeOp::Random,"value_d") => Some(("随机 D","Random D","第四路稳定随机值。","Fourth stable random channel.")),
            (NodeOp::Mirror, "coordinate") => Some(("折叠坐标", "Folded coordinate", "按启用的镜像轴折叠后的坐标；与输入使用相同坐标系。", "Coordinate folded across enabled mirror axes in the same space as the input.")),
            (NodeOp::PolarRepeat, "coordinate") => Some(("扇区坐标", "Sector coordinate", "折叠到一个径向扇区的局部坐标；中心与半径保持不变。", "Local coordinate folded into one radial sector; center and radius are preserved.")),
            (NodeOp::PolarRepeat, "index") => Some(("扇区序号", "Sector index", "按极角顺序从零开始；扇区边界两侧使用相邻序号。", "Zero-based angular sector index; adjacent indices meet at sector boundaries.")),
            (NodeOp::PolarRepeat, "count") => Some(("扇区总数", "Sector count", "实际使用的扇区数量，取整并限制在 1 到 256。", "Number of sectors used, rounded and limited to 1 through 256.")),
            (NodeOp::Clock, "seconds") => Some(("秒", "Seconds", "局部时间，单位为秒。", "Seconds in the current logical frame.")),
            (NodeOp::Clock, "frame") => Some(("帧", "Frame", "局部帧序号。", "Frame in the current logical frame.")),
            (NodeOp::Clock, "fps") => Some(("帧率", "Frame rate", "每秒帧数。", "Frame rate in the current logical frame.")),
            (NodeOp::Clock, "progress") => Some(("进度", "Progress", "按开始时间和时长计算，范围 0 到 1。", "Progress in the current logical frame.")),
            (NodeOp::ImageCoordinates, "uv") => Some(("UV", "UV", "归一化坐标。", "UV in the current logical frame.")),
            (NodeOp::ImageCoordinates, "position") => Some(("像素位置", "Position", "左上角为原点。", "Position in the current logical frame.")),
            (NodeOp::ImageCoordinates, "center") => Some(("图像中心", "Image center", "逻辑尺寸的一半。", "Image center in the current logical frame.")),
            (NodeOp::ImageCoordinates, "size") => Some(("图像尺寸", "Image size", "逻辑宽度和高度。", "Image size in the current logical frame.")),
            (NodeOp::ImageCoordinates, "aspect") => Some(("宽高比", "Aspect ratio", "图像宽度除以高度。", "Aspect ratio in the current logical frame.")),
            (NodeOp::PathRepeat, "coordinate") => Some(("局部位置","Local position","相对最近单元中心的像素位置。","Position relative to the nearest copy in pixels.")),
            (NodeOp::PathRepeat, "center") => Some(("单元中心","Center","最近单元的像素中心。","Center of the nearest copy in pixels.")),
            (NodeOp::PathRepeat, "index") => Some(("单元序号","Index","由起点从零编号。","Zero-based index along the curve.")),
            (NodeOp::PathRepeat, "count") => Some(("单元总数","Count","实际分布数量。","Effective number of copies.")),
            (NodeOp::Tile, "column") => Some(("列序号", "Column", "从零开始的列序号。", "Column in the current logical frame.")),
            (NodeOp::Tile, "row") => Some(("行序号", "Row", "从零开始的行序号。", "Row in the current logical frame.")),
            (NodeOp::Tile, "center") => Some(("单元中心", "Cell center", "单元中心的像素位置。", "Cell center in the current logical frame.")),
            (NodeOp::Tile, "size") => Some(("单元尺寸", "Cell size", "单元宽度和高度，单位为像素。", "Cell size in the current logical frame.")),
            (NodeOp::Tile, "grid") => Some(("实际列与行", "Grid dimensions", "取整和限制后的列数与行数。", "Grid dimensions in the current logical frame.")),
            (NodeOp::Tile, "coordinate") => Some(("单元局部坐标", "Cell-local coordinate", "像素坐标相对所在网格单元中心的位置，可直接输入局部形状或变换。", "Pixel coordinate relative to its grid-cell center, ready for local shapes or transforms.")),
            (NodeOp::Tile, "cell") => Some(("网格单元", "Grid cell", "零起始的列、行坐标。", "Zero-based column and row coordinates.")),
            (NodeOp::Tile, "index") => Some(("线性序号", "Linear index", "按行优先顺序从零开始的网格单元序号。", "Zero-based row-major grid-cell index.")),
            (NodeOp::Tile, "count") => Some(("单元总数", "Element count", "列数与行数的乘积，限制在可精确表示的整数范围内。", "Product of columns and rows, bounded to the exactly representable integer range.")),
            (NodeOp::IndexContext, "cell") => Some(("网格单元", "Grid cell", "限制在指定网格范围内的零起始列、行坐标。", "Zero-based column and row coordinates clamped to the supplied grid.")),
            (NodeOp::IndexContext, "index") => Some(("线性序号", "Linear index", "从零开始的重复序号或行优先网格序号。", "Zero-based row-major index computed from the grid cell.")),
            (NodeOp::IndexContext, "count") => Some(("单元总数", "Element count", "列数与行数的乘积。", "Product of the grid columns and rows.")),
            (NodeOp::IndexContext, "progress") => Some(("序号进度", "Index progress", "将行优先序号归一化到 0..1；单个单元返回 0。", "Row-major index normalized to 0..1; a single cell returns 0.")),
            (NodeOp::Stagger, "time") => Some(("局部时间", "Local time", "输入秒数减去 index 乘 delay；可直接驱动任意时间函数。", "Input seconds minus index times delay, ready to drive any time function.")),
            (NodeOp::Random, "value") => Some(("随机 A", "Random A", "由整数序号与种子决定，不随时间或求值顺序变化。", "Deterministic from the integer index and seed, independent of time and evaluation order.")),
            (NodeOp::Oscillator { .. }, "value") => Some(("周期值", "Periodic value", "根据当前时间、频率、相位、振幅和偏移计算，不依赖先前帧。", "Computed from current time, frequency, phase, amplitude and offset without depending on previous frames.")),
            (NodeOp::Falloff { .. }, "factor") => Some(("衰减系数", "Falloff factor", "按所选曲线将有符号像素距离映射到 0..1。", "Maps signed pixel distance to 0..1 using the selected response curve.")),
            (NodeOp::Compare { .. }, "value") => Some(("比较结果", "Comparison result", "按所选关系比较两个 Float，输出可连接到 Select。", "Compares two Floats using the selected relation and can drive Select.")),
            (NodeOp::SwitchTime, "value") => Some(("时间分支值", "Time-switched value", "切换时刻前后选择对应 Float 输入。", "Selects the corresponding Float input before or after the switch time.")),
            _ => None,
        };
        if let Some(help) = specific {
            return help;
        }
        if matches!(op, NodeOp::SplitColor) {
            return match id {
                "r" => (
                    "红通道",
                    "Red",
                    "straight RGB 的红分量，作为普通 Float 输出，不声明坐标单位。",
                    "Red component of straight RGB as a generic Float, without coordinate units.",
                ),
                "g" => (
                    "绿通道",
                    "Green",
                    "straight RGB 的绿分量，作为普通 Float 输出。",
                    "Green component of straight RGB as a generic Float.",
                ),
                "b" => (
                    "蓝通道",
                    "Blue",
                    "straight RGB 的蓝分量，作为普通 Float 输出。",
                    "Blue component of straight RGB as a generic Float.",
                ),
                _ => (
                    "Alpha 通道",
                    "Alpha",
                    "透明度分量，作为普通 Float 输出。",
                    "Opacity component as a generic Float.",
                ),
            };
        }
        return match semantic {
            PortSemantic::PositionPixels => ("像素位置","Position (pixels)","图层左上角为 (0,0)，X 向右、Y 向下；单位是图层逻辑像素，与预览纹理分辨率无关。","Layer top-left is (0,0); X goes right and Y goes down. Units are layer logical pixels, independent of preview texture resolution."),
            PortSemantic::Uv => ("归一化坐标","Normalized UV","UV = Position / Resolution；图层范围内为 0..1。不要直接连接需要像素坐标的输入。","UV = Position / Resolution; it is 0..1 across the layer. Do not directly connect it to pixel-coordinate inputs."),
            PortSemantic::SizePixels if matches!(op,NodeOp::Resolution) => ("图层尺寸","Layer size","(宽度,高度)，单位是原图层逻辑像素；不是节点画布或宿主预览纹理的尺寸。","(width,height) in original layer logical pixels; not the node canvas or host preview texture size."),
            PortSemantic::SizePixels => ("像素值","Pixel value","参数声明的单位为 px；端口不声明它是位置还是尺寸，两者角色由目标输入说明。","The parameter declares px units. Position versus size role is described by the target input."),
            PortSemantic::Seconds if matches!(op,NodeOp::Time) => ("局部秒","Local seconds","效果局部时间，单位为秒；保留小数，不是绝对系统时间。","Effect-local time in seconds; fractional values are preserved, not absolute system time."),
            PortSemantic::Seconds => ("秒值","Seconds value","参数声明以秒为单位；可能表示时长或偏移，不自动代表宿主当前时钟。","Parameter-declared seconds; may represent duration or offset, not automatically the host's current clock."),
            PortSemantic::Frame if matches!(op,NodeOp::FrameIndex) => ("局部帧","Local frame","效果局部帧索引，保留小数帧；不要直接当作秒或像素长度使用。","Effect-local frame index, including fractional frames; do not directly treat it as seconds or pixel length."),
            PortSemantic::Frame => ("帧值","Frames value","参数声明以帧为单位；不自动代表宿主当前帧索引，也不隐式换算为秒。","Parameter-declared frames; not automatically the host's current frame index and not implicitly converted to seconds."),
            PortSemantic::Angle => ("角度值","Angle (degrees)","以度为单位；角度端口会按其节点语义换算，不会自动转为弧度。","Degrees; angle-aware nodes perform their declared conversion, with no automatic conversion to radians."),
            PortSemantic::Index => ("重复单元序号","Repeat index","由 Tile 或 Polar Repeat 产生的零起始序号，用于逐单元错帧与稳定随机。","Zero-based index from Tile or Polar Repeat for per-cell stagger and stable random values."),
            PortSemantic::CellIndex => ("网格单元坐标","Grid cell coordinate","Tile 网格中的零起始列、行坐标。","Zero-based column and row coordinates in a Tile grid."),
            PortSemantic::Count => ("数量","Count","非负数量或网格尺寸；编译时取整并限制最大值。","Nonnegative count or grid dimensions; rounded and bounded during compilation."),
            PortSemantic::DistancePixels => ("有符号距离","Signed distance","单位是图层逻辑像素，内侧负、边界零、外侧正；连接 SDF 运算、Fill 或 Stroke。","Layer logical pixels: negative inside, zero at the boundary, positive outside. Connect to SDF operations, Fill or Stroke."),
            PortSemantic::Color => ("颜色","Color","当前图声明工作空间/Alpha 模式中的 RGBA；颜色常量及参数本身以 straight RGBA 编辑。","RGBA in the graph's declared working space and alpha mode; color literals and parameters are edited as straight RGBA."),
            PortSemantic::Bool => ("开关","Boolean","true/false，只能接开关条件；不隐式转换为 Float。","true/false; connects to boolean conditions without implicit Float conversion."),
            PortSemantic::Image => ("图像句柄","Image handle","宿主图像或随工程携带的图像资源；先通过采样图像得到 Color。","A host image or an image resource carried with the project. Sample Image converts it to Color."),
            PortSemantic::Vector => ("数值向量","Numeric vector","普通 Vec2/Vec3；常量、组合与数学输出不证明像素/UV 单位，也不代表 3D 位置或网格属性。","Generic Vec2/Vec3. Constants, construction and arithmetic do not prove pixel/UV units or imply 3D positions or mesh attributes."),
            PortSemantic::Scalar if matches!(op,NodeOp::SdfFill|NodeOp::SdfStroke) => ("覆盖率","Coverage","0..1 的抗锯齿覆盖率，适合 Apply Mask 的 coverage 输入；不是像素距离。","Antialiased 0..1 coverage for Apply Mask's coverage input; not a pixel distance."),
            _ => ("数值","Value","普通 Float，单位未声明；数学结果不会自动继承输入单位。","Generic Float with unspecified units; arithmetic results do not automatically inherit input units."),
        };
    }
    match (op,id) {
        (NodeOp::Transform2D | NodeOp::Transform3D | NodeOp::Project3D,"position") => ("位置","Position","需要变换的点。","Point to transform."),
        (NodeOp::Transform2D | NodeOp::Transform3D,"translation") => ("平移","Translation","正值向右或向下移动。","Translation applied after rotation."),
        (NodeOp::Transform2D | NodeOp::Transform3D,"scale") => ("缩放","Scale","1 为原大小，负数翻转对应轴。","One preserves size, negative values flip an axis."),
        (NodeOp::Transform2D | NodeOp::Transform3D,"pivot") => ("轴心","Pivot","缩放和旋转的共同中心。","Shared rotation and scale pivot."),
        (NodeOp::Transform2D | NodeOp::Transform3D,"rotation") => ("旋转","Rotation","角度以度表示。","Rotation in degrees."),
        (NodeOp::Project3D,"camera") => ("摄影机位置","Camera","摄影机的世界坐标。","World-space camera position."),
        (NodeOp::Project3D,"target") => ("目标点","Target","摄影机指向的世界坐标。","World point the camera looks at."),
        (NodeOp::Project3D,"zoom") => ("焦距","Zoom","以像素表示的焦距。","Focal length in pixels."),
        (NodeOp::Project3D,"up") => ("上方向","Up","世界坐标中的向上方向。","Camera up direction in world space."),
        (NodeOp::Project3D,"center") => ("画面中心","Center","投影中心在图层中的像素坐标。","Center of projection in layer pixels."),
        (NodeOp::Atan2,"x") => ("X","X","方向的水平分量。","Horizontal component of the direction."),
        (NodeOp::Atan2,"y") => ("Y","Y","方向的垂直分量。","Vertical component of the direction."),
        (NodeOp::Text { .. } | NodeOp::GlyphAt { .. }, "size") => ("字号", "Font size", "每个 em 的像素数。零或负数隐藏文字。", "Pixels per em. A nonpositive size hides the text."),
        (NodeOp::Text { .. }, "center") => ("锚点", "Anchor", "垂直居中，水平方向按左、中、右对齐。", "Vertically centered anchor with left, center or right alignment."),
        (NodeOp::GlyphAt { index_mode: GlyphIndexMode::Normalized, .. }, "index") => ("字符位置", "Normalized glyph position", "0 选择第一个字符，1 选择最后一个字符，中间值按字符数均匀映射。", "Zero selects the first character and one the last, with the interval mapped evenly across the character set."),
        (NodeOp::GlyphAt { .. }, "index") => ("字符序号", "Glyph index", "从零开始，向下取整，负数和越界序号循环。", "Zero-based, rounded down and wrapped in either direction."),
        (NodeOp::SdfGlow,"radius") => ("发光半径","Radius","光晕在指定像素距离衰减到 1/16，零关闭。","Glow falls to 1/16 at this pixel radius, zero disables it."),
        (NodeOp::SdfGlow,"intensity") => ("强度","Intensity","乘以衰减后的覆盖率，输出限制在 0 到 1。","Multiplier for attenuation, clamped to unit coverage."),
        (NodeOp::ColorRamp { .. },"factor") => ("映射值","Factor","输入范围 0 到 1。","Normalized lookup value."),
        (NodeOp::ColorRamp { .. },"color_a") => ("颜色 A","Color A","起始颜色。","Start color."),
        (NodeOp::ColorRamp { .. },"color_b") => ("颜色 B","Color B","第一中间色。","First interior color."),
        (NodeOp::ColorRamp { .. },"color_c") => ("颜色 C","Color C","第二中间色。","Second interior color."),
        (NodeOp::ColorRamp { .. },"color_d") => ("颜色 D","Color D","结束颜色。","End color."),
        (NodeOp::ColorRamp { .. },"stop_b") => ("位置 B","Stop B","第一中间色的位置。","Position of the first interior color."),
        (NodeOp::ColorRamp { .. },"stop_c") => ("位置 C","Stop C","第二中间色的位置，最小为位置 B。","Position of the second interior color, limited by stop B."),
        (NodeOp::Mirror,"coordinate") => ("待镜像坐标","Coordinate","输入位置或 UV 坐标；启用的轴将围绕 pivot 折叠对称。","Position or UV coordinates to mirror across the enabled axes around pivot."),
        (NodeOp::Mirror,"pivot") => ("镜像轴心","Pivot","像素坐标或归一化坐标中的镜像轴心，与 coordinate 使用同一坐标系。","Mirror origin in the same pixel or normalized coordinate space as coordinate."),
        (NodeOp::Mirror,"mirror_x") => ("镜像 X","Mirror X","启用后按 X 轴折叠坐标，使轴两侧映射到同一侧。","Folds coordinates across the X axis so both sides map to one side."),
        (NodeOp::Mirror,"mirror_y") => ("镜像 Y","Mirror Y","启用后按 Y 轴折叠坐标，使轴两侧映射到同一侧。","Folds coordinates across the Y axis so both sides map to one side."),
        (NodeOp::PolarRepeat,"coordinate") => ("极坐标","Coordinate","以 center 为原点，将坐标折叠到相邻径向扇区。","Coordinate folded into a radial sector around center."),
        (NodeOp::PolarRepeat,"center") => ("重复中心","Center","极坐标扇区的旋转中心，与 coordinate 使用相同坐标系。","Rotation origin for the polar sectors, in the same space as coordinate."),
        (NodeOp::PolarRepeat,"segments") => ("扇区数量","Segments","径向重复的数量，取整后限制在 1 到 256。","Number of radial copies, rounded and limited to 1 through 256."),
        (NodeOp::PolarRepeat,"rotation") => ("扇区旋转","Rotation","以度为单位旋转径向重复布局。","Rotates the radial layout in degrees."),
        (NodeOp::Tile,"coordinate") => ("图层像素位置","Position","图层左上为原点的逻辑像素位置；输出为所在网格单元内以中心为原点的坐标。","Layer logical-pixel position from the top-left; output is centered within its grid cell."),
        (NodeOp::PathRepeat,"start") => ("起点","Start","归一化起点。","Normalized start point."),
        (NodeOp::PathRepeat,"control_a") => ("起点手柄","Start handle","归一化控制点。","First normalized control point."),
        (NodeOp::PathRepeat,"control_b") => ("终点手柄","End handle","归一化控制点。","Second normalized control point."),
        (NodeOp::PathRepeat,"end") => ("终点","End","归一化终点。","Normalized end point."),
        (NodeOp::PathRepeat,"copies") => ("数量","Copies","取整后限制为 1 至 64。","Rounded and clamped to 1 through 64."),
        (NodeOp::Clock,"start") => ("开始时间","Start time","进度开始的局部秒数。","Local time in seconds when progress starts."),
        (NodeOp::Clock,"duration") => ("时长","Duration","从开始到完成的秒数。","Duration in seconds."),
        (NodeOp::Tile,"grid_count") | (NodeOp::IndexContext,"grid_count") => ("列与行","Columns and rows","网格的列数和行数；各维取整并限制在 1 到 4096。","Grid columns and rows, rounded and limited to 1 through 4096 per axis."),
        (NodeOp::Tile,"cell") | (NodeOp::IndexContext,"cell") => ("网格单元","Grid cell","零起始列、行坐标，可直接输入 Index Context。","Zero-based column and row coordinates; can feed Index Context directly."),
        (NodeOp::IndexContext,"position") => ("待索引位置","Position","按图层尺寸和列行数换算成网格单元；可改接重复节点输出的序号和总数。","Maps layer position to a grid cell; alternatively connect a repeat node's index and count."),
        (NodeOp::IndexContext,"index") => ("重复序号","Repeat index","可与 count 同时连接 Tile 或 Polar Repeat 的 index。","Connect the index output of Tile or Polar Repeat together with count."),
        (NodeOp::IndexContext,"count") => ("重复总数","Repeat count","与 index 配对连接重复节点的 count 输出。","Connect the repeat node's count output together with index."),
        (NodeOp::IndexContext,"progress") => ("序号进度","Index progress","按行优先序号归一化到 0..1；单个单元返回 0。","Row-major index normalized to 0..1; a single cell returns 0."),
        (NodeOp::Stagger,"time") => ("时间","Time","效果局部秒数；按 index 逐单元扣除 delay。","Effect-local time in seconds, offset by delay times index."),
        (NodeOp::Stagger,"index") => ("重复序号","Repeat index","每个重复单元的零起始序号。","Zero-based index for each repeated element."),
        (NodeOp::Stagger,"delay") => ("逐项延迟","Delay per element","每增加一个序号扣除的秒数；适合连接 AE 时间并逐单元错帧。","Seconds subtracted per index step for per-element timing offsets."),
        (NodeOp::Random,"index") => ("稳定序号","Stable index","整数化后与 seed 共同决定随机值；相同索引和种子在任意帧结果不变。","Rounded with the seed to produce a deterministic value that is constant across frames."),
        (NodeOp::Random,"seed") => ("随机种子","Seed","改变序列而不改变时间行为的整数种子。","Integer seed that changes the sequence without introducing time dependence."),
        (NodeOp::Random,"minimum") => ("随机下界","Minimum","随机值区间下界；可以高于 maximum 以反向映射。","Lower bound of the random range; may exceed maximum to reverse the mapping."),
        (NodeOp::Random,"maximum") => ("随机上界","Maximum","随机值区间上界。","Upper bound of the random range."),
        (NodeOp::Oscillator { .. },"frequency") => ("频率","Frequency","每秒周期数；负值反向播放波形。","Cycles per second; negative values reverse the waveform."),
        (NodeOp::Oscillator { .. },"phase") => ("相位","Phase","以度为单位的周期偏移。","Cycle offset in degrees."),
        (NodeOp::Oscillator { .. },"amplitude") => ("振幅","Amplitude","波形相对 offset 的幅度。","Waveform amplitude around offset."),
        (NodeOp::Oscillator { .. },"offset") => ("中心值","Offset","叠加在波形上的中心值。","Value added to the waveform."),
        (NodeOp::Falloff { .. },"start") => ("开始距离","Start distance","距离从此处开始由 0 变化到 end 对应的 1。","Distance where the factor begins changing from 0 toward 1 at end."),
        (NodeOp::Falloff { .. },"end") => ("结束距离","End distance","与 start 共同定义过渡区间；反向端点会反转渐变。","Defines the transition range with start; reversed endpoints reverse the falloff."),
        (NodeOp::Compare { .. },"a") => ("左值","A","参与比较的第一个 Float。","First Float value to compare."),
        (NodeOp::Compare { .. },"b") => ("右值","B","参与比较的第二个 Float。","Second Float value to compare."),
        (NodeOp::SwitchTime,"time") => ("当前时间","Time","秒数小于 switch_time 时输出 before，否则输出 after。","Outputs before when time is less than switch_time, otherwise after."),
        (NodeOp::SwitchTime,"switch_time") => ("切换时刻","Switch time","以秒为单位的分界时刻。","Boundary time in seconds."),
        (NodeOp::SwitchTime,"before") => ("切换前","Before","分界时刻之前的输出值。","Output value before the boundary."),
        (NodeOp::SwitchTime,"after") => ("切换后","After","分界时刻及之后的输出值。","Output value at and after the boundary."),
        (NodeOp::SdfArc,"start_angle") => ("起始角度","Start angle","圆弧起点角度，以度为单位；从正 X 方向开始，正角度沿画面顺时针。","Arc start in degrees from +X; positive angles run clockwise on screen."),
        (NodeOp::SdfArc,"end_angle") => ("结束角度","End angle","圆弧终点角度，以度为单位；小于起点时顺时针跨过 360 度边界。","Arc end in degrees; values below the start sweep clockwise across the 360-degree boundary."),
        (NodeOp::SdfArc | NodeOp::SdfTriangle | NodeOp::SdfPolygon,"radius") => ("外接半径","Circumradius","规则图元外接圆半径，单位为图层逻辑像素。","Circumradius of the regular primitive in layer logical pixels."),
        (NodeOp::SdfArc,"width") => ("弧线全宽","Arc width","以路径中心线为基准向两侧各延伸一半；像素全宽为零时输出细线距离。","Full stroke width around the arc path; zero produces a thin-line distance field."),
        (NodeOp::SdfTriangle | NodeOp::SdfPolygon,"rotation") => ("旋转角度","Rotation (degrees)","以度为单位调整规则图元方向。","Adjusts the regular primitive orientation in degrees."),
        (NodeOp::SdfPolygon,"sides") => ("边数","Sides","取整并限制在 3 到 64 的规则多边形边数。","Rounded regular-polygon side count, limited to 3 through 64."),
        (NodeOp::SampleImage{coordinates:SampleCoordinates::Pixels},"coordinate") => ("采样像素位置","Sample position (pixels)","图层左上为原点，X 右、Y 下，单位是逻辑像素；例如连接 Position。","Layer top-left origin, X right/Y down, in logical pixels; connect Position, for example."),
        (NodeOp::SampleImage{coordinates:SampleCoordinates::Uv},"coordinate") => ("采样 UV","Sample UV","归一化采样坐标；图层范围内为 0..1，例如连接 UV。","Normalized sample coordinates, 0..1 across the layer; connect UV, for example."),
        (_,"position") => ("像素位置","Position (pixels)","要评估距离的图层逻辑像素坐标；左上为原点，X 右、Y 下。已知 UV 输入必须先换算。","Layer logical pixel coordinates to evaluate; top-left origin, X right/Y down. Known UV sources must be converted first."),
        (_,"center") => ("像素中心","Center (pixels)","形状中心，单位是图层逻辑像素，与 position 使用同一坐标系。","Shape center in layer logical pixels, using the same coordinate system as position."),
        (_,"radius") => ("半径","Radius (pixels)","非负像素半径；负值按零处理，圆角矩形半径还限制到最小半尺寸内。","Nonnegative pixel radius; negatives act as zero. Rounded-rectangle radius additionally clamps to its smallest half size."),
        (_,"half_size") => ("半尺寸","Half size (pixels)","(半宽,半高)，单位是逻辑像素。例如 (24,12) 得到 48×24 的完整尺寸。","(half width, half height) in logical pixels. For example, (24,12) gives full dimensions of 48×24."),
        (_,"width") => ("全宽","Full width (pixels)","像素全宽而非半宽；负值按零处理。SDF Stroke 以边界为中心向两侧各延伸 width/2。","Full pixel width, not half width; negatives act as zero. SDF Stroke extends width/2 to either side of the boundary."),
        (_,"smoothness") => ("融合宽度","Blend width (pixels)","平滑并集的像素宽度；零或负值退回普通并集。不是颜色混合系数。","Pixel width for smooth union; zero or negative values fall back to ordinary union. Not a color-mix factor."),
        (NodeOp::SdfLine|NodeOp::SdfCapsule,"a") => ("起点","Start (pixels)","线段起点，图层左上为原点，单位是逻辑像素。","Segment start in layer logical pixels, using the top-left origin."),
        (NodeOp::SdfLine|NodeOp::SdfCapsule,"b") => ("终点","End (pixels)","线段终点，与起点/position 使用同一逻辑像素坐标系。","Segment end, in the same logical-pixel coordinate system as start/position."),
        (_,"distance") => ("有符号距离","Signed distance","以逻辑像素为单位的 SDF，内负/外正；不能把普通 Float 隐式转为 Distance Pixels。","SDF in logical pixels, negative inside/positive outside. Ordinary Float does not implicitly convert to Distance Pixels."),
        (NodeOp::SdfUnion|NodeOp::SdfIntersection|NodeOp::SdfDifference|NodeOp::SdfSmoothUnion,"a") => ("距离 A","Distance A","第一个形状的 Distance Pixels 输出；形状需使用同一像素坐标系。","First shape's Distance Pixels output; shapes must use the same pixel coordinate system."),
        (NodeOp::SdfUnion|NodeOp::SdfIntersection|NodeOp::SdfDifference|NodeOp::SdfSmoothUnion,"b") => ("距离 B","Distance B","第二个形状的 Distance Pixels 输出；融合的是距离场而不是颜色。","Second shape's Distance Pixels output; combine distance fields rather than colors."),
        (_,"image") => ("宿主图像","Host image","Image 句柄，只能来自已有宿主图像来源节点，不能直接作为 Color 使用。","Image handle from a supported host image source; cannot be used directly as Color."),
        (_,"coverage") => ("覆盖率","Coverage","0..1 标量，限制后乘到 Alpha；保持 straight RGB，不进行图层合成。","0..1 scalar, clamped and multiplied into alpha; straight RGB is preserved, without layer compositing."),
        (_,"color") => ("颜色","Color","RGBA Color 输入；按图的工作空间/Alpha 模式处理。反相等 RGB 运算不反转 Alpha。","RGBA Color input in the graph's working-space/alpha contract. RGB operations such as Invert do not invert alpha."),
        (NodeOp::CombineColor,"r") => ("红通道","Red","Float 红通道；与其他三个通道显式组成 RGBA。","Float red channel, explicitly combined with the other three RGBA channels."),
        (NodeOp::CombineColor,"g") => ("绿通道","Green","Float 绿通道；常规颜色范围为 0..1。","Float green channel; conventional color range is 0..1."),
        (NodeOp::CombineColor,"b") => ("蓝通道","Blue","Float 蓝通道；常规颜色范围为 0..1。","Float blue channel; conventional color range is 0..1."),
        (NodeOp::CombineColor,"a") => ("Alpha 通道","Alpha","Float 透明度通道；0 为透明、1 为不透明。","Float opacity channel; 0 is transparent and 1 is opaque."),
        (_,"condition") => ("开关条件","Condition","Bool 条件，为真/假时选择对应分支；两路 value_type 必须相同。","Bool condition selecting its true/false branch; both branches require the same value_type."),
        (_,"true_value") => ("为真时的值","True value","condition 为 true 时输出该值，不能与另一分支隐式换型。","Output when condition is true; no implicit type conversion between branches."),
        (_,"false_value") => ("为假时的值","False value","condition 为 false 时输出该值。","Output when condition is false."),
        (_,"factor") => ("插值系数","Factor","Float 插值系数；Color Mix 限制为 0..1，Math Lerp 允许外插。","Float interpolation factor; Color Mix clamps to 0..1, while Math Lerp allows extrapolation."),
        (_,"min") => ("下界","Minimum","与 value 相同数值形状；Clamp 会自动排序上下界，当前不传播单位。","Same numeric shape as value; Clamp orders its bounds, without unit propagation."),
        (_,"max") => ("上界","Maximum","与 value 相同数值形状；上下界可交换。","Same numeric shape as value; bounds may be swapped."),
        (_,"edge0") => ("过渡端点 0","Edge 0","Smoothstep 第一端点，形状与 value 相同；两端点自动排序。","First Smoothstep endpoint, same shape as value; endpoints are sorted."),
        (_,"edge1") => ("过渡端点 1","Edge 1","Smoothstep 第二端点；端点重合时返回阶跃。","Second Smoothstep endpoint; equal endpoints return a step."),
        (_,"x") => ("X 分量","X component","显式 Float 分量；组合后的向量不自动声明像素或 UV 单位。","Explicit Float component; the constructed vector does not automatically declare pixel or UV units."),
        (_,"y") => ("Y 分量","Y component","显式 Float 分量，不进行隐式标量广播。","Explicit Float component without implicit scalar broadcasting."),
        (_,"z") => ("Z 分量","Z component","普通向量的 Float 分量，不代表宿主提供的 3D 位置或深度。","Float component of a generic vector, not host-provided 3D position or depth."),
        (_,"a") => ("输入 A","Input A","第一路同类型数值/颜色；运算本身不证明坐标单位。","First same-type numeric/color input; the operation does not prove coordinate units."),
        (_,"b") => ("输入 B","Input B","第二路同类型数值/颜色；没有隐式广播或类型转换。","Second same-type numeric/color input without implicit broadcast or conversion."),
        _ => ("数值","Value","按端口的 value_type 输入；普通数学输入/输出未声明坐标单位。","Input according to value_type; generic arithmetic inputs/outputs have unspecified coordinate units."),
    }
}

pub fn node_description(operation: &NodeOp) -> (&'static str, &'static str) {
    match operation {
        NodeOp::Blend { .. } => ("使用 15 种可分离模式合成两个颜色；强度控制源不透明度，遵循图的工作空间，数值限制在 0..1。", "Composites two colors with 15 separable modes. Strength controls source opacity in the graph working space; values bounded to 0..1."),
        NodeOp::Noise { .. } => ("生成二维值噪声或梯度噪声，支持 1..4 层；显式 UV，可调缩放、偏移和种子，同时输出因子与灰度颜色。", "Generates 2D Value or Perlin gradient noise with 1..4 octaves. Explicit UV, adjustable scale/offset/seed, factor and grayscale outputs."),
        NodeOp::Gradient { .. } => ("在线性、径向和顺时针角向模式中生成双色渐变与 0..1 因子；需要显式 UV，衰减指数可调。", "Generates a two-color gradient and 0..1 factor in linear, radial or clockwise conic mode; requires explicit UV and supports adjustable falloff."),
        NodeOp::Group { .. } => ("双击或 Tab 进入子图；Ctrl+Tab 返回；Alt+G 解包。分组保留端口类型、单位和原始计算结果。", "Double-click or Tab to enter; Ctrl+Tab returns; Alt+G ungroups. Boundaries preserve types, units and computation."),
        NodeOp::GroupInput { .. } => ("从父图读取节点组输入；边界节点不可删除。", "Reads the group inputs from its parent graph. This boundary node cannot be deleted."),
        NodeOp::GroupOutput { .. } => ("把内部结果交给父图的组输出；边界节点不可删除。", "Routes internal values to the parent group outputs. This boundary node cannot be deleted."),
        NodeOp::Time => ("输出效果局部秒 fx.clock.x，保留小数。用速度换算为位移后再连接像素位置。","Outputs effect-local seconds fx.clock.x, including fractions. Convert using a speed before producing a pixel position."),
        NodeOp::TimeControl { .. } => ("时间留空时跟随播放。开始时间和序号 × 间隔决定起点，速度控制播放快慢，局部秒可驱动时间表。", "Time Control"),
        NodeOp::EaseCurve => ("沿三次贝塞尔曲线重映射进度。横轴为时间，纵轴为数值，纵向可越过端点。", "Ease Curve"),
        NodeOp::Dynamics { .. } => ("按进度生成可倒放的弹簧、惯性、阻尼或弹跳。强度为零时沿用输入进度。场可直接驱动实例影响器并保留过冲。", "Dynamics"),
        NodeOp::InstanceSelector { .. } => ("序号从零开始，范围含两端。按行列选择需要网格，场阈值接上游权重。柔化宽度使用所选范围的单位。", "Instance Selector"),
        NodeOp::InstanceText { .. } => ("按字符、空白分词或行拆分。直接渲染实例，或将图元和数量接到其他排列。替换序号为负时显示原文。", "Text Instances"),
        NodeOp::CharacterContext => ("获取文字在源排版中的序号、行号、排版尺寸和基线位置，序号从零开始。", "Character Attributes"),
        NodeOp::CharacterReplace { .. } => ("输出接文字实例的替换序号。进度到 1 恢复原文。数字滚动时使用以 0123456789 开头的替换集。", "Character Replacement"),
        NodeOp::Clock => ("输出局部秒、帧和帧率，按开始时间和时长生成进度。","Local seconds, frame, frame rate and progress over a duration."),
        NodeOp::ImageCoordinates => ("输出图像的 UV、像素位置、中心、尺寸和宽高比。","Image UV, pixel position, center, size and aspect ratio."),
        NodeOp::InstanceLocal => ("在变换后的图元内取坐标。中心为像素原点，左上角为 UV 原点。仅用于自定义图元的颜色分支。", "Instance Local Coordinates"),
        NodeOp::InstanceSurface => ("将按图元坐标计算的文字、遮罩或颜色作为实例内容，半尺寸决定可见边界。", "Instance Surface"),
        NodeOp::InstanceImage => ("将输入图像按 UV 放入图元范围，保留原图透明度。请按照图像比例设置半尺寸。", "Instance Image"),
        NodeOp::InstancePath => ("沿三次贝塞尔曲线等分参数，可跟随切线旋转。偏移按路径比例循环，最多 256 个实例。", "Instance Path"),
        NodeOp::InstanceAlongPath => ("在画面中心沿路径分布 1–256 个图元。按原路径进度排列，变形后跟随切线。可接图元列表和实例上下文。","Distribute 1–256 shapes by source path progress around the frame center, following the deformed tangent."),
        NodeOp::InstanceSpline { .. } => ("按多段贝塞尔曲线分布，可按设计画幅等距采样或读取 AE 路径快照。","Distribute by arc length along a multi-segment Bezier path."),
        NodeOp::ShapeMerge => ("将上层图元叠到底层之上，保留各自的局部坐标。", "Merge two shapes in drawing order."),
        NodeOp::ShapeSelect => ("序号向下取整，偶数选 A，奇数选 B。可接实例序号或时间。", "Select A for even indices and B for odd indices."),
        NodeOp::ShapeTransform => ("图元绕自身原点缩放、旋转，再按像素平移。负缩放可镜像。", "Scale, rotate and translate a child shape."),
        NodeOp::PathShape { .. } => ("绘制贝塞尔路径。修剪起止为 0 至 1，偏移按圈循环。仅闭合路径填充，填充不随描边修剪。", "Bezier path with stroke trim, cyclic offset and closed fill."),
        NodeOp::ShapeList { .. } => ("按序号在 2 至 8 个图元间切换，从 0 开始，负数与越界序号循环。", "Select a shape by wrapping a zero-based index."),
        NodeOp::PathDeform { .. } => ("接路径图元，沿法线产生波浪或噪声。振幅以像素计，相位可接时间。", "Displace a path along its normals using waves or noise."),
        NodeOp::PathSample => ("接路径图元或路径变形。按修剪前的进度输出局部像素位置、单位切线、法线与朝向角度。", "Sample the untrimmed local path, tangent, normal and angle in degrees."),
        NodeOp::InstanceShape => ("用半尺寸、圆角和颜色定义可重复的图形。", "Instance Shape"),
        NodeOp::InstanceGrid => ("以画幅中心为原点按行排列，最多 256 个实例。", "Instance Grid"),
        NodeOp::InstanceRing => ("按角度环绕中心排列，最多 256 个实例。", "Instance Ring"),
        NodeOp::InstanceContext => ("自动读取所在渲染分支的原始中心、序号、数量和稳定随机值。", "Instance Context"),
        NodeOp::InstanceLinear => ("沿起点到终点投影，权重从 0 增至 1。", "Instance Linear"),
        NodeOp::InstanceNoise => ("按实例中心采样连续噪声，速度为零时冻结。", "Instance Noise"),
        NodeOp::InstanceRandom => ("按实例序号和种子生成稳定随机权重。", "Instance Random"),
        NodeOp::InstanceLayer { .. } => ("按实例中心读取图像亮度或透明度。", "Instance Layer"),
        NodeOp::InstancePathField { .. } => ("沿多段贝塞尔路径向两侧衰减。", "Instance PathField"),
        NodeOp::InstanceSdf => ("连接有符号距离，使用实例上下文的中心驱动图元位置。", "Instance Sdf"),
        NodeOp::InstanceFieldMix { .. } => ("混合两路场，结果限制在 0 到 1。", "Instance FieldMix"),
        NodeOp::InstanceRemap { .. } => ("将输入区间映射到输出区间，交换输出端点可反向。", "Instance Remap"),
        NodeOp::InstanceFieldPreview => ("以灰度显示权重。网格决定序号场的列数和行数。", "Instance FieldPreview"),
        NodeOp::InstanceWave => ("按实例序号错开波形，自动读取当前时间。", "Instance Wave Field"),
        NodeOp::InstanceRadial => ("根据实例的初始中心到焦点的距离计算权重。", "Instance Radial Field"),
        NodeOp::InstanceField => ("将公式或多个场组合得到的数值限制在零到一之间。", "Instance Field"),
        NodeOp::InstanceTransform => ("按场权重控制每个实例的位移、旋转、缩放、着色和不透明度。串联影响器可为不同属性指定不同的场。", "Drive position, rotation, scale, color and opacity by field weight. Chain effectors for independent fields."),
        NodeOp::InstanceRender => ("按序号从小到大叠加实例，保留透明背景和跨单元的图形。", "Instance Render"),
        NodeOp::PathRepeat => ("沿三次贝塞尔曲线等参数分布 1 至 64 个单元，返回最近单元的局部坐标、中心和序号。","Places 1 to 64 copies at equal parameter steps along a cubic Bezier curve and returns the nearest copy."),
        NodeOp::FrameIndex => ("输出效果局部帧 fx.clock.y，保留小数；它不是秒数。","Outputs effect-local frames fx.clock.y, including fractions; it is not a seconds value."),
        NodeOp::Resolution => ("输出原图层逻辑像素尺寸 (宽,高)，不是预览纹理尺寸。","Outputs original layer logical-pixel dimensions (width,height), not preview texture size."),
        NodeOp::Position => ("输出当前片元的图层逻辑像素位置；左上为原点，X 向右、Y 向下。","Outputs the fragment's layer logical-pixel position; top-left origin, X right and Y down."),
        NodeOp::Uv => ("输出 Position / Resolution 的归一化 UV；使用像素距离场时需要显式换算。","Outputs normalized Position / Resolution UV; explicitly convert when using pixel distance fields."),
        NodeOp::UvMapping => ("对归一化 UV 先绕轴心缩放，再按角度旋转，最后平移；这是采样坐标变换，负缩放可翻转图像。","Scale normalized UV around the pivot, rotate in degrees, then translate. This transforms sample coordinates; negative scale mirrors the image."),
        NodeOp::Image{source:ImageSource::Input} => ("当前效果 pass 的宿主输入图像句柄；通过 Sample Image 读取像素。","Host input-image handle for the current effect pass; read pixels with Sample Image."),
        NodeOp::Image{source:ImageSource::Source} => ("效果链原始图层图像句柄；与当前 pass 输入来源不同。","Original layer-image handle before the effect chain, distinct from the current pass input."),
        NodeOp::ImageAsset{..} => ("随节点图携带的 sRGB 图片；通过采样图像读取，像素坐标使用图片自身尺寸。","An sRGB image carried with the graph. Read with Sample Image; pixel coordinates use the image's own dimensions."),
        NodeOp::SampleImage{coordinates:SampleCoordinates::Pixels} => ("按像素坐标采样 Image 并输出 RGBA Color；宿主图像使用图层逻辑尺寸，图像资源使用自身尺寸。","Samples Image at pixel coordinates and returns RGBA Color. Host images use layer logical dimensions; image resources use their own dimensions."),
        NodeOp::SampleImage{coordinates:SampleCoordinates::Uv} => ("按归一化 UV 采样 Image，输出 RGBA Color；不能直接输入已知像素位置。","Samples Image with normalized UV and returns RGBA Color; known pixel positions cannot directly feed this mode."),
        NodeOp::Float{..} => ("有限 Float 常量，范围 ±1e6；数值自身未声明单位。","Finite Float literal within ±1e6; the value itself declares no units."),
        NodeOp::Vec2{..} => ("普通二维数值向量。它可用作明确的坐标常量，但不会自动被标为像素位置或 UV。","Generic two-component numeric vector. It can supply an explicit coordinate literal but is not automatically labeled pixel Position or UV."),
        NodeOp::Vec3{..} => ("普通三维数值向量；N1 未提供网格位置、法线、深度或 3D 场景执行上下文。","Generic three-component numeric vector; N1 supplies no mesh position, normal, depth or 3D scene execution context."),
        NodeOp::Color{..} => ("所声明工作空间中的 straight RGBA 常量，各通道在 0..1；图的预乘契约由编译器处理。","Straight RGBA literal in the declared working space, with channels in 0..1; the compiler handles the graph's premultiplied contract."),
        NodeOp::Bool{..} => ("布尔开关常量，用于 Select 等条件输入；不隐式变为 Float。","Boolean literal for conditions such as Select; does not implicitly become Float."),
        NodeOp::Parameter{..} => ("通过稳定参数 ID 读取 SDK 公开参数；默认值、范围和动画声明来自文档参数定义。","Reads an SDK public parameter by stable ID; default, range and animation declaration come from the document definition."),
        NodeOp::Math{operation,..} => match operation {
            MathOp::Add => ("相同数值形状逐分量相加；无隐式广播，结果不传播或证明坐标单位。","Adds same-shape values componentwise; no implicit broadcast or unit propagation/proof."),
            MathOp::Subtract => ("逐分量计算 A−B；输入形状相同，输出单位未声明。","Subtracts B from A componentwise; input shapes match and output units are unspecified."),
            MathOp::Multiply => ("相同形状逐分量相乘；Float 乘 Vec2 需先 Splat。输出不证明像素/UV 单位。","Multiplies same-shape values componentwise; Float × Vec2 needs Splat first. Output does not prove pixel/UV units."),
            MathOp::Divide => ("逐分量计算 A/B；分母绝对值 ≤1e−6 时返回零。输出不传播单位。","Divides A by B componentwise; denominator magnitude ≤1e−6 returns zero. Units are not propagated."),
            MathOp::Min => ("逐分量取较小值，输入形状相同；输出单位未声明。","Takes componentwise minima of matching shapes; output units are unspecified."),
            MathOp::Max => ("逐分量取较大值，输入形状相同；输出单位未声明。","Takes componentwise maxima of matching shapes; output units are unspecified."),
            MathOp::Abs => ("逐分量取绝对值；普通数值运算不传播距离或坐标单位。","Takes componentwise absolute values; generic numeric operations do not propagate distance/coordinate units."),
            MathOp::Sin => ("逐分量计算正弦，数值按弧度解释；输出为普通标量/向量。","Computes componentwise sine, interpreting values as radians; output is a generic scalar/vector."),
            MathOp::Cos => ("逐分量计算余弦，数值按弧度解释；输出为普通标量/向量。","Computes componentwise cosine, interpreting values as radians; output is a generic scalar/vector."),
            MathOp::Sqrt => ("逐分量开平方；负数返回零，输出单位未声明。","Takes componentwise square roots; negative inputs return zero and output units are unspecified."),
            MathOp::Floor => ("逐分量向下取整；输出单位未声明。","Rounds each component down; output units are unspecified."),
            MathOp::Fract => ("输出 value−floor(value) 的重复小数部分，用于周期图案；不传播单位。","Returns the repeating fractional part value−floor(value) for periodic patterns; units are not propagated."),
            MathOp::Clamp => ("将 value 限制到排序后的 min/max 之间；形状相同，输出单位未声明。","Clamps value between sorted min/max bounds of matching shape; output units are unspecified."),
            MathOp::Lerp => ("用 Float factor 在同形状 A/B 之间插值，允许超出 0..1 外插；不传播单位。","Interpolates matching-shape A/B using Float factor, allowing extrapolation outside 0..1; units are not propagated."),
            MathOp::Smoothstep => ("排序两个端点后产生平滑过渡；端点重合时返回阶跃，输出单位未声明。","Produces a smooth transition between sorted endpoints; equal endpoints return a step and output units are unspecified."),
            MathOp::Dot => ("对同形状 Vec2/Vec3 求点积，返回普通 Float；未跟踪相乘后的单位。","Takes the dot product of matching Vec2/Vec3 inputs, returning generic Float; product units are not tracked."),
            MathOp::Length => ("计算 Vec2/Vec3 的欧氏长度，返回普通 Float；未跟踪输入单位。","Returns the Euclidean length of Vec2/Vec3 as generic Float; input units are not tracked."),
            MathOp::Normalize => ("归一化 Vec2/Vec3；零向量返回零，输出为普通向量且不证明坐标语义。","Normalizes Vec2/Vec3; zero vectors return zero, and output remains a generic vector without proven coordinate meaning."),
            MathOp::Modulo => ("按正周期逐分量取模；负周期按绝对值处理，周期为零时返回零。","Computes a positive componentwise remainder; negative periods use their absolute value and zero periods return zero."),
        },
        NodeOp::Splat{..} => ("显式把一个 Float 复制到 Vec2/Vec3 各分量；结果不自动声明坐标单位。","Explicitly replicates a Float into all Vec2/Vec3 components; the result does not automatically declare coordinate units."),
        NodeOp::CombineVec2|NodeOp::CombineVec3 => ("显式组合各个 Float 分量，得到普通数值向量；不假设位置或尺寸单位。","Explicitly combines Float components into a generic numeric vector without assuming position or size units."),
        NodeOp::CombineColor => ("显式组合 R/G/B/Alpha 四个 Float 通道得到 Color。","Explicitly combines R/G/B/Alpha Float channels into Color."),
        NodeOp::SplitColor => ("拆分 Color 的 straight R/G/B/Alpha 通道，输出普通 Float。","Splits Color's straight R/G/B/Alpha channels into generic Floats."),
        NodeOp::ColorMath{operation:ColorOp::Invert} => ("反相 straight RGB 并保留 Alpha，再恢复图声明的 Alpha 契约。","Inverts straight RGB, preserves alpha and restores the graph's declared alpha contract."),
        NodeOp::ColorMath{operation:ColorOp::Mix} => ("按限制到 0..1 的 Float 系数逐通道混合两路 Color；不是图层合成器。","Mixes two Colors componentwise using a Float factor clamped to 0..1; not a layer compositor."),
        NodeOp::ColorMath{operation:ColorOp::Multiply|ColorOp::Screen} => ("逐通道执行正片叠底/滤色；输出 Alpha 为两输入 Alpha 的乘积。","Performs componentwise multiply/screen; output alpha is the product of input alphas."),
        NodeOp::ColorMath{operation:ColorOp::SrgbEncode|ColorOp::SrgbDecode} => ("显式 sRGB 编码/解码 RGB；Alpha 不参与色彩传递函数。","Explicitly sRGB-encodes/decodes RGB; alpha does not participate in the transfer function."),
        NodeOp::ApplyMask => ("将限制后的覆盖率乘到 Alpha，保留 straight RGB；不执行图层混合。","Multiplies clamped coverage into alpha, preserving straight RGB; does not perform layer blending."),
        NodeOp::Select{..} => ("根据 Bool 选择两路同类型值；Image 选择需要额外 pass 规划，N1 不支持。","Selects between two same-type values using Bool. Image selection needs additional pass planning and is unsupported by N1."),
        NodeOp::Transform2D => ("绕像素轴心缩放并旋转图形，再平移到目标位置。将输出接到图形或像素采样。", "Inverse sample mapping for translation, clockwise rotation and scaling about a pixel pivot."),
        NodeOp::Atan2 => ("用 Y 和 X 计算方向，同时输出度数和弧度。零向量的方向为零。", "Computes atan2(y,x) in degrees and radians, returning zero at the origin."),
        NodeOp::SplitVec2 => ("取出位置、UV 或网格单元的两个分量。", "Extracts the two scalar components of a position, UV or grid cell."),
        NodeOp::SplitVec3 => ("取出世界坐标或三维向量的三个分量。", "Extracts the three scalar components of a world position or vector."),
        NodeOp::Text { .. } => ("将单行文字排在像素锚点上，输出有符号距离和遮罩。字体轮廓随图保存。", "Places a single line at a pixel anchor, returning signed distance and coverage from an embedded atlas."),
        NodeOp::GlyphAt { index_mode: GlyphIndexMode::Normalized, .. } => ("用 0 到 1 的输入在字符集中均匀选字，适合直接连接随机值或归一化进度。", "Selects evenly from the character set using a 0 to 1 input, ready for random values or normalized progress."),
        NodeOp::GlyphAt { .. } => ("按序号从字符集中循环取字，重复字符和空格占位。整数序号可连接网格索引或稳定随机。", "Cycles through Unicode scalars in source order, including duplicates and spaces. Integer indices accept grid indices or stable random values."),
        NodeOp::SdfGlow => ("从有符号距离生成柔和的外发光遮罩。颜色和叠加方式可以独立调整。", "Computes an analytic outer glow mask from a signed distance field."),
        NodeOp::ColorRamp { .. } => ("用四个颜色和两个可调中间位置把数值映射为颜色。支持平滑、线性和分段。", "Maps a factor to four colors with movable stops and linear, smooth or step interpolation."),
        NodeOp::Transform3D => ("绕三维轴心缩放，依次旋转 X、Y、Z，再平移。", "Scales about a pivot, rotates around X, Y and Z in order, then translates a point."),
        NodeOp::Project3D => ("按摄影机位置、目标、上方向与焦距投影世界坐标，输出像素位置、深度和可见性。", "Projects a world point through a look-at camera to pixel position, depth and visibility."),
        NodeOp::Mirror => ("围绕轴心折叠 X 和/或 Y 坐标，输入输出保留坐标数值形状；可用于位置、UV 和距离场。","Folds coordinates across the X and/or Y axes around a pivot while preserving their numeric space; useful with positions, UVs and distance fields."),
        NodeOp::PolarRepeat => ("把坐标折叠到重复径向扇区并输出扇区序号和总数；序号可直接驱动错帧或确定性随机。","Folds coordinates into repeated radial sectors and outputs the sector index and count for stagger or deterministic random values."),
        NodeOp::Tile => ("把像素位置映射到网格单元中心局部坐标，同时输出行优先单元坐标、序号和总数。","Maps pixel positions to cell-centered local coordinates and outputs row-major cell coordinates, index and count."),
        NodeOp::IndexContext => ("从图层位置、网格单元，或重复节点提供的序号与总数计算索引上下文和 0..1 进度。","Computes index context and 0..1 progress from layer position, a grid cell, or a repeat node's index/count pair."),
        NodeOp::Stagger => ("按重复单元序号从局部时间中减去逐项延迟；完全由当前时间、序号和延迟决定，支持跳帧与倒放。","Offsets local time by index times delay; depends only on current time, index and delay, so seeks and reverse playback are deterministic."),
        NodeOp::Random => ("使用整数哈希从序号和种子生成四路固定随机值；不读取时间，跳帧、倒放和重新渲染保持一致。","Uses an integer hash of index and seed for stable random values; independent of time, seeking and playback direction."),
        NodeOp::Oscillator { .. } => ("按选择的波形、频率和相位计算时间函数；结果由当前时间决定，不依赖帧顺序。","Evaluates the selected waveform from time, frequency and phase; independent of frame evaluation order."),
        NodeOp::Falloff { .. } => ("将有符号像素距离映射到 0..1，可选线性、平滑或阶跃模式，并支持反向范围。","Maps signed pixel distance to 0..1 with linear, smooth or step response and reversible ranges."),
        NodeOp::Compare { .. } => ("按选择的比较关系比较两个 Float，输出 Bool 供 Select 等条件节点使用。","Compares two Floats using the selected relation and outputs Bool for conditional nodes such as Select."),
        NodeOp::Timeline { .. } => ("按帧号或秒数查询最多 8 列的关键点表，每列可独立设置插值。时间留空时自动跟随播放。","Sample up to eight named channels by frame or second, each with its own interpolation. An unconnected clock follows playback."),
        NodeOp::SwitchTime => ("在指定秒数前后切换两个 Float 输入；比较当前求值时间，不依赖先前帧。","Switches between two Float inputs at a specified time, without depending on previously evaluated frames."),
        NodeOp::SdfCircle => ("在像素坐标中计算圆的有符号距离：内侧负、边界零、外侧正。","Computes a circle's signed distance in pixel coordinates: negative inside, zero at the boundary, positive outside."),
        NodeOp::SdfArc => ("计算有宽度的有限圆弧距离；角度以度表示，正向跨越 360 度，整圆可用 360 度范围；相同起止角度表示单点弧。","Computes the signed distance to a stroked finite arc; angles use degrees and clockwise sweeps, with a 360-degree sweep producing a full ring and equal angles a point arc."),
        NodeOp::SdfTriangle => ("以外接半径和旋转角计算等边三角形距离，输出有符号像素距离。","Computes an equilateral triangle from circumradius and rotation, returning a signed pixel distance."),
        NodeOp::SdfPolygon => ("以外接半径、边数和旋转角计算规则多边形距离；边数限制在 3 到 64。","Computes a regular polygon from circumradius, side count and rotation; side count is limited to 3 through 64."),
        NodeOp::SdfRoundedRectangle => ("使用中心、半尺寸和圆角像素半径计算圆角矩形距离；圆角自动限制到半尺寸内。","Computes rounded-rectangle distance using center, half size and pixel corner radius; corners clamp to the half size."),
        NodeOp::SdfLine|NodeOp::SdfCapsule => ("使用同一像素坐标系的两端点计算线段/胶囊距离；Line 使用全宽，Capsule 使用半径。","Computes segment/capsule distance from endpoints in the same pixel coordinates; Line uses full width, Capsule uses radius."),
        NodeOp::SdfUnion|NodeOp::SdfIntersection|NodeOp::SdfDifference => ("组合两个相同像素坐标系的 Distance Pixels 距离场；不是 Float 或颜色混合。","Combines two Distance Pixels fields in the same pixel coordinates; not a Float or color blend."),
        NodeOp::SdfSmoothUnion => ("用像素融合宽度平滑合并两路距离场；宽度为零时回到普通并集。","Smoothly merges two distance fields using a pixel blend width; zero width returns to ordinary union."),
        NodeOp::SdfFill|NodeOp::SdfStroke => ("把 Distance Pixels 转成 0..1 覆盖率，使用片元导数抗锯齿；Stroke 的宽度是像素全宽。","Converts Distance Pixels to 0..1 coverage using fragment derivatives for antialiasing; Stroke width is full pixel width."),
        NodeOp::ColorOutput => ("唯一 RGBA Color 输出，N1 融合成一个 image fragment pass。","The unique RGBA Color output; N1 fuses the graph into one image fragment pass."),
        NodeOp::Unsupported{..} => ("规划功能未实现，N1 会拒绝编译并报告缺失的上下文或 ABI。","Planned capability is unimplemented; N1 rejects compilation and reports the missing context or ABI."),
    }
}
