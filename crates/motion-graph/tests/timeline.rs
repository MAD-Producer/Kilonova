use motion_graph::*;
use serde_json::{json, Value};

fn operation() -> Value {
    json!({
        "kind":"timeline", "unit":"frames",
        "channels":[
            {"name":"横向","interpolation":"linear"},
            {"name":"高度","interpolation":"smooth"},
            {"name":"亮起","interpolation":"step","value_type":"bool"}
        ],
        "keys":[
            {"time":0,"values":[0,20,false]},
            {"time":6,"values":[1,10,true]},
            {"time":8,"values":[0,0,false]}
        ]
    })
}

fn node(value: Value) -> Node {
    Node::new("track", serde_json::from_value(value).unwrap())
}

#[test]
fn ports_describe_the_clock_and_preserve_channel_wires_on_rename() {
    let mut v = operation();
    let spec = node_port_specs(&node(v.clone()), &[]).unwrap();
    assert_eq!(spec.inputs["time"].semantic, PortSemantic::Frame);
    assert_eq!(spec.outputs["ch1"].value_type, ValueType::Float);
    assert_eq!(spec.outputs["ch3"].value_type, ValueType::Bool);
    assert_eq!(spec.outputs["event"].value_type, ValueType::Bool);
    assert_eq!(spec.outputs["segment"].semantic, PortSemantic::Index);
    assert_eq!(spec.outputs["progress"].semantic, PortSemantic::Scalar);
    v["unit"] = json!("seconds");
    v["channels"][0]["name"] = json!("光标 X");
    let other = node_port_specs(&node(v), &[]).unwrap();
    assert_eq!(other.inputs["time"].semantic, PortSemantic::Seconds);
    assert_eq!(
        other.outputs.keys().collect::<Vec<_>>(),
        spec.outputs.keys().collect::<Vec<_>>()
    );
    assert!(!ports_compatible(
        &spec.inputs["time"],
        &other.inputs["time"]
    ));
}

#[test]
fn checked_keys_share_one_segment_search_and_round_trip() {
    let mut graph = demo_graph();
    graph.nodes.push(node(operation()));
    let copy = GraphDocument::from_json(&serde_json::to_string(&graph).unwrap()).unwrap();
    assert_eq!(copy, graph);
    let opts = CompileOptions::default();
    for id in ["ch1", "ch2", "ch3", "progress", "segment", "event"] {
        let output = PortRef::new("track", id);
        let code = compile_preview(&copy, &opts, &output).unwrap().source;
        assert_eq!(code.matches("if ngtl").count(), 2);
        assert!(code.contains("fx.clock.y"));
        assert!(!code.contains("fx.clock.w"));
        assert!(compile_preview_editable(&copy, &opts, &output).is_ok());
    }
    graph
        .nodes
        .push(Node::new("test_timer", NodeOp::Float { value: 1.5 }));
    graph
        .connections
        .push(Connection::new("test_timer", "value", "track", "time"));
    let code = compile_preview(&graph, &opts, &PortRef::new("track", "ch2"))
        .unwrap()
        .source;
    assert!(!code.contains("fx.clock.y"));
}

#[test]
fn chinese_diagnostics_reject_invalid_tables_before_shader_generation() {
    let invalid = |path: &str, value: Value, fragment: &str| {
        let mut v = operation();
        *v.pointer_mut(path).unwrap() = value;
        let d = node_ports(&node(v), &[]).unwrap_err().diagnostic();
        assert_eq!(d.node.as_deref(), Some("track"));
        assert!(d.message.contains(fragment), "{}", d.message);
    };
    invalid("/keys", json!([]), "关键点");
    invalid("/keys/1/time", json!(0), "严格递增");
    invalid("/keys/2/time", json!(5), "严格递增");
    invalid(
        "/channels",
        json!(vec![operation()["channels"][0].clone(); 9]),
        "通道",
    );
    invalid("/channels/1/name", json!("横向"), "重复");
    invalid("/channels/2/interpolation", json!("smooth"), "阶跃");
    invalid("/keys/2/values", json!([1]), "数量");
    invalid("/keys/1/values/0", json!(true), "类型");
    let mut v = operation();
    v["keys"][1]["values"][2] = json!("no");
    assert!(serde_json::from_value::<NodeOp>(v)
        .unwrap_err()
        .to_string()
        .contains("数值或开关"));
}

#[test]
fn one_key_and_maximum_size_compile_without_texture_slots() {
    for n in [1, MAX_TIMELINE_KEYS] {
        let mut v = operation();
        v["unit"] = json!("seconds");
        v["channels"] = json!((0..MAX_TIMELINE_CHANNELS)
            .map(|i| json!({"name":format!("列 {i}"),"interpolation":"smooth"}))
            .collect::<Vec<_>>());
        v["keys"] = json!((0..n)
            .map(|i| json!({"time":i,"values":vec![i;MAX_TIMELINE_CHANNELS]}))
            .collect::<Vec<_>>());
        let mut graph = demo_graph();
        graph.nodes.push(node(v));
        let p = compile_preview(
            &graph,
            &CompileOptions::default(),
            &PortRef::new("track", "ch8"),
        )
        .unwrap();
        assert_eq!(p.report.package_resource_textures, 0);
        assert_eq!(p.source.matches("if ngtl").count(), n - 1);
        assert!(p.source.contains("fx.clock.x"));
    }
}
