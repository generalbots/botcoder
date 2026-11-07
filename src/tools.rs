use std::fs;
use std::path::Path;
use std::process::Command;

pub fn extract_tools(text: &str) -> Vec<(String, String)> {
    // println!("[DEBUG] === TOOL EXTRACTION START ===");
    // println!("[DEBUG] Input text length: {} chars", text.len());

    let cleaned_text = text
        .replace("```rust", "")
        .replace("```sh", "")
        .replace("```bash", "")
        .replace("```", "");
    let text = cleaned_text.as_str();

    let mut tools = Vec::new();

    // First priority: Extract delta format (file changes)
    let delta_tools = extract_delta_format(text);
    tools.extend(delta_tools);

    // If we found delta tools, return them immediately (most common case)
    if !tools.is_empty() {
        return tools;
    }

    // Second: Look for simple tool patterns
    let simple_tools = extract_simple_tools(text);
    tools.extend(simple_tools);

    tools
}

fn extract_delta_format(text: &str) -> Vec<(String, String)> {
    let mut tools = Vec::new();

    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;

    while i < lines.len() {
        let line = lines[i].trim();

        if line.starts_with("CHANGE:") {
            let file_path = line.replace("CHANGE:", "").trim().to_string();
            let mut current_content = String::new();
            let mut new_content = String::new();

            i += 1; // Move to next line

            // Look for <<<<<<< CURRENT
            while i < lines.len() && !lines[i].trim().starts_with("<<<<<<< CURRENT") {
                i += 1;
            }

            if i >= lines.len() {
                break;
            }

            i += 1; // Skip <<<<<<< CURRENT line

            // Collect CURRENT content until =======
            while i < lines.len() && !lines[i].trim().starts_with("=======") {
                current_content.push_str(lines[i]);
                current_content.push_str("\n");
                i += 1;
            }

            if i >= lines.len() {
                break;
            }

            i += 1; // Skip ======= line

            // Collect NEW content until >>>>>>> NEW
            while i < lines.len() && !lines[i].trim().starts_with(">>>>>>> NEW") {
                new_content.push_str(lines[i]);
                new_content.push_str("\n");
                i += 1;
            }

            if i >= lines.len() {
                break;
            }

            i += 1; // Skip >>>>>>> NEW line

            // Trim the content to handle whitespace issues
            let current_trimmed = current_content.trim();
            let new_trimmed = new_content.trim();

            // Create the tool call
            let tool_param = format!("{}:::{}\n{}", file_path, current_trimmed, new_trimmed);
            tools.push(("write_file_delta".to_string(), tool_param));
        } else {
            i += 1;
        }
    }

    tools
}

fn extract_simple_tools(text: &str) -> Vec<(String, String)> {
    let mut tools = Vec::new();

    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }

        // Skip delta format lines
        if line.starts_with("CHANGE:")
            || line.starts_with("<<<<<<<")
            || line.starts_with("=======")
            || line.starts_with(">>>>>>>")
        {
            continue;
        }

        // read_file patterns
        if line.contains("read_file") {
            if let Some(start) = line.find("read_file(") {
                if let Some(end) = line[start..].find(')') {
                    let param = line[start + 10..start + end]
                        .trim_matches('"')
                        .trim_matches('\'')
                        .to_string();
                    if !param.is_empty() {
                        tools.push(("read_file".to_string(), param));
                        continue;
                    }
                }
            }
            if let Some(start) = line.find("read_file:") {
                let after = line[start + 10..].trim();
                if let Some(param) = extract_between_quotes(after) {
                    tools.push(("read_file".to_string(), param));
                    continue;
                }
            }
        }

        // execute_command patterns
        if line.contains("execute_command") {
            if let Some(start) = line.find("execute_command(") {
                let after = line[start + 16..].trim();
                if let Some(end) = after.find(')') {
                    let content = &after[..end];
                    if let Some(param) = extract_between_quotes(content) {
                        tools.push(("execute_command".to_string(), param));
                        continue;
                    }
                }
            }
            if let Some(start) = line.find("execute_command:") {
                let after = line[start + 16..].trim();
                if let Some(param) = extract_between_quotes(after) {
                    tools.push(("execute_command".to_string(), param));
                    continue;
                }
            }
            if line.contains("code{\"command\":\"") {
                if let Some(start) = line.find("code{\"command\":\"") {
                    let after = line[start + 16..].trim();
                    if let Some(end) = after.find('"') {
                        let param = &after[..end];
                        tools.push(("execute_command".to_string(), param.to_string()));
                        continue;
                    }
                }
            }
        }
    }

    tools
}

fn extract_between_quotes(text: &str) -> Option<String> {
    let text = text.trim();

    if text.starts_with('"') {
        if let Some(end) = text[1..].find('"') {
            return Some(text[1..1 + end].to_string());
        }
    } else if text.starts_with('\'') {
        if let Some(end) = text[1..].find('\'') {
            return Some(text[1..1 + end].to_string());
        }
    }

    None
}

pub fn execute_tool(tool: &str, param: &str, root: &str) -> String {
    match tool {
        "read_file" => {
            let path = Path::new(root).join(param);
            fs::read_to_string(&path).unwrap_or_else(|e| format!("Error: {}", e))
        }
        "write_file_delta" => {
            let parts: Vec<&str> = param.splitn(2, ":::").collect();
            if parts.len() == 2 {
                let path = Path::new(root).join(parts[0]);
                let content_parts: Vec<&str> = parts[1].splitn(2, '\n').collect();
                if content_parts.len() == 2 {
                    let old_content = content_parts[0].trim();
                    let new_content = content_parts[1].trim();
                    apply_delta(&path, old_content, new_content)
                } else {
                    "Error: Invalid delta format".to_string()
                }
            } else {
                "Error: Invalid write_file_delta format".to_string()
            }
        }
        "execute_command" => {
            let output = Command::new("sh")
                .arg("-c")
                .arg(param)
                .current_dir(root)
                .output()
                .unwrap();

            format!(
                "stdout:\n{}\nstderr:\n{}\nexit_code: {}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr),
                output.status.code().unwrap_or(-1)
            )
        }
        _ => {
            String::new()
        }
    }
}

fn apply_delta(path: &Path, old_content: &str, new_content: &str) -> String {
    let existing_content = match fs::read_to_string(path) {
        Ok(content) => content,
        Err(_) => {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).ok();
            }
            return match fs::write(path, new_content) {
                Ok(_) => format!("Created new file {}", path.display()),
                Err(e) => format!("Error creating file: {}", e),
            };
        }
    };

    if old_content.is_empty() {
        return match fs::write(path, new_content) {
            Ok(_) => format!("Replaced entire file {}", path.display()),
            Err(e) => format!("Error writing file: {}", e),
        };
    }

    if let Some(pos) = existing_content.find(old_content) {
        let mut new_file_content = String::new();
        new_file_content.push_str(&existing_content[..pos]);
        new_file_content.push_str(new_content);
        new_file_content.push_str(&existing_content[pos + old_content.len()..]);

        match fs::write(path, new_file_content) {
            Ok(_) => format!("Applied delta to {}", path.display()),
            Err(e) => format!("Error applying delta: {}", e),
        }
    } else {
        format!(
            "Error: Could not find the specified content in {}",
            path.display()
        )
    }
}