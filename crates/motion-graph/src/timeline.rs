use crate::{Error, ErrorCode, Result, ValueType};
use serde::{Deserialize, Deserializer, Serialize};
use std::{collections::BTreeSet, fmt::Write};

pub const MAX_TIMELINE_CHANNELS: usize = 8;
pub const MAX_TIMELINE_KEYS: usize = 256;
pub(crate) const PORTS: [&str; MAX_TIMELINE_CHANNELS] =
    ["ch1", "ch2", "ch3", "ch4", "ch5", "ch6", "ch7", "ch8"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimelineUnit {
    Frames,
    Seconds,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimelineInterpolation {
    Step,
    Linear,
    Smooth,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineChannel {
    pub name: String,
    pub interpolation: TimelineInterpolation,
    #[serde(default = "float_type")]
    pub value_type: ValueType,
}

fn float_type() -> ValueType {
    ValueType::Float
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum TimelineValue {
    Float(f32),
    Bool(bool),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineKey {
    pub time: f32,
    #[serde(deserialize_with = "read_values")]
    pub values: Vec<TimelineValue>,
}

fn read_values<'de, D: Deserializer<'de>>(
    d: D,
) -> std::result::Result<Vec<TimelineValue>, D::Error> {
    Vec::deserialize(d).map_err(|_| serde::de::Error::custom("时间表的通道值必须是数值或开关"))
}

pub(crate) fn validate(id: &str, channels: &[TimelineChannel], keys: &[TimelineKey]) -> Result<()> {
    let invalid =
        |message: String| Error::invalid(ErrorCode::InvalidValue, Some(id), None, message);
    if channels.is_empty() || channels.len() > MAX_TIMELINE_CHANNELS {
        return Err(invalid(format!(
            "时间表需要 1–{MAX_TIMELINE_CHANNELS} 个通道"
        )));
    }
    if keys.is_empty() || keys.len() > MAX_TIMELINE_KEYS {
        return Err(invalid(format!(
            "时间表需要 1–{MAX_TIMELINE_KEYS} 个关键点"
        )));
    }
    let mut names = BTreeSet::new();
    for (i, ch) in channels.iter().enumerate() {
        if ch.name.trim().is_empty()
            || ch.name.chars().count() > 24
            || ch.name.chars().any(char::is_control)
            || !names.insert(ch.name.trim())
        {
            return Err(invalid(format!(
                "时间表第 {} 列名称应为 1–24 个可见字符，且不能重复",
                i + 1
            )));
        }
        if !matches!(ch.value_type, ValueType::Bool | ValueType::Float) {
            return Err(invalid(format!("时间表「{}」只能使用数值或开关", ch.name)));
        }
        if ch.value_type == ValueType::Bool && ch.interpolation != TimelineInterpolation::Step {
            return Err(invalid(format!(
                "时间表「{}」开关只能使用阶跃插值",
                ch.name
            )));
        }
    }
    for (k, key) in keys.iter().enumerate() {
        let row = k + 1;
        if !key.time.is_finite() || key.time.abs() > 1e6 || (k > 0 && key.time <= keys[k - 1].time)
        {
            return Err(invalid(format!(
                "时间表第 {row} 行时间必须在 ±1000000 内并严格递增"
            )));
        }
        if key.values.len() != channels.len() {
            return Err(invalid(format!("时间表第 {row} 行的值数量与通道数不符")));
        }
        for (i, (ch, v)) in channels.iter().zip(&key.values).enumerate() {
            match (ch.value_type, v) {
                (ValueType::Bool, TimelineValue::Bool(_)) => (),
                (ValueType::Float, TimelineValue::Float(v)) if v.is_finite() && v.abs() <= 1e6 => {
                    ()
                }
                _ => {
                    return Err(Error::invalid(
                        ErrorCode::TypeMismatch,
                        Some(id),
                        Some(PORTS[i]),
                        format!("时间表第 {row} 行「{}」类型不符或超出 ±1000000", ch.name),
                    ))
                }
            }
        }
    }
    Ok(())
}

fn lookup(code: &mut String, tag: &str, keys: &[TimelineKey], lo: usize, hi: usize) {
    if hi - lo == 1 {
        write!(code, "{tag}i={lo}u;").unwrap();
        return;
    }
    let mid = (lo + hi) / 2;
    write!(code, "if {tag}t<{:?}{{", keys[mid].time).unwrap();
    lookup(code, tag, keys, lo, mid);
    code.push_str("}else{");
    lookup(code, tag, keys, mid, hi);
    code.push('}');
}

pub(crate) fn emit(
    code: &mut String,
    tag: &str,
    time: &str,
    unit: TimelineUnit,
    channels: &[TimelineChannel],
    keys: &[TimelineKey],
) -> Vec<(&'static str, ValueType, String)> {
    let last = keys.len() - 1;
    let array = |values: Vec<String>| format!("array<f32,{}>({})", keys.len(), values.join(","));
    let times = array(keys.iter().map(|k| format!("{:?}", k.time)).collect());
    writeln!(code, "    let {tag}t:f32={time};var {tag}i:u32;").unwrap();
    lookup(code, tag, keys, 0, keys.len());
    writeln!(code, "
    let {tag}j=min({tag}i+1u,{last}u);
    let {tag}times={times};
    let {tag}start={tag}times[{tag}i];
    let {tag}span={tag}times[{tag}j]-{tag}start;
    let {tag}delta={tag}t-{tag}start;
    let {tag}p=select(clamp({tag}delta/select(1.0,{tag}span,{tag}span>0.0),0.0,1.0),select(0.0,1.0,{tag}delta>=0.0),{tag}i=={last}u);
    let {tag}s={tag}p*{tag}p*(3.0-2.0*{tag}p);").unwrap();
    let pulse = match unit {
        TimelineUnit::Frames => format!("{tag}delta<1.0"),
        TimelineUnit::Seconds => {
            writeln!(
                code,
                "    let {tag}dt=abs(fx.clock.x)/max(abs(fx.clock.y),1e-6);"
            )
            .unwrap();
            format!("({tag}delta==0.0 || {tag}delta<({tag}dt-min(0.25*{tag}dt,abs({tag}start)*1.2e-7)))")
        }
    };
    let mut result = vec![
        ("segment", ValueType::Float, format!("f32({tag}i)")),
        ("progress", ValueType::Float, format!("{tag}p")),
        (
            "event",
            ValueType::Bool,
            format!("({tag}delta>=0.0 && {pulse})"),
        ),
    ];
    for (i, ch) in channels.iter().enumerate() {
        let values = array(
            keys.iter()
                .map(|k| match k.values[i] {
                    TimelineValue::Bool(b) => if b { "1.0" } else { "0.0" }.to_owned(),
                    TimelineValue::Float(n) => format!("{n:?}"),
                })
                .collect(),
        );
        let name = format!("{tag}v{i}");
        writeln!(code, "    let {name}={values};").unwrap();
        let current = format!("{name}[{tag}i]");
        let value = match ch.interpolation {
            TimelineInterpolation::Step if ch.value_type == ValueType::Bool => {
                format!("({current}>0.5)")
            }
            TimelineInterpolation::Step => current,
            mode => {
                let factor = if mode == TimelineInterpolation::Linear {
                    "p"
                } else {
                    "s"
                };
                format!("mix({current},{name}[{tag}j],{tag}{factor})")
            }
        };
        result.push((PORTS[i], ch.value_type, value));
    }
    result
}
