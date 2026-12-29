use std::io::IsTerminal;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OutputFormat {
    Json,
    JsonLines,
    Text,
}

#[derive(Clone, Debug, Default)]
pub struct ParsedArgs {
    pub positionals: Vec<String>,
    pub flags: Vec<(String, Option<String>)>,
    pub help: bool,
    pub version: bool,
}

impl ParsedArgs {
    pub fn flag_str(&self, name: &str) -> Result<Option<&str>, String> {
        let mut found: Option<&str> = None;
        for (key, value) in &self.flags {
            if key == name {
                let Some(val) = value.as_deref() else {
                    return Err(format!("Option --{name} requires a value"));
                };
                found = Some(val);
            }
        }
        Ok(found)
    }

    pub fn flag_values(&self, name: &str) -> Result<Vec<String>, String> {
        let mut out = Vec::new();
        for (key, value) in &self.flags {
            if key == name {
                let Some(val) = value.as_deref() else {
                    return Err(format!("Option --{name} requires a value"));
                };
                for part in val.split(',') {
                    let trimmed = part.trim();
                    if !trimmed.is_empty() {
                        out.push(trimmed.to_string());
                    }
                }
            }
        }
        Ok(out)
    }

    pub fn has_flag(&self, name: &str) -> Result<bool, String> {
        for (key, value) in &self.flags {
            if key == name {
                if value.is_some() {
                    return Err(format!("Flag --{name} does not take a value"));
                }
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn ensure_only_flags(
        &self,
        allowed_value_flags: &[&str],
        allowed_bool_flags: &[&str],
    ) -> Result<(), String> {
        for (key, value) in &self.flags {
            if allowed_value_flags.contains(&key.as_str()) {
                if value.is_none() {
                    return Err(format!("Option --{key} requires a value"));
                }
            } else if allowed_bool_flags.contains(&key.as_str()) {
                if value.is_some() {
                    return Err(format!("Flag --{key} does not take a value"));
                }
            } else {
                return Err(format!("Unknown option --{key}"));
            }
        }
        Ok(())
    }
}

pub fn detect_output_format(raw_args: &[String]) -> OutputFormat {
    detect_output_format_with_tty(raw_args, std::io::stdout().is_terminal())
}

fn detect_output_format_with_tty(raw_args: &[String], is_tty: bool) -> OutputFormat {
    let mut explicit = None;
    for arg in raw_args {
        if arg == "--" {
            break;
        }
        if arg == "--jsonl" {
            return OutputFormat::JsonLines;
        }
        if arg == "--json" {
            explicit = Some(OutputFormat::Json);
        } else if arg == "--plain" {
            explicit = Some(OutputFormat::Text);
        }
    }
    if let Some(format) = explicit {
        return format;
    }
    if is_tty {
        OutputFormat::Text
    } else {
        OutputFormat::Json
    }
}

/// Parse CLI arguments while stripping global format flags (`--json`, `--plain`)
/// and detecting `--help` / `-h` / `--version` / `-V`.
pub fn parse_args(raw_args: &[String]) -> Result<ParsedArgs, String> {
    let mut parsed = ParsedArgs::default();
    let mut i = 0;

    while i < raw_args.len() {
        let arg = &raw_args[i];
        if arg == "--json" || arg == "--plain" {
            i += 1;
            continue;
        }
        if arg == "--help" || arg == "-h" {
            parsed.help = true;
            i += 1;
            continue;
        }
        if arg == "--version" || arg == "-V" {
            parsed.version = true;
            i += 1;
            continue;
        }
        if arg == "--" {
            for rest in &raw_args[i + 1..] {
                parsed.positionals.push(rest.clone());
            }
            break;
        }
        if let Some(long) = arg.strip_prefix("--") {
            if long.is_empty() {
                return Err("Invalid empty flag `--`".into());
            }
            if let Some((key, val)) = long.split_once('=') {
                if key.is_empty() {
                    return Err(format!("Invalid flag `{arg}`"));
                }
                parsed.flags.push((key.to_string(), Some(val.to_string())));
                i += 1;
                continue;
            }
            // Boolean flags that never consume a following token.
            if matches!(
                long,
                "jsonl" | "no-retry" | "replace" | "stdin" | "all" | "dry-run" | "json-stdin"
            ) {
                parsed.flags.push((long.to_string(), None));
                i += 1;
                continue;
            }
            let Some(next) = raw_args.get(i + 1) else {
                return Err(format!("Option --{long} requires a value"));
            };
            parsed.flags.push((long.to_string(), Some(next.clone())));
            i += 2;
            continue;
        }
        if arg.starts_with('-') && arg.len() > 1 {
            return Err(format!("Unknown short flag `{arg}`"));
        }
        parsed.positionals.push(arg.clone());
        i += 1;
    }

    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn detects_output_format_without_confusing_text_value_option() {
        assert_eq!(
            detect_output_format_with_tty(&argv(&["sentence", "add", "--text", "hello"]), false),
            OutputFormat::Json
        );
        assert_eq!(
            detect_output_format_with_tty(&argv(&["sentence", "add", "--text", "hello"]), true),
            OutputFormat::Text
        );
        assert_eq!(
            detect_output_format_with_tty(&argv(&["status", "--plain"]), false),
            OutputFormat::Text
        );
        assert_eq!(
            detect_output_format_with_tty(&argv(&["status", "--json"]), true),
            OutputFormat::Json
        );
        assert_eq!(
            detect_output_format_with_tty(&argv(&["status", "--", "--plain"]), false),
            OutputFormat::Json
        );
    }
}
