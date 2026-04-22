use chrono::{Local, NaiveDate};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct MemoryHit {
    pub file: PathBuf,
    pub line: usize,
    pub content: String,
}

#[derive(Debug, Clone)]
pub struct AgentMemory {
    memory_dir: PathBuf,
}

impl AgentMemory {
    pub fn new(memory_dir: impl Into<PathBuf>) -> Self {
        Self {
            memory_dir: memory_dir.into(),
        }
    }

    pub fn memory_dir(&self) -> &Path {
        &self.memory_dir
    }

    pub fn date_file_path(&self, date: NaiveDate) -> PathBuf {
        self.memory_dir
            .join(format!("{}.md", date.format("%Y-%m-%d")))
    }

    pub fn today_file_path(&self) -> PathBuf {
        self.date_file_path(Local::now().date_naive())
    }

    pub fn add_memory(&self, content: &str) -> anyhow::Result<PathBuf> {
        std::fs::create_dir_all(&self.memory_dir)?;
        let trimmed = content.trim();
        if trimmed.is_empty() {
            anyhow::bail!("memory content cannot be empty");
        }

        let file_path = self.today_file_path();
        let now = Local::now();
        let entry = format!("- [{}] {}\n", now.format("%H:%M:%S"), trimmed);

        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&file_path)?;
        use std::io::Write;
        file.write_all(entry.as_bytes())?;

        Ok(file_path)
    }

    pub fn read_memory_for_date(&self, date: NaiveDate) -> anyhow::Result<String> {
        let file_path = self.date_file_path(date);
        if !file_path.is_file() {
            return Ok(String::new());
        }
        Ok(std::fs::read_to_string(file_path)?)
    }

    pub fn read_memory_by_str_date(&self, date: Option<&str>) -> anyhow::Result<(String, String)> {
        let target_date = match date {
            Some(d) => NaiveDate::parse_from_str(d, "%Y-%m-%d")
                .map_err(|e| anyhow::anyhow!("invalid date format '{d}', expected yyyy-MM-dd: {e}"))?,
            None => Local::now().date_naive(),
        };
        let content = self.read_memory_for_date(target_date)?;
        Ok((target_date.format("%Y-%m-%d").to_string(), content))
    }

    pub fn query_memory(&self, query: &str, limit: usize) -> anyhow::Result<Vec<MemoryHit>> {
        let mut hits = Vec::new();
        let query = query.trim();
        if query.is_empty() {
            return Ok(hits);
        }
        if !self.memory_dir.is_dir() {
            return Ok(hits);
        }

        let query_lower = query.to_lowercase();
        let mut files: Vec<PathBuf> = std::fs::read_dir(&self.memory_dir)?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("md"))
            .collect();
        files.sort();
        files.reverse();

        for file in files {
            let content = std::fs::read_to_string(&file)?;
            for (idx, line) in content.lines().enumerate() {
                if line.to_lowercase().contains(&query_lower) {
                    hits.push(MemoryHit {
                        file: file.clone(),
                        line: idx + 1,
                        content: line.to_string(),
                    });
                    if hits.len() >= limit {
                        return Ok(hits);
                    }
                }
            }
        }
        Ok(hits)
    }
}
