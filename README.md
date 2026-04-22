# agent-cli

一个基于 Rust + `rig-core` 的交互式 Agent CLI，用于学习「大模型对话 + 工具调用 + 技能系统 + 记忆系统」的最小可运行实现。

## 项目简介

`agent-cli` 提供一个终端 REPL（交互循环）：

- 读取 `config.yaml` 初始化模型提供方与模型参数
- 加载系统提示词模板（`AGENT_PROMPT.txt` 或兼容 `AGETNT_PROMPT.txt`）
- 启动本地工具服务器，把文件、命令、记忆、技能等能力暴露给模型
- 支持流式输出文本、思考片段与工具调用结果

目标是“代码足够小、结构清晰、方便二次改造”，适合作为你自己的 Agent 框架起点。

## 核心能力

- **交互式对话**：命令行输入问题，流式返回模型输出
- **多模型接入**：支持 `OpenAI` 与 `Anthropic`（通过 `llm_provider` 切换）
- **工具调用**：
  - 文件工具：`read_file`、`create_file`、`write_file`、`append_file`
  - 命令工具：`run_command`
  - 记忆工具：`add_memory`、`query_memory`、`read_memory`
  - 技能工具：`get_skill`、`list_skill_configs`、`download_skill`
- **技能系统**：自动扫描 `skills/*/SKILL.md`，读取 frontmatter 中的名称与描述，**可自动从Github下载Skill**
- **记忆系统**：按日期写入 `memory/YYYY-MM-DD.md`，并支持关键词检索

## 目录结构

```text
agent-cli/
├── src/
│   ├── main.rs           # 程序入口、REPL、流式输出处理
│   ├── config.rs         # 配置结构体与加载逻辑
│   ├── memory.rs         # 记忆读写与检索核心逻辑
│   ├── skill.rs          # 技能扫描、解析、下载
│   └── tools/            # 各类工具定义与注册
├── skills/               # 本地技能目录（每个技能包含 SKILL.md）
├── memory/               # 持久记忆目录
├── config.yaml           # 运行配置
└── AGENT_PROMPT.txt      # 系统提示词模板（可自定义）
```

## 快速开始

### 1) 环境准备

- 安装 Rust（建议 stable）
- 准备好可用的模型 API Key（OpenAI 或 Anthropic）

### 2) 配置 `config.yaml`

可参考以下模板（请替换为你自己的值）：

```yaml
skill_dir: ./skills
memory_dir: ./memory
llm_provider: openai
llm_config:
  api_key: ${YOUR_API_KEY}
  base_url: https://api.openai.com/v1
  chat_model: gpt-4o-mini
  sys_prompt: ./AGENT_PROMPT.txt
```

说明：

- `llm_provider`：`openai` 或 `anthropic`
- `api_key` 可留空，程序会尝试读取环境变量：
  - OpenAI：`OPENAI_API_KEY`
  - Anthropic：`ANTHROPIC_API_KEY`
- `sys_prompt` 不填时，会按顺序查找 `AGENT_PROMPT.txt`

### 3) 运行

```bash
cargo run
```

启动后：

- 输入普通文本即可对话
- 输入 `/exit` 或 `/quit` 退出

## 常见开发命令

```bash
cargo check
cargo test
cargo run
```

## 适合扩展的方向

- 增加更多工具（如 HTTP、数据库、浏览器自动化）
- 给 `run_command` 增加命令白名单/沙箱策略
- 优化记忆检索（向量检索、标签索引）
- 增强技能安装来源（私有仓库、版本锁定、签名校验）

## 注意事项

- 当前 `CommandTool`（`run_command`）未做权限控制或命令级隔离，模型可执行任意 shell 命令，存在安全风险。
- 请勿在生产环境、重要主机或高权限账号下直接使用当前版本。
- 建议至少增加白名单、工作目录限制、超时控制与沙箱隔离后再用于敏感场景。

## 说明

本项目当前以“学习和验证 Agent 架构”为主，优先可读性与可改造性，而不是生产级完备性。