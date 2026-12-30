//! Resolve a literal numeric ROM switch without running user code during import.
use super::assigned_string;
use std::collections::HashMap;

/// Input is lower case with comments stripped. Dynamic selectors and complex
/// branches keep the normal discovery order.
pub(super) fn active_set(code: &str) -> Option<String> {
    let mut values = HashMap::new();
    let mut lines = code.lines().map(str::trim);
    while let Some(line) = lines.next() {
        if let Some(selector) = line.strip_prefix("select case ") {
            let Some(&value) = values.get(selector.trim()) else {
                continue;
            };
            let mut active = false;
            let mut name = None;
            for statement in lines.by_ref() {
                if statement == "end select" {
                    if name.is_some() {
                        return name;
                    }
                    break;
                }
                if statement.starts_with("select case ") {
                    return None;
                }
                let assignment = if let Some(branch) = statement.strip_prefix("case ") {
                    let (number, rest) = branch.split_once(':').unwrap_or((branch, ""));
                    active = number.trim().parse::<i32>().ok()? == value;
                    rest.trim()
                } else {
                    statement
                };
                if active && assignment.starts_with("cgamename") {
                    name = assigned_string(assignment, "cgamename");
                }
            }
        } else if let Some((left, right)) = line.split_once('=') {
            let key = left.strip_prefix("const ").unwrap_or(left).trim();
            if key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                if let Ok(value) = right.trim().parse::<i32>() {
                    values.insert(key, value);
                } else {
                    values.remove(key);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::super::{RomRequirement, detect};

    #[test]
    fn selects_the_configured_branch_and_retains_the_other_revisions() {
        let script = r#"
            RomSet = 1 ' free play
            Select Case romset
                Case 0: cGameName = "tz_94ch"
                Case 1: cGameName = "TZ_94H"
                Case 2: cGameName = "tz_92"
            End Select
            Controller.Run
        "#;
        assert_eq!(
            detect(script),
            RomRequirement::Required {
                game_name: "TZ_94H".into(),
                alternates: vec!["tz_94ch".into(), "tz_92".into()],
            }
        );
        let dynamic = script.replace("RomSet = 1", "RomSet = GetOption()");
        assert_eq!(
            detect(&dynamic).zip_file_name().as_deref(),
            Some("tz_94ch.zip")
        );
    }
}
