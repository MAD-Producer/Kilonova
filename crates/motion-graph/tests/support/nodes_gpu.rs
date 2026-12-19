use super::*;

fn document(id: &str) -> GraphDocument {
    GraphDocument {
        format_version: INPUT_DEFAULTS_FORMAT_VERSION,
        id: id.into(),
        name: "节点 GPU 验证".into(),
        english_name: "Node GPU Validation".into(),
        working_space: WorkingSpace::Srgb,
        alpha_mode: AlphaMode::Straight,
        public_parameters: vec![],
        images: Default::default(),
        nodes: vec![],
        connections: vec![],
    }
}

fn node(id: &str, operation: NodeOp) -> Node {
    let mut node = Node::new(id, operation);
    node.input_defaults = authoring_input_defaults(&node.operation);
    node
}

fn set_float(node: &mut Node, port: &str, value: f32) {
    node.input_defaults
        .insert(port.into(), InputValue::Float(value));
}

fn set_vec2(node: &mut Node, port: &str, value: [f32; 2]) {
    node.input_defaults
        .insert(port.into(), InputValue::Vec2(value));
}

fn output_mask(graph: &mut GraphDocument, source: &str, port: &str) {
    graph.nodes.extend([
        node("fill", NodeOp::SdfFill),
        node("color", NodeOp::Color { value: [1.; 4] }),
        node("masked", NodeOp::ApplyMask),
        node("output", NodeOp::ColorOutput),
    ]);
    graph.connections.extend([
        Connection::new(source, port, "fill", "distance"),
        Connection::new("color", "value", "masked", "color"),
        Connection::new("fill", "coverage", "masked", "coverage"),
        Connection::new("masked", "color", "output", "color"),
    ]);
}

#[test]
#[cfg_attr(not(feature = "gpu-tests"), ignore = "requires an actual GPU")]
fn tile_indexed_animation_is_stable_when_seeking_and_changes_with_seed() {
    let folder = tempfile::tempdir().unwrap();
    let mut graph = document("indexed_animation");
    let mut tile = node("tile", NodeOp::Tile);
    set_vec2(&mut tile, "grid_count", [2., 2.]);
    let mut context = node("context", NodeOp::IndexContext);
    set_vec2(&mut context, "grid_count", [2., 2.]);
    let mut stagger = node("stagger", NodeOp::Stagger);
    set_float(&mut stagger, "delay", 0.025);
    let mut oscillator = node(
        "oscillator",
        NodeOp::Oscillator {
            mode: OscillatorMode::Sine,
        },
    );
    set_float(&mut oscillator, "frequency", 0.6);
    set_float(&mut oscillator, "phase", -90.);
    set_float(&mut oscillator, "amplitude", 0.5);
    set_float(&mut oscillator, "offset", 0.5);
    let mut random = node("random", NodeOp::Random);
    set_float(&mut random, "seed", 7.);
    set_float(&mut random, "minimum", 0.55);
    set_float(&mut random, "maximum", 1.);
    let mut modulo = node(
        "modulo",
        NodeOp::Math {
            operation: MathOp::Modulo,
            value_type: ValueType::Float,
        },
    );
    set_float(&mut modulo, "b", 2.);
    let mut compare = node(
        "compare",
        NodeOp::Compare {
            mode: CompareMode::Equal,
        },
    );
    let mut select = node(
        "select",
        NodeOp::Select {
            value_type: ValueType::Float,
        },
    );
    set_float(&mut select, "true_value", 1.);
    set_float(&mut select, "false_value", 0.8);
    let mut switch = node("switch", NodeOp::SwitchTime);
    set_float(&mut switch, "switch_time", 0.5);
    set_float(&mut switch, "before", 0.75);
    set_float(&mut switch, "after", 1.);
    graph.nodes.extend([
        node("position", NodeOp::Position),
        tile,
        context,
        node("time", NodeOp::Time),
        stagger,
        oscillator,
        random,
        modulo,
        compare,
        select,
        switch,
    ]);
    for id in ["range", "conditional", "timed", "radius"] {
        graph.nodes.push(node(
            id,
            NodeOp::Math {
                operation: MathOp::Multiply,
                value_type: ValueType::Float,
            },
        ));
    }
    set_float(
        graph.nodes.iter_mut().find(|n| n.id == "radius").unwrap(),
        "b",
        18.,
    );
    let mut circle = node("circle", NodeOp::SdfCircle);
    graph.nodes.push(circle.clone());
    output_mask(&mut graph, "circle", "distance");
    graph.connections.extend([
        Connection::new("position", "value", "tile", "coordinate"),
        Connection::new("tile", "cell", "context", "cell"),
        Connection::new("tile", "index", "context", "index"),
        Connection::new("tile", "count", "context", "count"),
        Connection::new("context", "index", "random", "index"),
        Connection::new("context", "index", "modulo", "a"),
        Connection::new("modulo", "value", "compare", "a"),
        Connection::new("compare", "value", "select", "condition"),
        Connection::new("time", "value", "stagger", "time"),
        Connection::new("tile", "index", "stagger", "index"),
        Connection::new("stagger", "time", "oscillator", "time"),
        Connection::new("oscillator", "value", "range", "a"),
        Connection::new("random", "value", "range", "b"),
        Connection::new("range", "value", "conditional", "a"),
        Connection::new("select", "value", "conditional", "b"),
        Connection::new("time", "value", "switch", "time"),
        Connection::new("conditional", "value", "timed", "a"),
        Connection::new("switch", "value", "timed", "b"),
        Connection::new("timed", "value", "radius", "a"),
        Connection::new("tile", "coordinate", "circle", "position"),
        Connection::new("radius", "value", "circle", "radius"),
    ]);
    set_float(&mut circle, "radius", 18.);
    *graph.nodes.iter_mut().find(|n| n.id == "circle").unwrap() = circle;

    let (project, mut renderer, target) = setup(&graph, &folder.path().join("first.msfx"));
    let first = render(&project, &mut renderer, &target, 0.);
    let middle = render(&project, &mut renderer, &target, 15.5);
    let next = render(&project, &mut renderer, &target, 16.5);
    assert_ne!(middle, next);
    assert_eq!(middle, render(&project, &mut renderer, &target, 15.5));
    let repeated = render(&project, &mut renderer, &target, 0.);
    assert_eq!(first, repeated);
    assert_ne!(first, middle);
    for (x, y) in [(16, 16), (48, 16), (16, 48), (48, 48)] {
        assert!(pixel(&middle, x, y)[3] > 240);
    }
    assert_eq!(pixel(&first, 0, 0)[3], 0);

    let mut changed = graph;
    changed.id = "indexed_animation_seed".into();
    set_float(
        changed.nodes.iter_mut().find(|n| n.id == "random").unwrap(),
        "seed",
        8.,
    );
    let (project, mut renderer, target) = setup(&changed, &folder.path().join("changed.msfx"));
    assert_ne!(middle, render(&project, &mut renderer, &target, 15.5));
}

#[test]
#[cfg_attr(not(feature = "gpu-tests"), ignore = "requires an actual GPU")]
fn index_context_is_row_major_and_normalizes_progress() {
    let folder = tempfile::tempdir().unwrap();
    let mut graph = document("index_progress");
    let mut context = node("context", NodeOp::IndexContext);
    set_vec2(&mut context, "grid_count", [2., 2.]);
    graph.nodes.extend([
        node("position", NodeOp::Position),
        context,
        node("color", NodeOp::CombineColor),
        node("one", NodeOp::Float { value: 1. }),
        node("output", NodeOp::ColorOutput),
    ]);
    graph.connections.extend([
        Connection::new("position", "value", "context", "position"),
        Connection::new("context", "progress", "color", "r"),
        Connection::new("context", "progress", "color", "g"),
        Connection::new("context", "progress", "color", "b"),
        Connection::new("one", "value", "color", "a"),
        Connection::new("color", "color", "output", "color"),
    ]);
    let (project, mut renderer, target) = setup(&graph, &folder.path().join("index.msfx"));
    let pixels = render(&project, &mut renderer, &target, 0.);
    let values = [(16, 16), (48, 16), (16, 48), (48, 48)].map(|(x, y)| pixel(&pixels, x, y));
    assert!(values.windows(2).all(|pair| pair[0][0] < pair[1][0]));
    assert!(values.iter().all(|value| {
        value[0].abs_diff(value[1]) <= 1 && value[1].abs_diff(value[2]) <= 1 && value[3] == 255
    }));
}

#[test]
#[cfg_attr(not(feature = "gpu-tests"), ignore = "requires an actual GPU")]
fn polar_repeat_index_wraps_at_the_angle_boundary_and_context_accepts_it() {
    let folder = tempfile::tempdir().unwrap();
    let mut graph = document("polar_index");
    let mut polar = node("polar", NodeOp::PolarRepeat);
    set_vec2(&mut polar, "center", [32., 32.]);
    set_float(&mut polar, "segments", 4.);
    let mut context = node("context", NodeOp::IndexContext);
    set_vec2(&mut context, "grid_count", [4., 1.]);
    graph.nodes.extend([
        node("position", NodeOp::Position),
        polar,
        context,
        node("color", NodeOp::CombineColor),
        node("one", NodeOp::Float { value: 1. }),
        node("output", NodeOp::ColorOutput),
    ]);
    graph.connections.extend([
        Connection::new("position", "value", "polar", "coordinate"),
        Connection::new("polar", "index", "context", "index"),
        Connection::new("polar", "count", "context", "count"),
        Connection::new("context", "progress", "color", "r"),
        Connection::new("context", "progress", "color", "g"),
        Connection::new("context", "progress", "color", "b"),
        Connection::new("one", "value", "color", "a"),
        Connection::new("color", "color", "output", "color"),
    ]);
    let (project, mut renderer, target) = setup(&graph, &folder.path().join("polar.msfx"));
    let pixels = render(&project, &mut renderer, &target, 0.);
    let values = [(16, 32), (32, 16), (48, 32), (32, 48)].map(|(x, y)| pixel(&pixels, x, y)[0]);
    assert!(
        values.windows(2).all(|pair| pair[0] < pair[1]),
        "{values:?}"
    );
    assert!(values[0] < 8 && values[1].abs_diff(85) <= 2);
    assert!(values[2].abs_diff(170) <= 2 && values[3] > 247);
}

#[test]
#[cfg_attr(not(feature = "gpu-tests"), ignore = "requires an actual GPU")]
fn polar_repeat_rotation_folds_coordinates_into_one_sector_and_handles_the_origin() {
    let folder = tempfile::tempdir().unwrap();
    let mut graph = document("polar_coordinate_rotation");
    let mut polar = node("polar", NodeOp::PolarRepeat);
    set_vec2(&mut polar, "center", [32.5, 32.5]);
    set_float(&mut polar, "segments", 4.);
    set_float(&mut polar, "rotation", 15.);
    let mut x = node("x", NodeOp::Math { operation: MathOp::Divide, value_type: ValueType::Float });
    let mut y = x.clone();
    y.id = "y".into();
    set_float(&mut x, "b", 64.);
    set_float(&mut y, "b", 64.);
    let mut color = node("color", NodeOp::CombineColor);
    set_float(&mut color, "b", 0.);
    graph.nodes.extend([
        node("position", NodeOp::Position),
        polar,
        node("split", NodeOp::SplitVec2),
        x,
        y,
        color,
        node("one", NodeOp::Float { value: 1. }),
        node("output", NodeOp::ColorOutput),
    ]);
    graph.connections.extend([
        Connection::new("position", "value", "polar", "coordinate"),
        Connection::new("polar", "coordinate", "split", "value"),
        Connection::new("split", "x", "x", "a"),
        Connection::new("split", "y", "y", "a"),
        Connection::new("x", "value", "color", "r"),
        Connection::new("y", "value", "color", "g"),
        Connection::new("one", "value", "color", "a"),
        Connection::new("color", "color", "output", "color"),
    ]);
    let (project, mut renderer, target) = setup(&graph, &folder.path().join("polar-coordinate.msfx"));
    let pixels = render(&project, &mut renderer, &target, 0.);
    let points = [(16, 32), (32, 16), (48, 32), (32, 48)].map(|(x, y)| pixel(&pixels, x, y));
    assert!(points.windows(2).all(|pair| pair[0][..2].iter().zip(&pair[1][..2]).all(|(a, b)| a.abs_diff(*b) <= 2)), "{points:?}");
    assert!(points.iter().all(|value| value[0].abs_diff(191) <= 4 && value[1].abs_diff(113) <= 4), "{points:?}");
    let origin = pixel(&pixels, 32, 32);
    assert!(origin[0].abs_diff(130) <= 3 && origin[1].abs_diff(130) <= 3, "{origin:?}");
}

#[test]
#[cfg_attr(not(feature = "gpu-tests"), ignore = "requires an actual GPU")]
fn animated_negative_modulo_uses_a_positive_period() {
    let folder = tempfile::tempdir().unwrap();
    let mut graph = document("negative_modulo");
    graph.nodes.extend([
        node("time", NodeOp::Time),
        node("one", NodeOp::Float { value: 1. }),
        node("four", NodeOp::Float { value: 4. }),
        node(
            "subtract",
            NodeOp::Math {
                operation: MathOp::Subtract,
                value_type: ValueType::Float,
            },
        ),
        node(
            "modulo",
            NodeOp::Math {
                operation: MathOp::Modulo,
                value_type: ValueType::Float,
            },
        ),
        node(
            "divide",
            NodeOp::Math {
                operation: MathOp::Divide,
                value_type: ValueType::Float,
            },
        ),
        node("color", NodeOp::CombineColor),
        node("output", NodeOp::ColorOutput),
    ]);
    graph.connections.extend([
        Connection::new("time", "value", "subtract", "a"),
        Connection::new("one", "value", "subtract", "b"),
        Connection::new("subtract", "value", "modulo", "a"),
        Connection::new("four", "value", "modulo", "b"),
        Connection::new("modulo", "value", "divide", "a"),
        Connection::new("four", "value", "divide", "b"),
        Connection::new("divide", "value", "color", "r"),
        Connection::new("divide", "value", "color", "g"),
        Connection::new("divide", "value", "color", "b"),
        Connection::new("one", "value", "color", "a"),
        Connection::new("color", "color", "output", "color"),
    ]);
    let (project, mut renderer, target) = setup(&graph, &folder.path().join("modulo.msfx"));
    let color = pixel(&render(&project, &mut renderer, &target, 0.), 32, 32);
    assert!(color[..3].iter().all(|value| value.abs_diff(191) <= 2));
}

fn sdf_graph(id: &str, operation: NodeOp) -> GraphDocument {
    let mut graph = document(id);
    let mut shape = node("shape", operation.clone());
    set_vec2(&mut shape, "center", [32., 32.]);
    match operation {
        NodeOp::SdfArc => {
            set_float(&mut shape, "radius", 16.);
            set_float(&mut shape, "start_angle", 0.);
            set_float(&mut shape, "end_angle", 90.);
            set_float(&mut shape, "width", 4.);
        }
        NodeOp::SdfTriangle => {
            set_float(&mut shape, "radius", 16.);
            set_float(&mut shape, "rotation", 0.);
        }
        NodeOp::SdfPolygon => {
            set_float(&mut shape, "radius", 16.);
            set_float(&mut shape, "sides", 4.);
            set_float(&mut shape, "rotation", 0.);
        }
        _ => unreachable!(),
    }
    graph
        .nodes
        .extend([node("position", NodeOp::Position), shape]);
    graph
        .connections
        .push(Connection::new("position", "value", "shape", "position"));
    output_mask(&mut graph, "shape", "distance");
    graph
}

#[test]
#[cfg_attr(not(feature = "gpu-tests"), ignore = "requires an actual GPU")]
fn arc_and_polygon_distance_fields_have_expected_inside_and_outside_regions() {
    let folder = tempfile::tempdir().unwrap();
    for (id, operation, checks) in [
        (
            "arc",
            NodeOp::SdfArc,
            vec![
                ((48, 32), true),
                ((32, 48), true),
                ((16, 32), false),
                ((48, 16), false),
            ],
        ),
        (
            "triangle",
            NodeOp::SdfTriangle,
            vec![((35, 32), true), ((44, 32), false), ((32, 32), true)],
        ),
        (
            "polygon",
            NodeOp::SdfPolygon,
            vec![((40, 32), true), ((50, 32), false), ((32, 32), true)],
        ),
    ] {
        let graph = sdf_graph(id, operation);
        let (project, mut renderer, target) =
            setup(&graph, &folder.path().join(format!("{id}.msfx")));
        let pixels = render(&project, &mut renderer, &target, 0.);
        for ((x, y), inside) in checks {
            let alpha = pixel(&pixels, x, y)[3];
            if inside {
                assert!(alpha > 240, "{id} inside ({x},{y}) alpha={alpha}");
            } else {
                assert!(alpha < 15, "{id} outside ({x},{y}) alpha={alpha}");
            }
        }
    }
}
