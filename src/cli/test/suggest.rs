//! every command an answer suggests is one that a shell and phoebe take

use serde_json::Value;

use super::{command, says};
use crate::cli::EXAMPLES;

/// the commands in a text answer or a refusal: up to the end of the line, or
/// between backticks
fn suggested(text: &str) -> Vec<String> {
    let quoted = text.split('`').skip(1).step_by(2).map(str::to_owned);
    let lines = text.lines().filter(|line| !line.contains('`'));
    let last = lines.filter_map(|line| line.split_once(": phoebe "));
    quoted
        .chain(last.map(|(_, command)| format!("phoebe {command}")))
        .collect()
}

/// those among the strings of a JSON answer
fn within(answer: &Value) -> Vec<String> {
    match answer {
        Value::String(text) if text.starts_with("phoebe ") => vec![text.clone()],
        Value::Array(items) => items.iter().flat_map(within).collect(),
        Value::Object(fields) => fields.values().flat_map(within).collect(),
        _ => Vec::new(),
    }
}

#[tokio::test]
async fn every_command_suggested_is_answered() {
    let odd = r#"--node lab --fleet "/tmp/a fleet's.json""#;
    let lines = [
        "logs -n 5".to_owned(),
        "logs lab --around 14:57 -n 6".into(),
        format!(r#"logs oracle-1 -g "-zebra it's /\w+ x|a/" -l debug -n 3 --full {odd}"#),
        format!("logs oracle-1/lavalink --since 14:50 --until 15:00 -n 3 {odd}"),
        "logs -n 0".into(),
        "status".into(),
        "status lavalink".into(),
        format!("status norn {odd}"),
        "status 'no such'".into(),
        "alerts 0dc6658a43bd5ed1".into(),
        format!("alerts c65de8af70af8920 {odd}"),
        "alerts nope".into(),
        "units portfolio".into(),
    ];
    let mut seen = 0;
    for line in lines {
        let text = says(&line).await;
        let mut found = suggested(&text.unwrap_or_else(|refusal| refusal.to_string()));
        if let Ok(json) = says(&format!("{line} --json")).await {
            found.extend(within(&serde_json::from_str(&json).unwrap()));
        }
        for suggested in &found {
            let line = suggested.strip_prefix("phoebe ").unwrap();
            // what `status` refuses is for `logs` to find, or not
            if line.contains("no such") {
                command(line);
                continue;
            }
            says(line)
                .await
                .unwrap_or_else(|refusal| panic!("{suggested}: {refusal}"));
        }
        seen += found.len();
    }
    assert!(seen > 20, "{seen}");
}

/// what the skill has a coding agent run
#[test]
fn the_skill_shows_commands() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/skills/phoebe/SKILL.md");
    let skill = std::fs::read_to_string(path).unwrap();
    let blocks = skill.lines().filter(|line| line.starts_with("phoebe "));
    let quoted = skill.split('`').skip(1).step_by(2);
    let commands: Vec<&str> = blocks
        .chain(quoted.filter(|text| text.starts_with("phoebe ")))
        // a comment, or what reads the answer
        .map(|line| line.split(" #").next().unwrap())
        .map(|line| line.split(" | ").next().unwrap())
        .filter(|line| !line.contains("--help"))
        .collect();
    assert!(commands.len() > 15, "{commands:?}");
    for line in commands {
        command(line.strip_prefix("phoebe ").unwrap());
    }
}

#[test]
fn the_examples_are_commands() {
    let examples = EXAMPLES
        .lines()
        .filter_map(|line| line.strip_prefix("  phoebe "));
    let examples: Vec<&str> = examples
        .filter_map(|line| line.split("  ").next())
        .collect();
    assert_eq!(examples.len(), 8);
    for example in examples {
        command(example);
    }
}
