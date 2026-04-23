use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::config::{AbsolutePathBuf, AppConfig};

#[derive(Debug, Clone)]
pub struct SkillConfig {
    /// Path-based selector.
    pub path: Option<AbsolutePathBuf>,
    pub name: String,
}

impl SkillConfig {
    pub fn load_skill_configs(config: AppConfig) -> Vec<SkillConfig> {
        let skill_root = resolve_skill_root(&config);
        let mut configs = Vec::new();

        let entries = match std::fs::read_dir(&skill_root) {
            Ok(entries) => entries,
            Err(_) => return configs,
        };

        for entry in entries.flatten() {
            let skill_dir = entry.path();
            if !skill_dir.is_dir() {
                continue;
            }
            if !skill_dir.join("SKILL.md").is_file() {
                continue;
            }

            let abs_skill_dir = if skill_dir.is_absolute() {
                skill_dir
            } else {
                match std::env::current_dir() {
                    Ok(cwd) => cwd.join(skill_dir),
                    Err(_) => continue,
                }
            };

            let absolute = match AbsolutePathBuf::new(abs_skill_dir) {
                Ok(path) => path,
                Err(_) => continue,
            };

            if let Ok(skill_config) = parse_skll_config(&absolute) {
                configs.push(skill_config);
            }
        }

        configs.sort_by(|a, b| a.name.cmp(&b.name));
        configs
    }
}

/**
 * 给定Skill目录的全路径，解析SKILL.md文件，返回SkillConfig结构体
 */
pub fn parse_skll_config(path: &AbsolutePathBuf) -> anyhow::Result<SkillConfig> {
    let skill_md_path = path.as_path().join("SKILL.md");
    let _content = std::fs::read_to_string(&skill_md_path)?;

    let name = path
        .as_path()
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| anyhow::anyhow!("invalid skill directory name: {}", path.as_path().display()))?
        .to_string();

    Ok(SkillConfig {
        path: Some(path.clone()),
        name,
    })
}

pub struct SkillDefine {
    pub name: String,
    pub description: String,
    pub content: String,
}

impl SkillDefine {
    pub fn from_config(app_config: &AppConfig, config: &SkillConfig) -> anyhow::Result<Self> {
        let skill_path = if let Some(path) = &config.path {
            path.as_path().to_path_buf()
        } else {
            resolve_skill_root(app_config).join(&config.name)
        };
        let skill_md_path = skill_path.join("SKILL.md");
        let content = std::fs::read_to_string(&skill_md_path)?;
        let metadata = extract_skill_metadata(&content)?;

        Ok(Self {
            name: metadata.name,
            description: metadata.description,
            content,
        })
    }
}

fn resolve_skill_root(config: &AppConfig) -> PathBuf {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let configured = if config.skill_dir.as_os_str().is_empty() {
        PathBuf::from("skills")
    } else {
        config.skill_dir.clone()
    };

    if configured.is_absolute() {
        configured
    } else {
        cwd.join(configured)
    }
}

#[derive(Debug, serde::Deserialize)]
struct SkillFrontmatter {
    name: String,
    description: String,
}

fn extract_skill_metadata(content: &str) -> anyhow::Result<SkillFrontmatter> {
    let mut lines = content.lines();
    if lines.next().map(str::trim) != Some("---") {
        anyhow::bail!("invalid SKILL.md: missing frontmatter start delimiter '---'");
    }

    let mut yaml_lines: Vec<&str> = Vec::new();
    let mut closed = false;
    for line in lines {
        if line.trim() == "---" {
            closed = true;
            break;
        }
        yaml_lines.push(line);
    }

    if !closed {
        anyhow::bail!("invalid SKILL.md: missing frontmatter end delimiter '---'");
    }

    if yaml_lines.is_empty() {
        anyhow::bail!("invalid SKILL.md: frontmatter is empty");
    }

    let metadata: SkillFrontmatter = serde_yaml::from_str(&yaml_lines.join("\n"))
        .map_err(|e| anyhow::anyhow!("invalid SKILL.md frontmatter yaml: {e}"))?;

    if metadata.name.trim().is_empty() {
        anyhow::bail!("invalid SKILL.md: frontmatter field 'name' cannot be empty");
    }
    if metadata.description.trim().is_empty() {
        anyhow::bail!("invalid SKILL.md: frontmatter field 'description' cannot be empty");
    }

    Ok(metadata)
}

// Skill 下载助手 从github下载等
pub struct SkillDownloadHelper;

impl SkillDownloadHelper {
    pub fn download_skill(source: &str, target_root: &Path) -> anyhow::Result<SkillConfig> {
        let mut skills = Self::download_skills(source, target_root)?;
        if skills.is_empty() {
            anyhow::bail!("no skill found from source: {}", source);
        }
        Ok(skills.remove(0))
    }

    pub fn download_skills(source: &str, target_root: &Path) -> anyhow::Result<Vec<SkillConfig>> {
        std::fs::create_dir_all(target_root)?;

        let source_path = PathBuf::from(source);
        if source_path.exists() {
            return Self::install_from_local_path(&source_path, target_root, None);
        }

        Self::install_from_git(source, target_root)
    }

    fn install_from_local_path(
        source_path: &Path,
        target_root: &Path,
        fallback_root_name: Option<&str>,
    ) -> anyhow::Result<Vec<SkillConfig>> {
        let skill_dirs = find_skill_dirs(source_path)?;
        let mut installed = Vec::new();

        for skill_dir in skill_dirs {
            let fallback_name = if skill_dir == source_path {
                fallback_root_name
            } else {
                None
            };
            let name = resolve_install_skill_name(&skill_dir, fallback_name)?;
            let target_dir = target_root.join(&name);
            copy_dir_all(&skill_dir, &target_dir)?;

            let abs_target = to_absolute_pathbuf(&target_dir)?;
            installed.push(parse_skll_config(&abs_target)?);
        }

        installed.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(installed)
    }

    fn install_from_git(source: &str, target_root: &Path) -> anyhow::Result<Vec<SkillConfig>> {
        let repo_name = repo_name_from_source(source);
        let temp_root = std::env::temp_dir().join(format!(
            "skill-download-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        std::fs::create_dir_all(&temp_root)?;
        let clone_dir = temp_root.join("repo");

        // 必须接管 stdio：继承 ratatui 的 stdout/stderr 会把 clone 进度刷进 TUI。
        let output = Command::new("git")
            .arg("clone")
            .arg("--depth")
            .arg("1")
            .arg(source)
            .arg(&clone_dir)
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()?;

        if !output.status.success() {
            let _ = std::fs::remove_dir_all(&temp_root);
            let stderr = String::from_utf8_lossy(&output.stderr);
            let msg = stderr.trim();
            if msg.is_empty() {
                anyhow::bail!("git clone failed: {source}");
            }
            anyhow::bail!("git clone failed: {source}\n{msg}");
        }

        let result = Self::install_from_local_path(&clone_dir, target_root, Some(&repo_name));
        let _ = std::fs::remove_dir_all(&temp_root);
        result
    }
}

fn resolve_install_skill_name(skill_dir: &Path, fallback_name: Option<&str>) -> anyhow::Result<String> {
    let fallback = skill_dir
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| anyhow::anyhow!("invalid skill directory: {}", skill_dir.display()))?
        .to_string();
    let fallback = fallback_name.unwrap_or(&fallback).to_string();

    let skill_md = skill_dir.join("SKILL.md");
    if !skill_md.is_file() {
        return Ok(fallback);
    }

    let content = std::fs::read_to_string(&skill_md)?;
    let name = extract_skill_metadata(&content)
        .map(|m| m.name)
        .unwrap_or(fallback);

    if name.trim().is_empty() {
        anyhow::bail!("invalid SKILL.md: frontmatter field 'name' cannot be empty");
    }

    Ok(name)
}

fn repo_name_from_source(source: &str) -> String {
    let cleaned = source.trim_end_matches('/').trim_end_matches(".git");
    cleaned
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("skill")
        .to_string()
}

fn to_absolute_pathbuf(path: &Path) -> anyhow::Result<AbsolutePathBuf> {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    AbsolutePathBuf::new(abs).map_err(anyhow::Error::msg)
}

fn find_skill_dirs(root: &Path) -> anyhow::Result<Vec<PathBuf>> {
    if root.is_dir() && root.join("SKILL.md").is_file() {
        return Ok(vec![root.to_path_buf()]);
    }
    if !root.is_dir() {
        anyhow::bail!("source path is not a directory: {}", root.display());
    }

    let skill_root = if root.join("skills").is_dir() {
        root.join("skills")
    } else {
        root.to_path_buf()
    };

    let mut candidates = Vec::new();
    for entry in std::fs::read_dir(&skill_root)?.flatten() {
        let p = entry.path();
        if p.is_dir() && p.join("SKILL.md").is_file() {
            candidates.push(p);
        }
    }

    if candidates.is_empty() {
        anyhow::bail!("no skill directory found under: {}", skill_root.display());
    }
    Ok(candidates)
}

fn copy_dir_all(src: &Path, dst: &Path) -> anyhow::Result<()> {
    if dst.exists() {
        std::fs::remove_dir_all(dst)?;
    }
    std::fs::create_dir_all(dst)?;

    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_all(&from, &to)?;
        } else {
            std::fs::copy(&from, &to)?;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{LLMConfig, LLMProvider};
    use std::fs;
    use std::path::Path;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn create_temp_dir(prefix: &str) -> PathBuf {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time should be after UNIX_EPOCH")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{now}", std::process::id()));
        fs::create_dir_all(&dir).expect("failed to create temp directory");
        dir
    }

    fn write_skill(root: &Path, name: &str, content: &str) -> PathBuf {
        let dir = root.join(name);
        fs::create_dir_all(&dir).expect("failed to create skill directory");
        fs::write(dir.join("SKILL.md"), content).expect("failed to write SKILL.md");
        dir
    }

    fn test_app_config(skill_dir: PathBuf) -> AppConfig {
        AppConfig {
            skill_dir,
            memory_dir: PathBuf::from("./memory"),
            llm_provider: LLMProvider::OpenAI,
            llm_config: LLMConfig {
                api_key: None,
                base_url: "https://example.com/v1".to_string(),
                chat_model: "gpt-test".to_string(),
            },
        }
    }

    #[test]
    fn parse_skill_config_should_use_directory_name_as_skill_name() {
        let root = create_temp_dir("skill-parse-test");
        let skill_dir = write_skill(&root, "pdf", "# PDF skill\ncontent");
        let abs = AbsolutePathBuf::new(skill_dir.clone()).expect("expected absolute skill path");

        let parsed = parse_skll_config(&abs).expect("parse should succeed");
        assert_eq!(parsed.name, "pdf");
        assert!(parsed.path.is_some());
        assert_eq!(
            parsed.path.expect("path should exist").as_path(),
            skill_dir.as_path()
        );

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn load_skill_configs_should_scan_skills_root_and_sort_by_name() {
        let root = create_temp_dir("skill-load-test");
        write_skill(&root, "word", "# Word skill\nword content");
        write_skill(&root, "pdf", "# PDF skill\npdf content");
        fs::create_dir_all(root.join("search")).expect("failed to create non-skill dir");
        fs::write(root.join("README.md"), "not a skill").expect("failed to write file");

        let app_config = test_app_config(root.clone());
        let configs = SkillConfig::load_skill_configs(app_config);

        let names: Vec<&str> = configs.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, vec!["pdf", "word"]);
        assert!(configs.iter().all(|c| c.path.is_some()));

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn skill_define_from_config_should_require_frontmatter() {
        let root = create_temp_dir("skill-define-test");
        let skill_dir = write_skill(
            &root,
            "search",
            "\n# Search skill\nUse this skill to search quickly.\n",
        );
        let app_config = test_app_config(root.clone());
        let abs = AbsolutePathBuf::new(skill_dir).expect("expected absolute skill path");
        let config = SkillConfig {
            path: Some(abs),
            name: "search".to_string(),
        };

        let result = SkillDefine::from_config(&app_config, &config);
        assert!(result.is_err());
        let err = result.err().expect("missing frontmatter should fail");
        assert!(err.to_string().contains("missing frontmatter start delimiter"));

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn skill_define_from_config_should_prefer_frontmatter_name_and_description() {
        let root = create_temp_dir("skill-frontmatter-test");
        let skill_dir = write_skill(
            &root,
            "pdf",
            r#"---
name: pdf-processing
description: Extract PDF text, fill forms, merge files. Use when handling PDFs.
---

# PDF Processing

## When to use this skill
Use this skill when the user needs to work with PDF files...
"#,
        );
        let app_config = test_app_config(root.clone());
        let abs = AbsolutePathBuf::new(skill_dir).expect("expected absolute skill path");
        let config = SkillConfig {
            path: Some(abs),
            name: "pdf".to_string(),
        };

        let define = SkillDefine::from_config(&app_config, &config).expect("skill define should parse");
        assert_eq!(define.name, "pdf-processing");
        assert_eq!(
            define.description,
            "Extract PDF text, fill forms, merge files. Use when handling PDFs."
        );
        assert!(define.content.contains("# PDF Processing"));

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn skill_download_helper_should_install_from_local_path() {
        let source_root = create_temp_dir("skill-download-source");
        let target_root = create_temp_dir("skill-download-target");
        write_skill(
            &source_root,
            "pdf",
            "# PDF helper\nUse this helper for PDF operations.\n",
        );

        let config = SkillDownloadHelper::download_skill(
            source_root.to_str().expect("valid source path"),
            &target_root,
        )
        .expect("download from local should succeed");

        assert_eq!(config.name, "pdf");
        assert!(target_root.join("pdf").join("SKILL.md").is_file());

        let _ = fs::remove_dir_all(source_root);
        let _ = fs::remove_dir_all(target_root);
    }

    #[test]
    fn skill_download_helper_should_use_frontmatter_name_for_single_skill_root() {
        let source_root = create_temp_dir("skill-download-frontmatter-source");
        let target_root = create_temp_dir("skill-download-frontmatter-target");
        fs::write(
            source_root.join("SKILL.md"),
            r#"---
name: zhangxuefeng-skill
description: test
---

# Skill
"#,
        )
        .expect("failed to write root SKILL.md");

        let config = SkillDownloadHelper::download_skill(
            source_root.to_str().expect("valid source path"),
            &target_root,
        )
        .expect("download from local should succeed");

        assert_eq!(config.name, "zhangxuefeng-skill");
        assert!(target_root.join("zhangxuefeng-skill").join("SKILL.md").is_file());

        let _ = fs::remove_dir_all(source_root);
        let _ = fs::remove_dir_all(target_root);
    }

    #[test]
    fn repo_name_from_source_should_strip_git_suffix() {
        assert_eq!(
            repo_name_from_source("https://github.com/alchaincyf/zhangxuefeng-skill.git"),
            "zhangxuefeng-skill"
        );
        assert_eq!(
            repo_name_from_source("https://github.com/alchaincyf/zhangxuefeng-skill"),
            "zhangxuefeng-skill"
        );
    }

    #[test]
    fn skill_download_helper_should_install_multiple_skills_from_repo_layout() {
        let source_root = create_temp_dir("skill-download-repo-source");
        let skills_root = source_root.join("skills");
        fs::create_dir_all(&skills_root).expect("failed to create skills dir");
        write_skill(&skills_root, "a", "# Skill A\nA content\n");
        write_skill(&skills_root, "b", "# Skill B\nB content\n");
        write_skill(&skills_root, "c", "# Skill C\nC content\n");

        let target_root = create_temp_dir("skill-download-repo-target");
        let configs = SkillDownloadHelper::download_skills(
            source_root.to_str().expect("valid source path"),
            &target_root,
        )
        .expect("download multiple skills should succeed");

        let names: Vec<&str> = configs.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, vec!["a", "b", "c"]);
        assert!(target_root.join("a").join("SKILL.md").is_file());
        assert!(target_root.join("b").join("SKILL.md").is_file());
        assert!(target_root.join("c").join("SKILL.md").is_file());

        let _ = fs::remove_dir_all(source_root);
        let _ = fs::remove_dir_all(target_root);
    }
}
