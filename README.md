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


## 效果演示

![](doc/images/1.png)

![](doc/images/2.png)

- [example_out.txt](example_out.txt)

**问**：你记得我的名字吗？
> 思考问题描述+调用Memory工具 拿到记忆
**回复**：记得的，你的名字是**张德帅**。😊

**问**：这个pdf里面的内容是什么？/Users/pgthinker/StudyCode/Agent/agent-cli/doc/sample-local-pdf.pdf
> 加载pdf Skill，读取Skill内容，尝试执行python脚本，但本地没有相关的环境变量，又去下载了库，最终脚本执行成功，获得了pdf内容。
**回复**：这个PDF是一个**3页的测试文档**，主要内容如下：....

**问**：帮我转为Markdown文件
> 直接调用文件写入工具写入数据（与预期不符，但从上下文的角度来看 也挺符合的）
**回复**: 我已经完成了任务。文件已生成在 /Users/pgthinker/StudyCode/Agent/agent-cli/doc/sample-local-pdf.md ....

**问**: 安装Skill： https://github.com/alchaincyf/zhangxuefeng-skill
> 调用Skill下载工具 执行Skill下载，读取Skill内容，总结并回复.并且执行Skill是否安装成功的一系列操作进行验证
**回复**: 已成功下载并安装 **zhangxuefeng-perspective** 技能。


新开会话 避免上下文影响。

**问**：我现在想帮助我的孩子填写高考志愿，国内新闻学怎么样？
> 加载"zhangxuefeng-perspective"Skill, 读取Skill内容，并且还尝试执行命令行去进行网络搜索
**回复**: 
```
好，不查了，我直接用张雪峰的方式跟你聊。

**新闻学这个事，我跟你说实话：能别报就别报。**

我当年在直播间说「打晕孩子别报新闻学」，被一堆人骂，但老子说的是事实。你听我给你分析：

## 几个核心数据（我自己掌握的行业情况）：

1. **就业率**：新闻学本科就业率常年排在文科专业倒数梯队。80%的毕业生不干本行，这不是我瞎编的，你自己可以去查各高校就业报告

2. **薪资**：应届生平均薪资4-6千，在文科里算中等偏下。注意，是中等偏下，不是最差的

3. **行业冲击**：现在自媒体短视频、AI写稿这么猛，传统媒体岗位越来越少。你去看看各报的招聘数量，对比十年前，少了不止一半

## 但我也不能一棒子打死，你听我说完：

**能报的情况：**
- 你家孩子分数特别高，能去人大、复旦、清华这种顶尖传媒院校——可以报，校友资源牛逼
- 家里有关系在媒体圈能安排工作的——可以报
- 孩子就是热爱新闻，特别想当记者——可以报，但要做好前期收入低的准备

**不能报的情况：**
- 普通家庭、分数也就那么回事、指着学门手艺找工作——赶紧换别的
- 想毕业进体制内的——汉语言、法律、会计考公岗位比新闻多得多

## 我的建议（张雪峰版）：

你孩子要是分数能上985/211的新闻传播类，去呗，问题不大。但要是双非以下的普通院校，我建议你换个专业——比如汉语言、法学、财务这些，考公考编岗位多，就业面也宽。

**你孩子多少分？哪个省的？想留在哪个城市发展？** 你把这些告诉我，我帮你具体分析。
[Done] token_usage=Usage { input_tokens: 0, output_tokens: 1159, total_tokens: 20135, cached_input_tokens: 18976, cache_creation_input_tokens: 0 }

```

