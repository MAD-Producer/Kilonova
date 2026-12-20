use motion_graph::*;

#[test]
fn known_coordinates_have_units_but_numeric_vectors_remain_generic() {
    for (operation, expected) in [
        (NodeOp::Position, PortSemantic::PositionPixels),
        (NodeOp::Uv, PortSemantic::Uv),
        (NodeOp::Resolution, PortSemantic::SizePixels),
        (NodeOp::Time, PortSemantic::Seconds),
        (NodeOp::FrameIndex, PortSemantic::Frame),
        (NodeOp::Vec2 { value: [32., 32.] }, PortSemantic::Vector),
        (
            NodeOp::Math {
                operation: MathOp::Add,
                value_type: ValueType::Vec2,
            },
            PortSemantic::Vector,
        ),
    ] {
        let node = Node::new("source", operation);
        let original = node_ports(&node, &[]).unwrap();
        let specs = node_port_specs(&node, &[]).unwrap();
        assert_eq!(specs.outputs["value"].semantic, expected);
        assert_eq!(specs.outputs["value"].value_type, original.outputs["value"]);
        let description = node_description(&node.operation);
        assert!(!description.0.is_empty() && !description.1.is_empty());
    }
    let circle = node_port_specs(&Node::new("circle", NodeOp::SdfCircle), &[]).unwrap();
    assert_eq!(
        circle.inputs["position"].semantic,
        PortSemantic::PositionPixels
    );
    assert_eq!(
        circle.inputs["center"].semantic,
        PortSemantic::PositionPixels
    );
    assert_eq!(circle.inputs["radius"].semantic, PortSemantic::SizePixels);
    assert_eq!(
        circle.outputs["distance"].semantic,
        PortSemantic::DistancePixels
    );
    let rectangle = node_port_specs(&Node::new("rect", NodeOp::SdfRoundedRectangle), &[]).unwrap();
    assert_eq!(
        rectangle.inputs["half_size"].semantic,
        PortSemantic::SizePixels
    );
    let stroke = node_port_specs(&Node::new("stroke", NodeOp::SdfStroke), &[]).unwrap();
    assert_eq!(stroke.inputs["width"].semantic, PortSemantic::SizePixels);
    for example in builtin_examples() {
        let graph = example.load().unwrap();
        for node in &graph.nodes {
            let specs = node_port_specs(node, &graph.public_parameters).unwrap();
            for spec in specs.inputs.values().chain(specs.outputs.values()) {
                assert!(
                    !spec.id.is_empty() && !spec.name.is_empty() && !spec.english_name.is_empty()
                );
                assert!(!spec.description.is_empty() && !spec.english_description.is_empty());
                assert!(!spec.semantic.label().0.is_empty() && !spec.semantic.label().1.is_empty());
            }
        }
    }
}

#[test]
fn repeat_and_animation_nodes_publish_distinct_port_semantics() {
    let specs = |operation| {
        let mut node = Node::new("node", operation);
        node.input_defaults = authoring_input_defaults(&node.operation);
        node_port_specs(&node, &[]).unwrap()
    };
    let tile = specs(NodeOp::Tile);
    let path = specs(NodeOp::PathRepeat);
    assert_eq!(path.inputs["start"].semantic, PortSemantic::Uv);
    assert_eq!(path.outputs["index"].semantic, PortSemantic::Index);
    let clock = specs(NodeOp::Clock);
    assert_eq!(clock.inputs["duration"].semantic, PortSemantic::Seconds);
    assert_eq!(clock.outputs["seconds"].semantic, PortSemantic::Seconds);
    assert_eq!(clock.outputs["frame"].semantic, PortSemantic::Frame);
    let coords = specs(NodeOp::ImageCoordinates);
    assert_eq!(coords.outputs["uv"].semantic, PortSemantic::Uv);
    assert_eq!(coords.outputs["position"].semantic, PortSemantic::PositionPixels);
    assert_eq!(coords.outputs["size"].semantic, PortSemantic::SizePixels);
    assert_eq!(tile.outputs["center"].semantic, PortSemantic::PositionPixels);
    assert_eq!(tile.outputs["size"].semantic, PortSemantic::SizePixels);
    assert_eq!(tile.outputs["row"].semantic, PortSemantic::Index);
    assert_eq!(tile.outputs["column"].semantic, PortSemantic::Index);
    assert_eq!(tile.inputs["coordinate"].semantic, PortSemantic::PositionPixels);
    assert_eq!(tile.inputs["grid_count"].semantic, PortSemantic::Count);
    assert_eq!(tile.outputs["cell"].semantic, PortSemantic::CellIndex);
    assert_eq!(tile.outputs["index"].semantic, PortSemantic::Index);
    assert_eq!(tile.outputs["count"].semantic, PortSemantic::Count);
    let polar = specs(NodeOp::PolarRepeat);
    assert_eq!(polar.inputs["rotation"].semantic, PortSemantic::Angle);
    assert_eq!(polar.outputs["index"].semantic, PortSemantic::Index);
    let glyph = |index_mode| specs(NodeOp::GlyphAt {
        text: "AB".into(),
        font: "IBM Plex Mono".into(),
        image: "atlas".into(),
        index_mode,
    });
    let integer_glyph = glyph(GlyphIndexMode::Integer);
    let normalized_glyph = glyph(GlyphIndexMode::Normalized);
    assert_eq!(integer_glyph.inputs["index"].semantic, PortSemantic::Index);
    assert_eq!(normalized_glyph.inputs["index"].semantic, PortSemantic::Scalar);
    assert!(normalized_glyph.inputs["index"].description.contains("0 选择第一个"));
    let random = specs(NodeOp::Random);
    assert!(ports_compatible(&random.outputs["value"], &normalized_glyph.inputs["index"]));
    let legacy: NodeOp = serde_json::from_value(serde_json::json!({
        "kind":"glyph_at","text":"AB","font":"IBM Plex Mono","image":"atlas"
    })).unwrap();
    assert!(matches!(legacy,NodeOp::GlyphAt { index_mode: GlyphIndexMode::Integer, .. }));
    let context = specs(NodeOp::IndexContext);
    assert_eq!(context.inputs["position"].semantic, PortSemantic::PositionPixels);
    assert_eq!(context.inputs["cell"].semantic, PortSemantic::CellIndex);
    assert_eq!(context.inputs["index"].semantic, PortSemantic::Index);
    assert_eq!(context.inputs["count"].semantic, PortSemantic::Count);
    assert_eq!(context.outputs["progress"].semantic, PortSemantic::Scalar);
    let stagger = specs(NodeOp::Stagger);
    assert_eq!(stagger.inputs["time"].semantic, PortSemantic::Seconds);
    assert_eq!(stagger.inputs["delay"].semantic, PortSemantic::Seconds);
    assert_eq!(stagger.outputs["time"].semantic, PortSemantic::Seconds);
    let oscillator = specs(NodeOp::Oscillator { mode: OscillatorMode::Sine });
    assert_eq!(oscillator.inputs["phase"].semantic, PortSemantic::Angle);
    let polygon = specs(NodeOp::SdfPolygon);
    assert_eq!(polygon.inputs["sides"].semantic, PortSemantic::Count);
    assert_eq!(polygon.inputs["rotation"].semantic, PortSemantic::Angle);
    assert!(polar.outputs["coordinate"].description.contains("折叠"));
    assert!(tile.outputs["index"].description.contains("行优先"));
    assert!(context.outputs["progress"].description.contains("归一化"));
    assert!(context.inputs["index"].description.contains("Polar Repeat"));
    assert!(specs(NodeOp::Random).outputs["value"]
        .description
        .contains("不随时间"));
    assert!(port_semantics_compatible(PortSemantic::Scalar, PortSemantic::Angle));
    assert!(port_semantics_compatible(PortSemantic::Angle, PortSemantic::Scalar));
    assert!(!port_semantics_compatible(PortSemantic::Seconds, PortSemantic::Angle));
}

#[test]
fn authoring_validation_and_compilation_share_known_coordinate_rejection() {
    let mut graph = demo_graph();
    graph.nodes.push(Node::new("uv", NodeOp::Uv));
    let edge = graph
        .connections
        .iter_mut()
        .find(|c| c.to == PortRef::new("circle", "position"))
        .unwrap();
    edge.from = PortRef::new("uv", "value");
    let error = check_connection(
        &graph,
        &PortRef::new("uv", "value"),
        &PortRef::new("circle", "position"),
    )
    .unwrap_err()
    .diagnostic();
    assert_eq!(error.code, ErrorCode::TypeMismatch);
    assert_eq!(error.node.as_deref(), Some("circle"));
    assert_eq!(error.port.as_deref(), Some("position"));
    assert_eq!(
        validate(&graph, &CompileOptions::default())
            .unwrap_err()
            .diagnostic(),
        error
    );
    assert_eq!(
        compile(&graph, &CompileOptions::default())
            .err()
            .unwrap()
            .diagnostic(),
        error
    );
    // Existing Vec2 literals still express coordinates chosen by their target input.
    graph.nodes.last_mut().unwrap().operation = NodeOp::Vec2 { value: [32., 32.] };
    check_connection(
        &graph,
        &PortRef::new("uv", "value"),
        &PortRef::new("circle", "position"),
    )
    .unwrap();
    validate(&graph, &CompileOptions::default()).unwrap();
    // A known UV can be explicitly converted with UV * Resolution. Math output
    // is conservatively generic, not falsely proven to be pixel coordinates.
    graph.nodes.last_mut().unwrap().operation = NodeOp::Uv;
    graph
        .nodes
        .push(Node::new("resolution", NodeOp::Resolution));
    graph.nodes.push(Node::new(
        "convert",
        NodeOp::Math {
            operation: MathOp::Multiply,
            value_type: ValueType::Vec2,
        },
    ));
    graph
        .connections
        .iter_mut()
        .find(|c| c.to == PortRef::new("circle", "position"))
        .unwrap()
        .from = PortRef::new("convert", "value");
    graph.connections.extend([
        Connection::new("uv", "value", "convert", "a"),
        Connection::new("resolution", "value", "convert", "b"),
    ]);
    compile(&graph, &CompileOptions::default()).unwrap();
    assert_eq!(
        node_port_specs(graph.nodes.last().unwrap(), &graph.public_parameters)
            .unwrap()
            .outputs["value"]
            .semantic,
        PortSemantic::Vector
    );
}

#[test]
fn sample_modes_and_direct_clock_to_pixel_length_check_shared_units() {
    let mut graph = builtin_examples()
        .iter()
        .find(|e| e.id == "image_invert")
        .unwrap()
        .load()
        .unwrap();
    graph
        .nodes
        .iter_mut()
        .find(|n| n.id == "uv")
        .unwrap()
        .operation = NodeOp::Position;
    let from = PortRef::new("uv", "value");
    let to = PortRef::new("sample", "coordinate");
    assert_eq!(
        check_connection(&graph, &from, &to)
            .unwrap_err()
            .diagnostic()
            .code,
        ErrorCode::TypeMismatch
    );
    assert!(compile(&graph, &CompileOptions::default()).is_err());
    graph
        .nodes
        .iter_mut()
        .find(|n| n.id == "sample")
        .unwrap()
        .operation = NodeOp::SampleImage {
        coordinates: SampleCoordinates::Pixels,
    };
    check_connection(&graph, &from, &to).unwrap();
    compile(&graph, &CompileOptions::default()).unwrap();
    let mut graph = demo_graph();
    graph
        .connections
        .iter_mut()
        .find(|c| c.to == PortRef::new("circle", "radius"))
        .unwrap()
        .from = PortRef::new("time", "value");
    assert_eq!(
        check_connection(
            &graph,
            &PortRef::new("time", "value"),
            &PortRef::new("circle", "radius")
        )
        .unwrap_err()
        .diagnostic()
        .code,
        ErrorCode::TypeMismatch
    );
    assert!(compile(&graph, &CompileOptions::default()).is_err());
}
