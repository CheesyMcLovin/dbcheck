//! Output: a human-friendly table or machine-friendly JSON.

use comfy_table::{Cell, Color, ContentArrangement, Table, presets::UTF8_FULL_CONDENSED};

use crate::check::{CheckResult, Status};

pub fn print_table(results: &[CheckResult]) {
    let mut table = Table::new();
    table
        .load_style(UTF8_FULL_CONDENSED.with_rounded_corners())
        .set_content_arrangement(ContentArrangement::Dynamic)
        .set_header(vec!["TARGET", "ENGINE", "STATUS", "LATENCY", "NOTES"]);

    for r in results {
        let (label, color) = match r.status {
            Status::Ok => ("OK", Color::Green),
            Status::Warn => ("WARN", Color::Yellow),
            Status::Fail => ("FAIL", Color::Red),
        };
        let latency = r
            .latency_ms
            .map(|ms| format!("{ms}ms"))
            .unwrap_or_else(|| "-".into());
        table.add_row(vec![
            Cell::new(&r.target),
            Cell::new(&r.engine),
            Cell::new(label).fg(color),
            Cell::new(latency),
            Cell::new(r.notes.join("\n")),
        ]);
    }
    println!("{table}");

    let fails = results.iter().filter(|r| r.status == Status::Fail).count();
    let warns = results.iter().filter(|r| r.status == Status::Warn).count();
    println!(
        "\n{} target(s): {} ok, {} warning(s), {} failed",
        results.len(),
        results.len() - fails - warns,
        warns,
        fails
    );
}

pub fn print_json(results: &[CheckResult]) {
    // Serializing our own plain structs can't fail.
    println!("{}", serde_json::to_string_pretty(results).unwrap());
}
