use motion_effects::{AlphaMode, WorkingSpace};
use motion_graph::*;

fn graph_for(operation: NodeOp) -> GraphDocument {
    let mut graph = GraphDocument {
        format_version: 1,
        id: "coverage".into(),
        name: "节点验收".into(),
        english_name: "Node Acceptance".into(),
        working_space: WorkingSpace::Srgb,
        alpha_mode: AlphaMode::Straight,
        nodes: vec![],
        connections: vec![],
        public_parameters: vec![],
        images: Default::default(),
    };
    for (id, ty, default, min, max) in [
        (
            "scalar",
            ValueType::Float,
            [16.0, 0.0, 0.0, 0.0],
            -100.0,
            100.0,
        ),
        (
            "vector2",
            ValueType::Vec2,
            [32.0, 32.0, 0.0, 0.0],
            -100.0,
            100.0,
        ),
        (
            "vector3",
            ValueType::Vec3,
            [0.2, 0.4, 0.6, 0.0],
            -100.0,
            100.0,
        ),
        ("color", ValueType::Color, [0.2, 0.4, 0.6, 0.5], 0.0, 1.0),
        ("boolean", ValueType::Bool, [1.0, 0.0, 0.0, 0.0], 0.0, 1.0),
    ] {
        graph.public_parameters.push(PublicParameter {
            id: id.into(),
            name: id.into(),
            english_name: id.into(),
            value_type: ty,
            default,
            min,
            max,
            step: 0.1,
            units: String::new(),
            animatable: true,
        });
        graph.nodes.push(Node::new(
            id,
            NodeOp::Parameter {
                parameter: id.into(),
            },
        ));
    }
    graph.nodes.extend([
        Node::new("pixel", NodeOp::Position),
        Node::new(
            "image",
            NodeOp::Image {
                source: ImageSource::Input,
            },
        ),
        Node::new("base_circle", NodeOp::SdfCircle),
        Node::new("one", NodeOp::Float { value: 1.0 }),
        Node::new("zero", NodeOp::Float { value: 0.0 }),
    ]);
    graph.connections.extend([
        Connection::new("pixel", "value", "base_circle", "position"),
        Connection::new("vector2", "value", "base_circle", "center"),
        Connection::new("scalar", "value", "base_circle", "radius"),
    ]);
    let node = Node::new("tested", operation);
    let ports = node_ports(&node, &graph.public_parameters).unwrap();
    for (input, ty) in &ports.inputs {
        let (source, port) = match ty {
            ValueType::Float => ("scalar", "value"),
            ValueType::Vec2 => ("vector2", "value"),
            ValueType::Vec3 => ("vector3", "value"),
            ValueType::Color => ("color", "value"),
            ValueType::Bool => ("boolean", "value"),
            ValueType::Image => ("image", "image"),
            ValueType::Shape | ValueType::Instances | ValueType::Field => unreachable!("instance chains have a dedicated fixture"),
            ValueType::DistancePixels => ("base_circle", "distance"),
        };
        graph
            .connections
            .push(Connection::new(source, port, "tested", input));
    }
    graph.nodes.push(node);
    if ports.outputs.is_empty() {
        return graph;
    }
    let (port, ty) = ports.outputs.iter().next().unwrap();
    let mut value = PortRef::new("tested", port);
    match ty {
        ValueType::Image => {
            graph.nodes.push(Node::new(
                "result",
                NodeOp::SampleImage {
                    coordinates: SampleCoordinates::Pixels,
                },
            ));
            graph.connections.extend([
                Connection {
                    from: value,
                    to: PortRef::new("result", "image"),
                },
                Connection::new("pixel", "value", "result", "coordinate"),
            ]);
            value = PortRef::new("result", "color");
        }
        ValueType::DistancePixels => {
            graph.nodes.push(Node::new("coverage", NodeOp::SdfFill));
            graph.connections.push(Connection {
                from: value,
                to: PortRef::new("coverage", "distance"),
            });
            value = PortRef::new("coverage", "coverage");
        }
        ValueType::Vec2 | ValueType::Vec3 => {
            graph.nodes.push(Node::new(
                "length",
                NodeOp::Math {
                    operation: MathOp::Length,
                    value_type: *ty,
                },
            ));
            graph.connections.push(Connection {
                from: value,
                to: PortRef::new("length", "value"),
            });
            value = PortRef::new("length", "value");
        }
        ValueType::Bool => {
            graph.nodes.push(Node::new(
                "select",
                NodeOp::Select {
                    value_type: ValueType::Color,
                },
            ));
            graph.connections.extend([
                Connection {
                    from: value,
                    to: PortRef::new("select", "condition"),
                },
                Connection::new("color", "value", "select", "true_value"),
                Connection::new("color", "value", "select", "false_value"),
            ]);
            value = PortRef::new("select", "value");
        }
        _ => {}
    }
    if !matches!(ty, ValueType::Image | ValueType::Color | ValueType::Bool) {
        graph.nodes.push(Node::new("rgba", NodeOp::CombineColor));
        graph.connections.extend([
            Connection {
                from: value,
                to: PortRef::new("rgba", "r"),
            },
            Connection::new("zero", "value", "rgba", "g"),
            Connection::new("zero", "value", "rgba", "b"),
            Connection::new("one", "value", "rgba", "a"),
        ]);
        value = PortRef::new("rgba", "color");
    }
    graph.nodes.push(Node::new("output", NodeOp::ColorOutput));
    graph.connections.push(Connection {
        from: value,
        to: PortRef::new("output", "color"),
    });
    graph
}

#[test]
fn text_units_and_instance_selector_modes() {
    let count=|unit|text::instance_count("A AB\n\n中 文",unit,"0123");
    assert_eq!(count("character"),Some(5));
    assert_eq!(count("word"),Some(4));
    assert_eq!(count("line"),Some(2));
    assert_eq!(count("invalid"),None);
    assert!(text::instance_count("A","line","").is_none());
    assert_eq!(text::instance_count(&"A".repeat(256),"character","0"),Some(256));
    assert_eq!(text::instance_count(&"A".repeat(257),"character","0"),None);
    let mut graph=graph_for(NodeOp::Time);
    graph.nodes.clear();
    graph.connections.clear();
    graph.public_parameters.clear();
    graph.format_version=2;
    for (id,op) in [
        ("selector",NodeOp::InstanceSelector {mode:"range".into()}),
        ("preview",NodeOp::InstanceFieldPreview),
        ("output",NodeOp::ColorOutput),
    ] {
        let mut node=Node::new(id,op);
        node.input_defaults=authoring_input_defaults(&node.operation);
        graph.nodes.push(node);
    }
    graph.connections.extend([
        Connection::new("selector","field","preview","field"),
        Connection::new("preview","color","output","color"),
    ]);
    for mode in ["range","odd","even","step","row","column","threshold","random"] {
        graph.nodes[0].operation=NodeOp::InstanceSelector {mode:mode.into()};
        compile(&graph,&CompileOptions::default()).unwrap();
    }
}

#[test]
fn animation_controls_compile_with_implicit_and_connected_clocks() {
    let mut graph = graph_for(NodeOp::Time);
    graph.nodes.clear();
    graph.connections.clear();
    graph.public_parameters.clear();
    graph.format_version = 2;
    for (id, op) in [
        ("clock", NodeOp::Time),
        ("timer", NodeOp::TimeControl { mode: "ping_pong".into() }),
        ("curve", NodeOp::EaseCurve),
        ("motion", NodeOp::Dynamics { mode: "spring".into() }),
        ("preview", NodeOp::InstanceFieldPreview),
        ("output", NodeOp::ColorOutput),
    ] {
        let mut n = Node::new(id, op);
        n.input_defaults = authoring_input_defaults(&n.operation);
        graph.nodes.push(n);
    }
    graph.connections.extend([
        Connection::new("timer", "progress", "curve", "progress"),
        Connection::new("curve", "value", "motion", "progress"),
        Connection::new("motion", "field", "preview", "field"),
        Connection::new("preview", "color", "output", "color"),
    ]);
    let mut graph = GraphDocument::from_json(&graph.to_json().unwrap()).unwrap();
    compile(&graph, &CompileOptions::default()).unwrap();
    graph.connections.push(Connection::new("clock","value","timer","time"));
    compile(&graph, &CompileOptions::default()).unwrap();
    graph.nodes[3].operation = NodeOp::Dynamics { mode: "unknown".into() };
    assert!(compile(&graph, &CompileOptions::default()).is_err());
}

#[test]
fn field_preview_supports_mixed_sources_and_rejects_invalid_modes() {
    let mut graph = graph_for(NodeOp::Time);
    graph.nodes.clear();
    graph.connections.clear();
    graph.public_parameters.clear();
    graph.format_version = 2;
    for (id, op) in [
        ("noise", NodeOp::InstanceNoise),
        ("linear", NodeOp::InstanceLinear),
        ("mix", NodeOp::InstanceFieldMix { mode: "multiply".into() }),
        ("curve", NodeOp::InstanceRemap { mode: "smooth".into() }),
        ("preview", NodeOp::InstanceFieldPreview),
        ("output", NodeOp::ColorOutput),
    ] {
        let mut node = Node::new(id, op);
        node.input_defaults = authoring_input_defaults(&node.operation);
        graph.nodes.push(node);
    }
    graph.connections.extend([
        Connection::new("noise", "field", "mix", "a"),
        Connection::new("linear", "field", "mix", "b"),
        Connection::new("mix", "field", "curve", "field"),
        Connection::new("curve", "field", "preview", "field"),
        Connection::new("preview", "color", "output", "color"),
    ]);
    let mut graph = GraphDocument::from_json(&graph.to_json().unwrap()).unwrap();
    compile(&graph, &CompileOptions::default()).unwrap();
    graph.nodes[2].operation = NodeOp::InstanceFieldMix { mode: "unknown".into() };
    assert!(compile(&graph, &CompileOptions::default()).is_err());
}

#[test]
fn spline_resources_survive_serialization_and_reject_bad_paths() {
    let mut graph = graph_for(NodeOp::Time);
    graph.nodes.clear();
    graph.connections.clear();
    graph.public_parameters.clear();
    graph.format_version = 2;
    for (id, op) in [
        ("shape", NodeOp::InstanceShape),
        ("path", NodeOp::InstanceSpline {
            knots: vec![[[0.1, 0.2]; 3], [[0.2, 0.3]; 3], [[0.9, 0.7]; 3]],
            closed: true, uniform: true, aspect: 1.5,
        }),
        ("render", NodeOp::InstanceRender),
        ("output", NodeOp::ColorOutput),
    ] {
        let mut n = Node::new(id, op);
        n.input_defaults = authoring_input_defaults(&n.operation);
        graph.nodes.push(n);
    }
    graph.connections.extend([
        Connection::new("shape","shape","path","shape"),
        Connection::new("path","instances","render","instances"),
        Connection::new("render","color","output","color"),
    ]);
    let mut graph = GraphDocument::from_json(&graph.to_json().unwrap()).unwrap();
    let compiled = compile(&graph, &CompileOptions::default()).unwrap();
    assert_eq!(compiled.report.package_resource_textures, 1);
    if let NodeOp::InstanceSpline { knots, .. } = &mut graph.nodes[1].operation {
        knots.truncate(1);
    }
    assert!(compile(&graph, &CompileOptions::default()).is_err());
}

#[test]
fn read_and_connect_the_same_morphed_instances(){
    let mut graph=graph_for(NodeOp::Time);
    graph.format_version=2;
    graph.nodes.clear();
    graph.public_parameters.clear();
    graph.connections.clear();
    for (id,op) in [
        ("dot",NodeOp::InstanceShape),("ring",NodeOp::InstanceRing),
        ("grid",NodeOp::InstanceGrid),("morph",NodeOp::InstanceMorph),
        ("ctx",NodeOp::InstanceContext),("read",NodeOp::InstanceRead),
        ("lines",NodeOp::InstanceConnect),("render",NodeOp::InstanceRender),
        ("mix",NodeOp::Blend{mode:ColorBlendMode::Normal}),("out",NodeOp::ColorOutput)
    ]{
        let mut node=Node::new(id,op);
        node.input_defaults=authoring_input_defaults(&node.operation);
        graph.nodes.push(node);
    }
    graph.connections.extend([
        Connection::new("dot","shape","ring","shape"),
        Connection::new("dot","shape","grid","shape"),
        Connection::new("ring","instances","morph","instances"),
        Connection::new("grid","instances","morph","target"),
        Connection::new("ctx","random","morph","progress"),
        Connection::new("morph","instances","read","instances"),
        Connection::new("morph","instances","lines","instances"),
        Connection::new("lines","instances","render","instances"),
        Connection::new("render","color","mix","backdrop"),
        Connection::new("read","color","mix","source"),
        Connection::new("mix","color","out","color"),
    ]);
    let mut graph=GraphDocument::from_json(&graph.to_json().unwrap()).unwrap();
    compile(&graph,&CompileOptions::default()).unwrap();
    let mut contact=Node::new("contact",NodeOp::InstanceCollision);
    contact.input_defaults=authoring_input_defaults(&contact.operation);
    graph.nodes.push(contact);
    for edge in &mut graph.connections {
        if edge.from.node=="morph" {edge.from.node="contact".into();}
    }
    graph.connections.push(Connection::new("morph","instances","contact","instances"));
    let applied=compile(&graph,&CompileOptions::default()).unwrap();
    let program=motion_effects::shader::compile(&applied.source,"graph_fx").unwrap().instance_program().unwrap();
    assert!(program.contains("workgroupBarrier()"));
    assert_eq!(applied.source.matches("fn ng_contact_base(").count(),1);
    let mut bounded=graph.clone();
    let node=bounded.nodes.last_mut().unwrap();
    node.operation=NodeOp::InstanceBounds;
    node.input_defaults=authoring_input_defaults(&node.operation);
    let bounded=GraphDocument::from_json(&bounded.to_json().unwrap()).unwrap();
    let source=compile(&bounded,&CompileOptions::default()).unwrap().source;
    let shader=motion_effects::shader::compile(&source,"graph_fx").unwrap();
    let program=shader.instance_program().unwrap();
    assert!(program.contains("ng_boxes[slot]=ng_box(ng_contact_base(slot))"));
    assert!(program.contains("workgroupBarrier()"));
    let mut replay = Node::new("memory", NodeOp::InstanceHistory { mode:"inertia".into() });
    replay.input_defaults=authoring_input_defaults(&replay.operation);
    graph.nodes.push(replay);
    graph.connections.last_mut().unwrap().from.node="memory".into();
    graph.connections.push(Connection::new("morph","instances","memory","instances"));
    for mode in ["spring","inertia","trail","invalid"] {
        graph.nodes.last_mut().unwrap().operation=NodeOp::InstanceHistory {mode:mode.into()};
        let result=compile(&graph,&CompileOptions::default());
        if matches!(mode,"trail"|"invalid") {
            assert!(result.is_err());
        } else {
            let applied=result.unwrap();
            let shader=motion_effects::shader::compile(&applied.source,"graph_fx").unwrap();
            assert!(shader.instance_program().is_some());
        }
    }
    graph.nodes.last_mut().unwrap().operation=NodeOp::InstanceHistory {mode:"trail".into()};
    graph.nodes.retain(|n|n.id!="contact");
    graph.connections.retain(|c|c.to.node!="contact");
    for edge in &mut graph.connections {
        if edge.from.node=="contact" {edge.from.node="memory".into();}
    }
    let replay=compile(&graph,&CompileOptions::default()).unwrap();
    let shader=motion_effects::shader::compile(&replay.source,"graph_fx").unwrap();
    assert!(shader.instance_program().unwrap().contains("array<ng_instance,2048>"));
    graph.connections.push(Connection::new("ctx","random","read","index"));
    assert!(compile(&graph,&CompileOptions::default()).is_err());
}

#[test]
fn distribute_on_shared_path_without_recursive_context() {
    let mut graph=graph_for(NodeOp::Time);
    graph.format_version=2;
    graph.nodes.clear();
    graph.public_parameters.clear();
    graph.connections.clear();
    for (id,op) in [
        ("path",NodeOp::PathShape{knots:vec![[[0.0,0.5];3],[[1.0,0.5];3]],closed:false,uniform:true,aspect:1.0,cap:"round".into(),join:"round".into()}),
        ("bend",NodeOp::PathDeform{mode:"wave".into()}),
        ("marker",NodeOp::InstanceShape),("copies",NodeOp::InstanceAlongPath),
        ("ctx",NodeOp::InstanceContext),("render",NodeOp::InstanceRender),("out",NodeOp::ColorOutput),
    ] {
        let mut node=Node::new(id,op);
        node.input_defaults=authoring_input_defaults(&node.operation);
        graph.nodes.push(node);
    }
    graph.connections.extend([
        Connection::new("path","shape","bend","path"),
        Connection::new("bend","shape","copies","path"),
        Connection::new("marker","shape","copies","shape"),
        Connection::new("copies","instances","render","instances"),
        Connection::new("render","color","out","color"),
    ]);
    let run=|g:&GraphDocument|compile(g,&CompileOptions::default());
    assert_eq!(run(&graph).unwrap().report.package_resource_textures,1);
    graph=GraphDocument::from_json(&graph.to_json().unwrap()).unwrap();
    graph.connections[1]=Connection::new("marker","shape","copies","path");
    assert!(run(&graph).is_err());
    graph.connections[1]=Connection::new("path","shape","copies","path");
    assert!(run(&graph).is_ok());
    graph.connections.push(Connection::new("ctx","index","copies","speed"));
    assert!(run(&graph).is_err());
}

#[test]
fn sample_deformed_path_and_select_shapes() {
    let mut graph=graph_for(NodeOp::Time);
    graph.format_version=2;
    graph.nodes.clear();
    graph.public_parameters.clear();
    graph.connections.clear();
    for (id,op) in [
        ("line",NodeOp::PathShape{knots:vec![[[0.0,0.5];3],[[1.0,0.5];3]],closed:false,uniform:true,aspect:1.0,cap:"round".into(),join:"round".into()}),
        ("warp",NodeOp::PathDeform{mode:"noise".into()}),
        ("sample",NodeOp::PathSample),("marker",NodeOp::InstanceShape),
        ("move",NodeOp::ShapeTransform),("list",NodeOp::ShapeList{count:"2".into()}),
        ("ctx",NodeOp::InstanceContext),("grid",NodeOp::InstanceGrid),
        ("render",NodeOp::InstanceRender),("out",NodeOp::ColorOutput)
    ] {
        let mut node=Node::new(id,op);
        node.input_defaults=authoring_input_defaults(&node.operation);
        graph.nodes.push(node);
    }
    graph.connections.extend([
        Connection::new("line","shape","warp","path"),
        Connection::new("ctx","index","warp","phase"),
        Connection::new("warp","shape","sample","path"),
        Connection::new("sample","position","move","shift"),
        Connection::new("sample","angle","move","rotation"),
        Connection::new("marker","shape","move","source"),
        Connection::new("move","shape","list","a"),
        Connection::new("warp","shape","list","b"),
        Connection::new("ctx","index","list","index"),
        Connection::new("list","shape","grid","shape"),
        Connection::new("grid","instances","render","instances"),
        Connection::new("render","color","out","color"),
    ]);
    let run=|g:&GraphDocument|compile(g,&CompileOptions::default());
    assert_eq!(run(&graph).unwrap().report.package_resource_textures,1);
    let mut live=graph.clone();
    live.nodes[0].operation=NodeOp::PathInput {slot:"a".into()};
    live.nodes[0].input_defaults=authoring_input_defaults(&live.nodes[0].operation);
    live.connections[0]=Connection::new("line","path","warp","path");
    assert_eq!(run(&live).unwrap().report.package_resource_textures,1);
    live.nodes.truncate(1);
    for (id,op) in [("paint",NodeOp::PathCoverage{mode:"stroke".into()}),("rgba",NodeOp::CombineColor),("out",NodeOp::ColorOutput)] {
        let mut node=Node::new(id,op);
        node.input_defaults=authoring_input_defaults(&node.operation);
        live.nodes.push(node);
    }
    live.connections=vec![
        Connection::new("line","path","paint","path"),
        Connection::new("paint","coverage","rgba","a"),
        Connection::new("rgba","color","out","color"),
    ];
    assert_eq!(run(&live).unwrap().report.package_resource_textures,1);
    graph.connections[2]=Connection::new("marker","shape","sample","path");
    assert!(run(&graph).is_err());
    graph.connections[2]=Connection::new("line","shape","sample","path");
    assert!(run(&graph).is_ok());
    graph.nodes[5].operation=NodeOp::ShapeList{count:"9".into()};
    assert!(run(&graph).is_err());
}

#[test]
fn path_shapes_share_storage_and_validate_styles() {
    let mut graph = graph_for(NodeOp::Time);
    graph.format_version = 2;
    graph.nodes.clear();
    graph.public_parameters.clear();
    graph.connections.clear();
    let curve = NodeOp::PathShape {
        knots: vec![[[0.1,0.5];3], [[0.5,0.1];3], [[0.9,0.8];3]],
        closed: true, uniform: true, aspect: 1.0, cap: "square".into(), join: "bevel".into(),
    };
    for (id,op) in [
        ("first",curve.clone()),("second",curve),("ctx",NodeOp::InstanceContext),
        ("pair",NodeOp::ShapeMerge),("grid",NodeOp::InstanceGrid),
        ("render",NodeOp::InstanceRender),("out",NodeOp::ColorOutput),
    ] {
        let mut node=Node::new(id,op);
        node.input_defaults=authoring_input_defaults(&node.operation);
        graph.nodes.push(node);
    }
    graph.connections.extend([
        Connection::new("ctx","index","first","offset"),
        Connection::new("first","shape","pair","a"),
        Connection::new("second","shape","pair","b"),
        Connection::new("pair","shape","grid","shape"),
        Connection::new("grid","instances","render","instances"),
        Connection::new("render","color","out","color"),
    ]);
    let mut graph=GraphDocument::from_json(&graph.to_json().unwrap()).unwrap();
    let compiled=compile(&graph,&CompileOptions::default()).unwrap();
    assert_eq!(compiled.report.package_resource_textures,1);
    if let NodeOp::PathShape {cap,..}=&mut graph.nodes[0].operation {
        *cap="unknown".into();
    }
    assert!(compile(&graph,&CompileOptions::default()).is_err());
}

#[test]
fn composite_shapes_scope_materials_and_bound_expansion() {
    let mut graph = graph_for(NodeOp::Time);
    graph.format_version = 2;
    graph.nodes.clear();
    graph.public_parameters.clear();
    graph.connections.clear();
    for (id, op) in [
        ("input", NodeOp::Image { source: ImageSource::Input }),
        ("local", NodeOp::InstanceLocal),
        ("sample", NodeOp::SampleImage { coordinates: SampleCoordinates::Uv }),
        ("shape", NodeOp::InstanceSurface),
        ("shift", NodeOp::ShapeTransform),
        ("pair", NodeOp::ShapeMerge),
        ("context", NodeOp::InstanceContext),
        ("choose", NodeOp::ShapeSelect),
        ("grid", NodeOp::InstanceGrid),
        ("render", NodeOp::InstanceRender),
        ("out", NodeOp::ColorOutput),
    ] {
        let mut node = Node::new(id, op);
        node.input_defaults = authoring_input_defaults(&node.operation);
        graph.nodes.push(node);
    }
    graph.connections.extend([
        Connection::new("input","image","sample","image"),
        Connection::new("local","uv","sample","coordinate"),
        Connection::new("sample","color","shape","color"),
        Connection::new("shape","shape","shift","source"),
        Connection::new("shift","shape","pair","a"),
        Connection::new("shape","shape","pair","b"),
        Connection::new("pair","shape","choose","a"),
        Connection::new("shift","shape","choose","b"),
        Connection::new("context","index","choose","index"),
        Connection::new("choose","shape","grid","shape"),
        Connection::new("grid","instances","render","instances"),
        Connection::new("render","color","out","color"),
    ]);
    let mut graph = GraphDocument::from_json(&graph.to_json().unwrap()).unwrap();
    compile(&graph, &CompileOptions::default()).unwrap();
    graph.connections.push(Connection::new("local","position","shift","shift"));
    assert!(compile(&graph, &CompileOptions::default()).is_err());
    graph.connections.pop();
    let mut prior="shape".to_owned();
    for i in 0..12 {
        let name=format!("pair_{i}");
        graph.nodes.push(Node::new(&name,NodeOp::ShapeMerge));
        for port in ["a","b"] {
            graph.connections.push(Connection::new(&prior,"shape",&name,port));
        }
        prior=name;
    }
    graph.connections[3].from.node=prior;
    assert!(compile(&graph, &CompileOptions::default()).is_err());
}

#[test]
fn local_surface_and_image_render_on_paths() {
    let mut graph = graph_for(NodeOp::Time);
    graph.format_version = 2;
    graph.nodes.clear();
    graph.public_parameters.clear();
    graph.connections.clear();
    for (id, op) in [
        ("source", NodeOp::Image { source: ImageSource::Input }),
        ("local", NodeOp::InstanceLocal),
        ("sample", NodeOp::SampleImage { coordinates: SampleCoordinates::Uv }),
        ("shape", NodeOp::InstanceSurface),
        ("path", NodeOp::InstancePath),
        ("render", NodeOp::InstanceRender),
        ("out", NodeOp::ColorOutput),
    ] {
        let mut node = Node::new(id, op);
        node.input_defaults = authoring_input_defaults(&node.operation);
        graph.nodes.push(node);
    }
    graph.connections.extend([
        Connection::new("shape", "shape", "path", "shape"),
        Connection::new("path", "instances", "render", "instances"),
        Connection::new("render", "color", "out", "color"),
        Connection::new("source", "image", "sample", "image"),
        Connection::new("local", "uv", "sample", "coordinate"),
        Connection::new("sample", "color", "shape", "color"),
    ]);
    let mut graph = GraphDocument::from_json(&graph.to_json().unwrap()).unwrap();
    compile(&graph, &CompileOptions::default()).unwrap();
    graph.connections.truncate(3);
    graph.connections.push(Connection::new("source", "image", "shape", "image"));
    graph.nodes[3].operation = NodeOp::InstanceImage;
    graph.nodes.retain(|n| n.id != "sample" && n.id != "local");
    compile(&graph, &CompileOptions::default()).unwrap();
}

#[test]
fn instance_fields_compile_in_the_renderers_scope() {
    for distribution in [NodeOp::InstanceGrid, NodeOp::InstanceRing] {
        let mut graph = graph_for(NodeOp::Time);
        graph.format_version = 2;
        graph.nodes.clear();
        graph.public_parameters.clear();
        graph.connections.clear();
        for (id, op) in [
            ("shape", NodeOp::InstanceShape),
            ("layout", distribution),
            ("wave", NodeOp::InstanceWave),
            ("context", NodeOp::InstanceContext),
            ("transform", NodeOp::InstanceTransform),
            ("render", NodeOp::InstanceRender),
            ("output", NodeOp::ColorOutput),
        ] {
            let mut node = Node::new(id, op);
            node.input_defaults = authoring_input_defaults(&node.operation);
            graph.nodes.push(node);
        }
        graph.connections.extend([
            Connection::new("shape", "shape", "layout", "shape"),
            Connection::new("layout", "instances", "transform", "instances"),
            Connection::new("context", "random", "wave", "delay"),
            Connection::new("wave", "field", "transform", "field"),
            Connection::new("transform", "instances", "render", "instances"),
            Connection::new("render", "color", "output", "color"),
        ]);
        let mut graph = GraphDocument::from_json(&graph.to_json().unwrap()).unwrap();
        for alpha in [AlphaMode::Straight, AlphaMode::Premultiplied] {
            graph.alpha_mode = alpha;
            let prepared = compile(&graph, &CompileOptions::default()).unwrap();
            let shader = motion_effects::shader::compile(&prepared.source, "graph_fx").unwrap();
            assert!(shader.instance_program().is_some());
            let hint = shader.instance_workload().unwrap();
            assert_eq!(hint.weight, 2);
            assert_eq!(hint.instances(&[]), Some(if hint.grid { 18 } else { 12 }));
            let mut limits = CompileOptions::default();
            limits.max_shader_bytes = prepared.source.len() - 1;
            let portable = compile(&graph, &limits).unwrap();
            assert!(!portable.source.contains("ng_instance_fetch"));
        }
        let mut legacy=graph.clone();
        let old=legacy.nodes.iter_mut().find(|n|n.id=="transform").unwrap();
        old.input_defaults.remove("opacity");
        old.input_defaults.remove("replace_color");
        compile(&legacy,&CompileOptions::default()).unwrap();
        graph.connections.push(Connection::new("context","random","transform","opacity"));
        graph.nodes.push(Node::new("second", NodeOp::InstanceRender));
        let mut mix = Node::new("mix", NodeOp::Blend {mode: ColorBlendMode::Normal});
        mix.input_defaults = authoring_input_defaults(&mix.operation);
        graph.nodes.push(mix);
        graph.nodes.push(Node::new("amount", NodeOp::InstanceField));
        let mut radial = Node::new("radial", NodeOp::InstanceRadial);
        radial.input_defaults = authoring_input_defaults(&radial.operation);
        graph.nodes.push(radial);
        let mut other = Node::new("other", NodeOp::InstanceTransform);
        other.input_defaults = authoring_input_defaults(&other.operation);
        graph.nodes.push(other);
        graph.connections[5].from.node = "mix".into();
        graph.connections.extend([
            Connection::new("transform","instances","other","instances"),
            Connection::new("radial","weight","amount","value"),
            Connection::new("amount","field","other","field"),
            Connection::new("other","instances","second","instances"),
            Connection::new("second","color","mix","source"),
            Connection::new("render","color","mix","backdrop"),
        ]);
        compile(&graph, &CompileOptions::default()).unwrap();
        graph.connections.push(Connection::new("context","random","mix","factor"));
        assert!(compile(&graph, &CompileOptions::default()).is_err());
        graph.connections.pop();
        graph.connections[3].from.port = "weight".into();
        assert!(compile(&graph, &CompileOptions::default()).is_err());
    }
}

#[test]
fn uv_warps_do_not_add_texture_reads() {
    for mode in ["vector","map","turbulence","twirl","lens"] {
        let fresh=graph_for(NodeOp::UvWarp{mode:mode.into()});
        let result=compile(&fresh,&CompileOptions::default()).unwrap();
        assert_eq!(result.report.graph_sample_sites,0,"{mode}");
        compile_editable(&fresh,&CompileOptions::default()).unwrap();
    }
    let invalid=Node::new("bad",NodeOp::UvWarp{mode:"unknown".into()});
    assert!(node_ports(&invalid,&[]).is_err());
}

#[test]
fn filter_modes_compile_and_respect_budgets() {
    for (op,taps) in [
        (NodeOp::Blur{mode:"gaussian".into()},169),
        (NodeOp::Blur{mode:"directional".into()},33),
        (NodeOp::Blur{mode:"radial".into()},33),
        (NodeOp::Convolution{mode:"sharpen".into()},5),
        (NodeOp::Convolution{mode:"sobel".into()},9),
        (NodeOp::Convolution{mode:"custom".into()},9),
        (NodeOp::Morphology{mode:"dilate".into()},225),
        (NodeOp::Morphology{mode:"erode".into()},225),
    ] {
        let graph=graph_for(op);
        let mut options=CompileOptions::default();
        let result=compile(&graph,&options).unwrap();
        assert_eq!(result.report.graph_sample_sites,taps);
        options.max_samples_per_fragment=taps;
        assert!(compile(&graph,&options).is_err());
    }
    for factor in ["2","4"] {
        let graph=graph_for(NodeOp::Downsample{factor:factor.into()});
        let result=compile(&graph,&CompileOptions::default()).unwrap();
        assert_eq!(motion_graph::image_pass_divisor(result.source.as_bytes()).to_string(),factor);
    }
}

#[test]
fn branch_routes_survive_package_and_entry_remapping() {
    use motion_effects::execution_template::TemplateValue::{Input,Node as Prior};
    let mut doc=graph_for(NodeOp::ImagePass);
    doc.connections.retain(|c|c.to.node!="output");
    for (cache,sample) in [("left","a"),("right","b")] {
        doc.nodes.push(Node::new(cache,NodeOp::ImagePass));
        doc.nodes.push(Node::new(sample,NodeOp::SampleImage{coordinates:SampleCoordinates::Pixels}));
        doc.connections.extend([
            Connection::new("result","color",cache,"color"),
            Connection::new(cache,"image",sample,"image"),
            Connection::new("pixel","value",sample,"coordinate"),
        ]);
    }
    doc.nodes.push(Node::new("join",NodeOp::ColorMath{operation:ColorOp::Mix}));
    doc.connections.extend([
        Connection::new("a","color","join","a"),
        Connection::new("b","color","join","b"),
        Connection::new("one","value","join","factor"),
        Connection::new("join","color","output","color"),
    ]);
    let compiled=compile(&doc,&CompileOptions::default()).unwrap();
    let graph=compiled.map_image_passes("graph_fx",|_,s|s.to_string()).unwrap();
    let package=motion_effects::EffectPackage::from_bytes(graph.package_bytes(&graph.manifest).unwrap()).unwrap();
    let template=package.manifest.effects[0].execution.as_ref().unwrap();
    assert_eq!(template.nodes.iter().map(|n|(n.input,n.source)).collect::<Vec<_>>(),vec![
        (Input,Input),(Prior{id:0},Input),(Prior{id:0},Input),(Prior{id:1},Prior{id:2}),
    ]);
}

#[test]
fn image_stages_roundtrip_and_enforce_sampling_limits() {
    let opts=CompileOptions::default();
    for (op,n) in [
        (NodeOp::ImagePass,2),
        (NodeOp::ImageFeedback{count:"8".into(),interval:"2".into(),mode:"over".into()},8),
    ] {
        let original=graph_for(op);
        let doc=GraphDocument::from_json(&original.to_json().unwrap()).unwrap();
        let built=compile(&doc,&opts).unwrap();
        assert_eq!(built.report.passes,n);
        let bytes=built.package_bytes(&built.manifest).unwrap();
        let package=motion_effects::EffectPackage::from_bytes(bytes.clone()).unwrap();
        assert_eq!(package.shaders.len(),n);
        let editable=compile_editable(&doc,&opts).unwrap();
        assert_eq!(editable.package_bytes(&editable.manifest).unwrap(),bytes);
    }
    for (count,interval,mode) in [("1","1","max"),("9","1","max"),("3","0","max"),("2","1","bad")] {
        let node=Node::new("bad",NodeOp::ImageFeedback{count:count.into(),interval:interval.into(),mode:mode.into()});
        assert!(node_ports(&node,&[]).is_err());
    }
}

#[test]
fn every_n1_node_and_dynamic_math_variant_compiles_to_validated_wgsl_and_gles300() {
    let mut operations = vec![
        NodeOp::Time,
        NodeOp::FrameIndex,
        NodeOp::Clock,
        NodeOp::ImageCoordinates,
        NodeOp::Resolution,
        NodeOp::Position,
        NodeOp::Uv,
        NodeOp::Image {
            source: ImageSource::Input,
        },
        NodeOp::Image {
            source: ImageSource::Source,
        },
        NodeOp::SampleImage {
            coordinates: SampleCoordinates::Pixels,
        },
        NodeOp::SampleImage {
            coordinates: SampleCoordinates::Uv,
        },
        NodeOp::Float { value: 0.5 },
        NodeOp::Vec2 { value: [0.5, 0.5] },
        NodeOp::Vec3 {
            value: [0.5, 0.5, 0.5],
        },
        NodeOp::Color {
            value: [0.1, 0.2, 0.3, 0.4],
        },
        NodeOp::Bool { value: true },
        NodeOp::Parameter {
            parameter: "scalar".into(),
        },
        NodeOp::Splat {
            value_type: ValueType::Vec2,
        },
        NodeOp::Splat {
            value_type: ValueType::Vec3,
        },
        NodeOp::CombineVec2,
        NodeOp::CombineVec3,
        NodeOp::CombineColor,
        NodeOp::SplitColor,
        NodeOp::ApplyMask,
        NodeOp::Select {
            value_type: ValueType::Float,
        },
        NodeOp::Select {
            value_type: ValueType::Bool,
        },
        NodeOp::SdfCircle,
        NodeOp::SdfRoundedRectangle,
        NodeOp::SdfLine,
        NodeOp::SdfCapsule,
        NodeOp::SdfUnion,
        NodeOp::SdfIntersection,
        NodeOp::SdfDifference,
        NodeOp::SdfSmoothUnion,
        NodeOp::SdfFill,
        NodeOp::SdfStroke,
    ];
    for op in [
        ColorOp::Invert,
        ColorOp::Mix,
        ColorOp::Multiply,
        ColorOp::Screen,
        ColorOp::SrgbEncode,
        ColorOp::SrgbDecode,
    ] {
        operations.push(NodeOp::ColorMath { operation: op });
    }
    for ty in [ValueType::Float, ValueType::Vec2, ValueType::Vec3] {
        for op in [
            MathOp::Add,
            MathOp::Subtract,
            MathOp::Multiply,
            MathOp::Divide,
            MathOp::Min,
            MathOp::Max,
            MathOp::Abs,
            MathOp::Sin,
            MathOp::Cos,
            MathOp::Sqrt,
            MathOp::Floor,
            MathOp::Fract,
            MathOp::Clamp,
            MathOp::Lerp,
            MathOp::Smoothstep,
            MathOp::Dot,
            MathOp::Length,
            MathOp::Normalize,
            MathOp::Modulo,
        ] {
            if ty != ValueType::Float
                || !matches!(op, MathOp::Dot | MathOp::Length | MathOp::Normalize)
            {
                operations.push(NodeOp::Math {
                    operation: op,
                    value_type: ty,
                });
            }
        }
    }
    operations.extend([
        NodeOp::Mirror,
        NodeOp::PolarRepeat,
        NodeOp::Tile,
        NodeOp::PathRepeat,
        NodeOp::IndexContext,
        NodeOp::Stagger,
        NodeOp::Random,
        NodeOp::Oscillator { mode: OscillatorMode::Sine },
        NodeOp::Oscillator { mode: OscillatorMode::Triangle },
        NodeOp::Oscillator { mode: OscillatorMode::Saw },
        NodeOp::Oscillator { mode: OscillatorMode::Square },
        NodeOp::Falloff { mode: FalloffMode::Linear },
        NodeOp::Falloff { mode: FalloffMode::Smooth },
        NodeOp::Falloff { mode: FalloffMode::Step },
        NodeOp::Compare { mode: CompareMode::Equal },
        NodeOp::Compare { mode: CompareMode::NotEqual },
        NodeOp::Compare { mode: CompareMode::Less },
        NodeOp::Compare { mode: CompareMode::LessEqual },
        NodeOp::Compare { mode: CompareMode::Greater },
        NodeOp::Compare { mode: CompareMode::GreaterEqual },
        NodeOp::SwitchTime,
        NodeOp::Transform2D,
        NodeOp::Transform3D,
        NodeOp::Project3D,
        NodeOp::Atan2,
        NodeOp::SplitVec2,
        NodeOp::SplitVec3,
        NodeOp::ColorRamp { mode: FalloffMode::Linear },
        NodeOp::ColorRamp { mode: FalloffMode::Smooth },
        NodeOp::ColorRamp { mode: FalloffMode::Step },
        NodeOp::SdfGlow,
        NodeOp::SdfArc,
        NodeOp::SdfTriangle,
        NodeOp::SdfPolygon,
    ]);
    for operation in operations {
        let description = format!("{operation:?}");
        let graph = graph_for(operation);
        let graph = GraphDocument::from_json(&graph.to_json().unwrap()).unwrap();
        let compiled = compile(&graph, &CompileOptions::default())
            .unwrap_or_else(|e| panic!("{description}: {e}"));
        assert!(compiled.shader.glsl.fragment.contains("#version 300 es"));
        assert_eq!(compiled.report.loop_work, compiled.shader.loop_work);
        assert_eq!(
            compiled.report.total_sample_sites,
            compiled.report.graph_sample_sites + 1
        );
    }
    let mut premult = graph_for(NodeOp::ColorMath {
        operation: ColorOp::Invert,
    });
    premult.alpha_mode = AlphaMode::Premultiplied;
    compile(&premult, &CompileOptions::default()).unwrap();
}

#[test]
fn arc_and_modulo_share_one_scalar_modulo_helper() {
    let arc = compile(&graph_for(NodeOp::SdfArc), &CompileOptions::default()).unwrap();
    let modulo = compile(
        &graph_for(NodeOp::Math {
            operation: MathOp::Modulo,
            value_type: ValueType::Float,
        }),
        &CompileOptions::default(),
    )
    .unwrap();
    for source in [&arc.source, &modulo.source] {
        assert_eq!(
            source
                .lines()
                .filter(|line| line.starts_with("fn ng_mod1("))
                .count(),
            1
        );
    }
}

#[test]
fn common_sampling_is_emitted_once_and_loop_work_does_not_stand_in_for_samples() {
    let mut graph = graph_for(NodeOp::SampleImage {
        coordinates: SampleCoordinates::Pixels,
    });
    graph.nodes.push(Node::new(
        "same_sample",
        NodeOp::SampleImage {
            coordinates: SampleCoordinates::Pixels,
        },
    ));
    graph.connections.extend([
        Connection::new("image", "image", "same_sample", "image"),
        Connection::new("vector2", "value", "same_sample", "coordinate"),
    ]);
    graph.nodes.push(Node::new(
        "mix",
        NodeOp::ColorMath {
            operation: ColorOp::Mix,
        },
    ));
    graph.connections.retain(|e| e.to.node != "output");
    graph.connections.extend([
        Connection::new("tested", "color", "mix", "a"),
        Connection::new("same_sample", "color", "mix", "b"),
        Connection::new("one", "value", "mix", "factor"),
        Connection::new("mix", "color", "output", "color"),
    ]);
    let compiled = compile(&graph, &CompileOptions::default()).unwrap();
    assert_eq!(compiled.report.graph_sample_sites, 1);
    assert_eq!(compiled.report.total_sample_sites, 2);
    assert_eq!(compiled.report.loop_work, 1);
    assert!(compiled.report.common_values_reused > 0);
    let mut options = CompileOptions::default();
    options.max_samples_per_fragment = 1;
    assert_eq!(
        compile(&graph, &options).err().unwrap().diagnostic().code,
        ErrorCode::Budget
    );
}

#[test]
fn constant_folding_retains_declared_safe_math_semantics() {
    let mut graph = graph_for(NodeOp::Math {
        operation: MathOp::Divide,
        value_type: ValueType::Float,
    });
    graph
        .nodes
        .iter_mut()
        .find(|n| n.id == "scalar")
        .unwrap()
        .operation = NodeOp::Float { value: 0.0 };
    let result = compile(&graph, &CompileOptions::default()).unwrap();
    assert!(result.report.folded_math_nodes > 0);
    assert!(!result
        .source
        .lines()
        .any(|line| line.contains("let ng") && line.contains("ng_div1(")));
}
