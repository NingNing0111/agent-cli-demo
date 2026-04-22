use serde::Deserialize;
use std::path::{Path, PathBuf};



#[derive(Debug, Deserialize, Clone)]
pub struct AppConfig {
    pub skill_dir: PathBuf,
    #[serde(default = "default_memory_dir")]
    pub memory_dir: PathBuf,
    pub llm_provider: LLMProvider,
    pub llm_config: LLMConfig,
}

impl AppConfig {
    pub fn from_yaml_file(path: impl AsRef<Path>) -> anyhow::Result<Self> {
        let path = path.as_ref();
        let content = std::fs::read_to_string(path)
            .map_err(|e| anyhow::anyhow!("failed to read config file {}: {e}", path.display()))?;
        let config: Self = serde_yaml::from_str(&content)
            .map_err(|e| anyhow::anyhow!("failed to parse yaml config {}: {e}", path.display()))?;
        Ok(config)
    }

    pub fn to_runtime_config(self) -> Config {
        Config {
            skill_dir: self.skill_dir,
            llm_provider: self.llm_provider,
            llm_config: self.llm_config,
            sys_prompt: None,
            memory_dir: self.memory_dir,
        }
    }
}

fn default_memory_dir() -> PathBuf {
    PathBuf::from("./memory")
}

#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "lowercase")]
pub enum LLMProvider {
    OpenAI,
    Anthropic,
}

#[derive(Debug, Deserialize, Clone)]
pub struct LLMConfig {
    pub api_key: Option<String>,
    pub base_url: String,
    pub chat_model: String,
}

impl LLMConfig {
    pub fn new(
        api_key: Option<String>,
        base_url: impl Into<String>,
        chat_model: impl Into<String>,
    ) -> Self {
        Self {
            api_key,
            base_url: base_url.into(),
            chat_model: chat_model.into(),
        }
    }

    pub fn with_api_key(mut self, api_key: impl Into<String>) -> Self {
        self.api_key = Some(api_key.into());
        self
    }
}

impl Default for LLMConfig {
    fn default() -> Self {
        Self {
            api_key: None,
            base_url: "https://api.openai.com/v1".to_string(),
            chat_model: "gpt-4o-mini".to_string(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Config {
    pub skill_dir: PathBuf,
    pub llm_provider: LLMProvider,
    pub llm_config: LLMConfig,
    pub sys_prompt: Option<PathBuf>,
    pub memory_dir: PathBuf,
}

impl Config {
    pub fn new(skill_dir: PathBuf, llm_provider: LLMProvider, llm_config: LLMConfig) -> Self {
        Self {
            skill_dir,
            llm_provider,
            llm_config,
            sys_prompt: None,
            memory_dir: PathBuf::from("./memory"),
        }
    }
    /// 创建一个使用默认 LLMConfig 的配置
    pub fn with_default_llm(skill_dir: PathBuf, llm_provider: LLMProvider) -> Self {
        Self {
            skill_dir,
            llm_provider,
            llm_config: LLMConfig::default(),
            sys_prompt: None,
            memory_dir: PathBuf::from("./memory"),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            skill_dir: PathBuf::from("./skills"),
            llm_provider: LLMProvider::OpenAI,
            llm_config: LLMConfig::default(),
            sys_prompt: None,
            memory_dir: PathBuf::from("./memory"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct AbsolutePathBuf(PathBuf);

impl AbsolutePathBuf {
    /// 直接创建（要求传入已经是绝对路径）
    pub fn new(path: PathBuf) -> Result<Self, String> {
        if path.is_absolute() {
            Ok(Self(path))
        } else {
            Err(format!("Path is not absolute: {:?}", path))
        }
    }

    /// 给定一个路径 + 基准路径，返回绝对路径
    pub fn from_relative<P: AsRef<Path>, B: AsRef<Path>>(path: P, base: B) -> Result<Self, String> {
        let path = path.as_ref();

        let abs = if path.is_absolute() {
            path.to_path_buf()
        } else {
            base.as_ref().join(path)
        };

        Ok(Self(abs))
    }

    /// 自动 canonicalize（推荐：消除 ../ 等）
    pub fn canonicalize<P: AsRef<Path>>(path: P) -> Result<Self, std::io::Error> {
        let abs = std::fs::canonicalize(path)?;
        Ok(Self(abs))
    }

    /// 获取内部 PathBuf
    pub fn as_path(&self) -> &Path {
        &self.0
    }

    pub fn into_inner(self) -> PathBuf {
        self.0
    }
}
