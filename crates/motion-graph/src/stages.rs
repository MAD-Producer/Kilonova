use super::*;
use motion_effects::{
    execution_template::{ExecutionTemplate, TemplateValue},
    MAX_PASSES,
};

pub(super) fn boundary(op: &NodeOp) -> bool {
    matches!(
        op,
        NodeOp::ImagePass | NodeOp::Downsample { .. } | NodeOp::ImageFeedback { .. }
    )
}

pub(super) fn settings(
    id: &str,
    count: &str,
    interval: &str,
    mode: &str,
) -> Result<(usize, usize)> {
    let parse = |value: &str, port, min, max| {
        value
            .parse::<usize>()
            .ok()
            .filter(|v| (min..=max).contains(v))
            .ok_or_else(|| {
                Error::invalid(
                    ErrorCode::InvalidValue,
                    Some(id),
                    Some(port),
                    "invalid feedback sampling range",
                )
            })
    };
    if !matches!(mode, "over" | "max") {
        return Err(Error::invalid(
            ErrorCode::InvalidValue,
            Some(id),
            Some("mode"),
            "unknown feedback blend mode",
        ));
    }
    Ok((
        parse(count, "count", 2, MAX_PASSES)?,
        parse(interval, "interval", 1, 24)?,
    ))
}

pub(super) struct Stage<'a> {
    pub root: &'a str,
    pub order: &'a [String],
    pub cut: bool,
    lag: Option<usize>,
    first: bool,
}

impl Stage<'_> {
    pub fn source(&self, source: String) -> String {
        let Some(lag) = self.lag else { return source };
        let body = source
            .replace("fx.clock", "ng_stage_clock()")
            .replace("sample_input(", "sample_source(")
            .replace("ng_prior(", "sample_input(");
        format!("fn ng_stage_clock()->vec4<f32>{{return vec4<f32>(fx.clock.x-{lag}.0/max(fx.clock.z,0.01),fx.clock.y-{lag}.0,fx.clock.zw);}}\n{body}")
    }

    pub fn result(&self, b: &mut Builder, node: &Node) -> Result<String> {
        let input = |key| b.input(self.root, key).expr;
        let NodeOp::ImageFeedback { mode, .. } = &node.operation else {
            return Ok(input("color"));
        };
        let current = input("current");
        let result = if self.first {
            current
        } else {
            let (shift, zoom, decay) = (input("shift"), input("zoom"), input("decay"));
            b.samples += 1;
            b.code.push_str(&format!(
                r#"
    let ng_center=0.5*fx.size.xy;
    let ng_uv=ng_center+(p-ng_center-{shift})/max(0.001,{zoom});
    let ng_old=ng_to_straight(ng_prior(ng_uv));
    let ng_keep=clamp({decay},0.0,1.0);
    let ng_now=ng_to_straight({current});
"#
            ));
            if mode == "max" {
                b.code.push_str(
                    r#"
    let ng_weight=ng_old.a*ng_keep;
    let ng_alpha=max(ng_now.a,ng_weight);
    let ng_rgb=max(ng_now.rgb*ng_now.a,ng_old.rgb*ng_weight)/max(ng_alpha,0.000001);
"#,
                );
            } else {
                b.code.push_str(
                    r#"
    let ng_weight=ng_old.a*ng_keep*(1.0-ng_now.a);
    let ng_alpha=ng_now.a+ng_weight;
    let ng_rgb=(ng_now.rgb*ng_now.a+ng_old.rgb*ng_weight)/max(ng_alpha,0.000001);
"#,
                );
            }
            format!("select(ng_from_straight(vec4<f32>(ng_rgb,ng_alpha)),{current},ng_weight==0.0)")
        };
        if self.lag == Some(0) {
            Ok(result)
        } else {
            Ok(format!("select(vec4<f32>(0.0),{result},fx.clock.y>=0.0)"))
        }
    }
}

pub(super) fn compile(
    doc: &GraphDocument,
    options: &CompileOptions,
    plan: &ValidationReport,
    target: Option<&PortRef>,
) -> Result<CompiledGraph> {
    let root = target.map_or(plan.output_node.as_str(), |p| p.node.as_str());
    let order = crate::compiler_order::emission_order(doc, root);
    let nodes: BTreeMap<_, _> = doc.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let mut cuts: Vec<_> = order
        .iter()
        .map(String::as_str)
        .filter(|id| boundary(&nodes[id].operation))
        .collect();
    cuts.sort_by_key(|id| !matches!(nodes[id].operation, NodeOp::ImageFeedback { .. }));
    let mut stages = Vec::new();
    for &id in &cuts {
        if let NodeOp::ImageFeedback {
            count,
            interval,
            mode,
        } = &nodes[id].operation
        {
            if !stages.is_empty() {
                return Err(Error::invalid(
                    ErrorCode::InvalidValue,
                    Some(id),
                    None,
                    "图像反馈须在第一个图像缓存之前，且只能使用一次",
                ));
            }
            let (n, step) = settings(id, count, interval, mode)?;
            for age in (0..n).rev() {
                stages.push(Stage {
                    root: id,
                    order: &order,
                    cut: true,
                    lag: Some(age * step),
                    first: age == n - 1,
                });
            }
        } else {
            stages.push(Stage {
                root: id,
                order: &order,
                cut: true,
                lag: None,
                first: stages.is_empty(),
            });
        }
    }
    let last = *cuts.last().ok_or_else(|| {
        Error::invalid(
            ErrorCode::InvalidValue,
            Some(root),
            None,
            "missing image pass",
        )
    })?;
    let direct = root == last
        || (matches!(nodes[root].operation, NodeOp::ColorOutput)
            && doc
                .connections
                .iter()
                .any(|c| c.to.node == root && c.from.node == last));
    if !direct {
        stages.push(Stage {
            root,
            order: &order,
            cut: false,
            lag: None,
            first: false,
        });
    }
    let alias = |id: &str| {
        matches!(nodes[id].operation, NodeOp::ImagePass)
            && doc.connections.iter().any(|e| {
                e.to.node == id
                    && matches!(
                        nodes[e.from.node.as_str()].operation,
                        NodeOp::ImageFeedback { .. }
                    )
            })
    };
    if stages.iter().filter(|s| !alias(s.root)).count() > MAX_PASSES {
        return Err(Error::invalid(
            ErrorCode::Budget,
            Some(last),
            None,
            "图像处理超过 8 个阶段，请减少反馈采样或图像缓存",
        ));
    }
    let mut parts = Vec::new();
    let mut producers = BTreeMap::<String, u16>::new();
    let mut routes = Vec::new();
    for stage in stages {
        if alias(stage.root) {
            let edge = doc
                .connections
                .iter()
                .find(|e| e.to.node == stage.root)
                .unwrap();
            producers.insert(stage.root.to_owned(), producers[&edge.from.node]);
            continue;
        }
        let mut view = doc.clone();
        view.connections
            .retain(|e| e.to.node == stage.root || !boundary(&nodes[e.to.node.as_str()].operation));
        let mut local = crate::compiler_order::emission_order(&view, stage.root);
        local.sort_by_key(|id| {
            !matches!(nodes[id.as_str()].operation, NodeOp::ImageFeedback { .. })
        });
        let mut inputs = Vec::new();
        let mut secondary = BTreeSet::new();
        let mut original = false;
        for id in &local {
            let op = &nodes[id.as_str()].operation;
            if matches!(
                op,
                NodeOp::Image {
                    source: ImageSource::Source
                }
            ) {
                original = true;
            }
            if id == stage.root || !boundary(op) {
                continue;
            }
            let producer = producers.get(id).copied().ok_or_else(|| {
                Error::invalid(
                    ErrorCode::InvalidValue,
                    Some(stage.root),
                    None,
                    "图像反馈的输入不能依赖图像缓存",
                )
            })?;
            if !inputs.contains(&producer) {
                inputs.push(producer);
            }
            if producer != inputs[0] {
                secondary.insert(id.as_str());
            }
        }
        if inputs.len() + usize::from(original) > 2 {
            return Err(Error::invalid(
                ErrorCode::InvalidValue,
                Some(stage.root),
                None,
                "单个阶段最多读取两路图像（含当前图层），请将两路合成后再接图像缓存",
            ));
        }
        if stage.lag.is_some() && !stage.first {
            inputs.push((parts.len() - 1) as u16);
        }
        let route = |i: usize| {
            inputs
                .get(i)
                .map_or(TemplateValue::Input, |&id| TemplateValue::Node { id })
        };
        routes.push((route(0), route(1)));
        for n in &mut view.nodes {
            if secondary.contains(n.id.as_str()) {
                n.operation = NodeOp::Image {
                    source: ImageSource::Source,
                };
            }
        }
        parts.push(compile_stage(
            &view,
            options,
            plan,
            target,
            false,
            None,
            Some(&stage),
        )?);
        if stage.lag.unwrap_or(0) == 0 {
            producers.insert(stage.root.to_owned(), (parts.len() - 1) as u16);
        }
    }
    let mut it = parts.into_iter();
    let mut graph = it.next().ok_or_else(|| {
        Error::invalid(
            ErrorCode::InvalidValue,
            Some(root),
            None,
            "missing first image pass",
        )
    })?;
    let mut shaders = vec![graph.shader.clone()];
    let def = &mut graph.manifest.effects[0];
    for part in it {
        if part
            .resources
            .iter()
            .any(|(k, v)| graph.resources.get(k) != Some(v))
        {
            return Err(Error::invalid(
                ErrorCode::InvalidValue,
                Some(last),
                None,
                "各阶段的路径图集布局不一致",
            ));
        }
        let mut pass = def.passes[0].clone();
        pass.shader = format!("shaders/graph-{}.wgsl", shaders.len());
        graph
            .resources
            .insert(pass.shader.clone(), part.source.into_bytes().into());
        def.passes.push(pass);
        shaders.push(part.shader);
        let r = &mut graph.report;
        r.loop_work += part.report.loop_work;
        r.graph_sample_sites += part.report.graph_sample_sites;
        r.host_sample_sites += part.report.host_sample_sites;
        r.total_sample_sites += part.report.total_sample_sites;
        r.shader_bytes += part.report.shader_bytes;
        r.emitted_values += part.report.emitted_values;
        r.common_values_reused += part.report.common_values_reused;
        r.folded_math_nodes += part.report.folded_math_nodes;
        r.portable_compilations += part.report.portable_compilations;
    }
    graph.report.passes = shaders.len();
    def.execution = Some(
        ExecutionTemplate::linear(def, &shaders.iter().collect::<Vec<_>>()).ok_or_else(|| {
            Error::invalid(ErrorCode::Manifest, None, None, "invalid linear passes")
        })?,
    );
    for (node, (input, source)) in def.execution.as_mut().unwrap().nodes.iter_mut().zip(routes) {
        node.input = input;
        node.source = source;
    }
    graph
        .manifest
        .validate()
        .map_err(|e| Error::effect(ErrorCode::Manifest, "", e))?;
    Ok(graph)
}

impl CompiledGraph {
    pub fn map_image_passes(
        self,
        entry: &str,
        map: impl Fn(usize, &str) -> String,
    ) -> Result<Self> {
        self.map_image_passes_with_tail(entry, false, map)
    }

    pub fn map_image_passes_with_tail(
        mut self,
        entry: &str,
        append_output: bool,
        map: impl Fn(usize, &str) -> String,
    ) -> Result<Self> {
        let def = &mut self.manifest.effects[0];
        if append_output {
            if def.passes.len() >= MAX_PASSES {
                return Err(Error::invalid(
                    ErrorCode::Budget,
                    None,
                    None,
                    "保留画幅外原图需要额外一个阶段，总数不能超过 8",
                ));
            }
            let mut pass = def.passes[0].clone();
            pass.shader = format!("shaders/graph-{}.wgsl", def.passes.len());
            let source = "fn graph_fx(p:vec2<f32>)->vec4<f32>{return sample_input(p);}";
            self.resources
                .insert(pass.shader.clone(), source.as_bytes().into());
            def.passes.push(pass);
            self.report.shader_bytes += source.len();
            self.report.passes += 1;
            self.report.graph_sample_sites += 1;
            self.report.host_sample_sites += 1;
            self.report.total_sample_sites += 2;
        }
        let mut shaders = Vec::new();
        for (i, pass) in def.passes.iter_mut().enumerate() {
            let text = if i == 0 {
                &self.source
            } else {
                let bytes = self.resources.get(&pass.shader).ok_or_else(|| {
                    Error::invalid(ErrorCode::Shader, None, None, "missing stage source")
                })?;
                std::str::from_utf8(bytes).map_err(|_| {
                    Error::invalid(ErrorCode::Shader, None, None, "invalid shader text")
                })?
            };
            let source = map(i, text);
            self.report.shader_bytes =
                self.report.shader_bytes.saturating_sub(text.len()) + source.len();
            self.report.portable_compilations += 1;
            let shader = shader::compile(&source, entry)
                .map_err(|e| Error::effect(ErrorCode::Shader, "", e))?;
            pass.entry = entry.to_owned();
            if i == 0 {
                self.source = source;
                self.shader = shader.clone();
            } else {
                self.resources
                    .insert(pass.shader.clone(), source.into_bytes().into());
            }
            shaders.push(shader);
        }
        let mut template = ExecutionTemplate::linear(def, &shaders.iter().collect::<Vec<_>>())
            .ok_or_else(|| {
                Error::invalid(ErrorCode::Manifest, None, None, "invalid linear passes")
            })?;
        if let Some(old) = &def.execution {
            for (node, prior) in template.nodes.iter_mut().zip(&old.nodes) {
                node.input = prior.input;
                node.source = prior.source;
            }
        }
        def.execution = Some(template);
        Ok(self)
    }
}
