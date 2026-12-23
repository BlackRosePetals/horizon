#![forbid(unsafe_code)]
//! Runs the JSON-lines cases of tools/test_profiler_chart_parity.py through
//! Horizon's profiler pie chart: each case's profiler entries, the lines
//! `getTimes` gives for every path, and where a run of number keys leads.
use horizon_client::{
    Result,
    profiler_chart::{FrameProfile, ProfilerChart, ResultField, percent},
};
use serde_json::Value;
use std::{
    fs::File,
    io::{BufRead, BufReader, BufWriter, Write},
};

fn leak(s: &str) -> &'static str {
    Box::leak(s.to_owned().into_boxed_str())
}

/// One line per field: name (path dots for the separator), the shares' bits,
/// as the chart prints them, and the colour.
fn write_fields(out: &mut impl Write, fields: &[ResultField]) -> Result<()> {
    for f in fields {
        writeln!(
            out,
            "{}|{:016x}|{:016x}|{}%|{}%|{}",
            f.name.replace('\u{1e}', "."),
            f.percentage.to_bits(),
            f.global_percentage.to_bits(),
            percent(f.percentage),
            percent(f.global_percentage),
            f.color() as i32
        )?;
    }
    Ok(())
}

pub fn main() -> Result<()> {
    let args: Vec<String> = crate::args().collect();
    let input = BufReader::new(File::open(&args[1])?);
    let mut out = BufWriter::new(File::create(&args[2])?);
    for (n, line) in input.lines().enumerate() {
        let case: Value = serde_json::from_str(&line?)?;
        writeln!(out, "== {n}")?;
        let mut profile = FrameProfile::default();
        let path_of = |v: &Value| -> Vec<&'static str> {
            v.as_array()
                .unwrap()
                .iter()
                .map(|s| leak(s.as_str().unwrap()))
                .collect()
        };
        for entry in case["entries"].as_array().unwrap() {
            profile.add(&path_of(&entry[0]), entry[1].as_u64().unwrap());
        }
        for path in case["queries"].as_array().unwrap() {
            let path = path_of(path);
            writeln!(out, "times {}", path.join("."))?;
            write_fields(&mut out, &profile.times(&path))?;
        }
        let mut chart = ProfilerChart::showing(profile);
        for key in case["keys"].as_array().unwrap() {
            let digit = key.as_u64().unwrap() as u8;
            chart.key_press(digit);
            let mut at = String::from("root");
            for segment in chart.path() {
                at.push('.');
                at.push_str(segment);
            }
            let lines = chart.lines().map_or(0, |l| l.len());
            writeln!(out, "key {digit} {at} {lines}")?;
        }
    }
    Ok(())
}
