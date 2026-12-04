//! File-based skills.
//!
//! Skills live in `.vibe/skills/<name>/SKILL.md`. Only the index is injected into
//! the system prompt; the body is loaded on demand by a tool.

use crate::frontmatter;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub when_to_use: String,
    pub body: String,
    pub path: PathBuf,
}

#[derive(Debug, Clone, Default)]
pub struct SkillSet {
    skills: Vec<Skill>,
    warnings: Vec<String>,
}

const MAX_SKILL_BODY: usize = 50_000;
const MAX_INDEX: usize = 40;

impl SkillSet {
    pub fn load(dir: &Path) -> Self {
        let mut set = SkillSet::default();
        let Ok(entries) = fs::read_dir(dir) else {
            return set;
        };

        let mut paths: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path().join("SKILL.md"))
            .filter(|path| path.is_file())
            .collect();
        paths.sort();

        for path in paths {
            match load_one(&path) {
                Ok(skill) => {
                    if set
                        .skills
                        .iter()
                        .any(|existing| existing.name == skill.name)
                    {
                        set.warnings.push(format!(
                            "duplicate skill `{}` skipped ({})",
                            skill.name,
                            path.display()
                        ));
                    } else {
                        set.skills.push(skill);
                    }
                }
                Err(error) => set.warnings.push(format!("{}: {error}", path.display())),
            }
        }

        set.skills.sort_by(|left, right| left.name.cmp(&right.name));
        set
    }

    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    pub fn names(&self) -> Vec<&str> {
        self.skills
            .iter()
            .map(|skill| skill.name.as_str())
            .collect()
    }

    pub fn get(&self, name: &str) -> Option<&Skill> {
        self.skills.iter().find(|skill| skill.name == name)
    }

    pub fn load_body(&self, name: &str) -> Result<&str, String> {
        self.get(name)
            .map(|skill| skill.body.as_str())
            .ok_or_else(|| {
                format!(
                    "unknown skill: {name} (available: {})",
                    self.names().join(", ")
                )
            })
    }

    /// Compact index injected into the system prompt.
    pub fn index(&self) -> String {
        if self.skills.is_empty() {
            return String::new();
        }
        let mut output = String::from("Skills (load with the load_skill tool):\n");
        for skill in self.skills.iter().take(MAX_INDEX) {
            output.push_str(&format!("- {}: {}\n", skill.name, skill.description));
        }
        if self.skills.len() > MAX_INDEX {
            output.push_str(&format!(
                "({} more skills not shown)\n",
                self.skills.len() - MAX_INDEX
            ));
        }
        output
    }

    pub fn list(&self) -> String {
        if self.skills.is_empty() {
            return "no skills".to_string();
        }
        self.skills
            .iter()
            .map(|skill| {
                format!(
                    "{} — {} ({})",
                    skill.name,
                    skill.description,
                    skill.path.display()
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

fn load_one(path: &Path) -> Result<Skill, String> {
    let text = fs::read_to_string(path).map_err(|error| error.to_string())?;
    let parsed = frontmatter::parse(&text).ok_or_else(|| "missing frontmatter".to_string())?;

    let name = parsed
        .fields
        .get("name")
        .cloned()
        .ok_or_else(|| "missing `name`".to_string())?;
    if !name.chars().all(|character| {
        character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-'
    }) {
        return Err(format!("invalid skill name `{name}`"));
    }
    let description = parsed
        .fields
        .get("description")
        .cloned()
        .ok_or_else(|| "missing `description`".to_string())?;
    if description.chars().count() > 200 {
        return Err("description is longer than 200 characters".to_string());
    }
    if parsed.body.chars().count() > MAX_SKILL_BODY {
        return Err("skill body is too large".to_string());
    }

    Ok(Skill {
        name,
        description,
        when_to_use: parsed
            .fields
            .get("when_to_use")
            .cloned()
            .unwrap_or_default(),
        body: parsed.body,
        path: path.to_path_buf(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "vibe-skills-{name}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_skill(root: &Path, folder: &str, name: &str, body: &str) {
        let dir = root.join(folder);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: test skill\n---\n{body}"),
        )
        .unwrap();
    }

    #[test]
    fn discovers_and_indexes() {
        let root = temp("index");
        write_skill(&root, "a", "alpha", "body a");
        let set = SkillSet::load(&root);
        assert_eq!(set.names(), vec!["alpha"]);
        assert!(set.index().contains("alpha: test skill"));
    }

    #[test]
    fn loads_body_without_frontmatter() {
        let root = temp("body");
        write_skill(&root, "a", "alpha", "# Steps\n");
        let set = SkillSet::load(&root);
        assert_eq!(set.load_body("alpha").unwrap().trim(), "# Steps");
    }

    #[test]
    fn duplicate_names_first_wins() {
        let root = temp("dup");
        write_skill(&root, "a", "same", "one");
        write_skill(&root, "b", "same", "two");
        let set = SkillSet::load(&root);
        assert_eq!(set.names(), vec!["same"]);
        assert_eq!(set.load_body("same").unwrap().trim(), "one");
    }

    #[test]
    fn rejects_missing_description() {
        let root = temp("nodesc");
        let dir = root.join("x");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("SKILL.md"), "---\nname: x\n---\nbody").unwrap();
        let set = SkillSet::load(&root);
        assert!(set.names().is_empty());
        assert!(!set.warnings().is_empty());
    }

    #[test]
    fn caps_index_size() {
        let root = temp("cap");
        for index in 0..45 {
            write_skill(&root, &format!("s{index}"), &format!("skill-{index}"), "x");
        }
        let set = SkillSet::load(&root);
        assert!(set.index().contains("more skills not shown"));
    }
}
