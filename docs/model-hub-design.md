# Holm Model Hub：多渠道模型获取与配置体验升级设计方案

- **状态**：Design v2（已吸收独立只读审查全部 5 项 P0 / 7 项 P1 / 4 项 P2 修复）— 待并行开发实施
- **上位文档**：[phase-1-design.md](./phase-1-design.md)（v3）
- **适用范围**：`holm-core`（新增 `crates/holm-model-hub` + `crates/holm-ffi` 扩展）与 Apple 同源双端（`HolmKit` + `HolmApp` iOS 18+ / macOS 15+）
- **架构铁律**：**Rust 零 `tokio` / 零 `reqwest` / 零跨 FFI 异步回调**；所有网络探测、模型列表拉取、延迟测速与对话推理一律由 Swift 原生 `async/await URLSession` 驱动，Rust 保持纯同步确定性计算。

## 模型选择与兼容性约定

首次启动只发现候选渠道和模型，不创建当前配置，也不选中列表首项。所有 Preset 的 `default_model_id` 保留为空字符串，目录中的模型仍正常展示。添加渠道、导入环境变量或刷新列表不会预填模型；真实推理和连接测试都要求先明确选择或输入模型 ID。免 Key Demo 使用本地脚本，可独立运行。

设置页按「已保存配置 → 自动发现 → 添加／编辑渠道 → 高级设置」展示，底部固定显示状态与「保存并启用」。点击已保存配置的名称只编辑，点击「启用」才切换；发现渠道先填入草稿，表单修改在保存后生效。主窗口与 Shaper 中的模型快捷切换仍在明确点击后立即持久化。

重启恢复已有的有效 `activeProfileId` 和模型 ID。删除当前配置、读取到空或失效的当前配置 ID、模型暂时不可用时，均不启用其他配置或模型。服务端拒绝已选模型时显示重新选择的提示，并保留该选择供用户处理。

旧版 UserDefaults 未保存模型 ID、空字符串或仅存在旧密钥的情况，迁移为未选择。旧版 `model_profiles.json` 和非空 UserDefaults 模型 ID 没有记录用户选择与系统预选的来源；`localDiscovered`、`importedFromEnv` 只说明渠道来源，不能证明模型是系统预选。因此保留这些已有选择（包括 GPT-4.1 和旧默认型号），不按型号或渠道来源批量清除。无效的当前配置引用会归为未选择，其他已保存配置保留，等待用户启用。

---

## 0. 审查修订摘要（v1 → v2）

本版本针对独立只读审查报告提出的 **5 项 P0 阻塞问题**、**7 项 P1 改进项**与 **4 项 P2 建议**完成全量修订：

| 编号 | 原设计缺陷 | v2 确定性修复方案 |
| --- | --- | --- |
| **P0-1** | `SecCodeCopySigningInformation` 误传 `SecCode` 且常量名未对齐 Swift 6 | 先经 `SecCodeCopyStaticCode` 转换 `SecStaticCode`，并使用 `SecCodeSignatureFlags.adhoc.rawValue` 完成 macOS 签名判定（附完整可编译代码） |
| **P0-2** | 先写临时文件再 `chmod 0600` 存在 `0644` 明文窗口；`NSLock` 违反 Swift 6 并发 | 改用 POSIX `open(..., O_WRONLY \| O_CREAT \| O_EXCL, S_IRUSR \| S_IWUSR)` 从 inode 创建锁定 `0600` + `rename` 原子替换；统一采用 Swift 6 `Synchronization.Mutex` |
| **P0-3** | OpenAI 推理模型、Gemini 2.5 思考模型及 Anthropic `4096` token 限制易致 400 / 空响应 / 截断 | OpenAI 推理模型省略 `temperature` 并于探活用 `max_completion_tokens: 256`；Gemini 探活 `maxOutputTokens: 256` 且空系统提示省略 `systemInstruction`/`system`；Anthropic 对话默认 `max_tokens: 8192` |
| **P0-4** | UniFFI 误将 `Record` 用作 `Error`、`FfiLlmParseOutcome` 泛型冲突、枚举大小写不一致 | 拆分为具体 `FfiChatParseOutcome` 与 `FfiModelsParseOutcome` 两个 `#[derive(uniffi::Enum)]`；`ModelHubCoreClient` 显式映射 `openAiCompatible` ↔ `openAICompatible` |
| **P0-5** | WS-B 与 WS-C 存在文件依赖环、`@available deprecated` 会炸掉 `-warnings-as-errors`、测试/脚本归属不清 | 公共桥接类型拆入 WS-B `ModelHubBridgeTypes.swift`；禁止标注 `@available(*, deprecated)`；按 Workstream 精确划分测试文件、`xcframework` 产物与脚本归属 |
| **P1-1~7** | `run-macos.sh` `open` 不传 env、运行中切模撕裂上下文、`LlmHubError`/ATS/`finishReason` 缺失、分页与代理干扰、改配置未清延迟、敏感头落盘、大小写迁移与嗅探误触 | `run-macos.sh` 支持 `open --env`/直启且 env 导入落盘 `SecretStore`；新增 `makeSessionClient()` 快照锁；补齐 `LlmHubError`、`NSAllowsLocalNetworking`、`finishReason`、`?pageSize=1000`/`?limit=1000`、禁代理探测 Session、变更清 `latencyMs`、`sensitiveHeaderAccounts`、大小写映射 + `UserDefaults` 注入、编辑态嗅探隔离与空 Ollama 防护 |
| **P2-1~4** | `localhost`/`127.0.0.1` 未去重、档位关键词误判、Gemini 精选列表、删活跃 Profile 清理 | 补同端口本地地址等价去重；词边界 + `Fast` 优先档位匹配；Gemini 更新为 `gemini-2.5-flash-lite`；删活跃 Profile 自动回退并按引用计数清理密钥 |

---

## 1. 背景与现状痛点

当前 Holm Phase 1 已跑通 BYOK + Shaper Step Loop 闭环，但在真实多端使用与开发狗粮过程中存在 4 类显著体验断层：

1. **“3 个空框”冷启动门槛高**：当前 [`ByokSettingsView.swift`](../apple/HolmApp/Shared/ByokSettingsView.swift) 要求用户手动挑选预设、核对 `Base URL`、手敲纯文本 `Model 名称` 并填入 Key，没有任何本机已有密钥或本地推理服务发现，也缺乏模型动态列表、测活与失败指引。
2. **单协议限制**：当前 [`OpenAICompatibleClient.swift`](../apple/HolmKit/Sources/HolmKit/Bridge/OpenAICompatibleClient.swift) 仅支持 OpenAI `/chat/completions` 单一协议，无法直连 Anthropic Messages（Claude）与 Google Gemini 原生 REST API，也未接入阿里云百炼（DashScope）或 LM Studio。
3. **macOS ad-hoc 签名 Keychain 弹窗轰炸**：当前 [`package-macos-app.sh`](../scripts/package-macos-app.sh) 使用 `codesign --force --deep --sign -` 做 ad-hoc 自签名，而 [`KeychainStore.swift`](../apple/HolmKit/Sources/HolmKit/Bridge/KeychainStore.swift) 无条件访问系统 Keychain，导致每次重编译 CDHash 变化后触发 macOS 反复弹窗或 `-34018`（`errSecMissingEntitlement`）失败。
4. **单配置无快速切换**：[`HolmApp.swift`](../apple/HolmApp/Shared/HolmApp.swift) 仅在 `UserDefaults` 中维护单一 `(preset, baseURL, model)`，用户无法保存多套配置（如日常极速 / 强推理塑形 / 本机 Ollama），也无法在 Shaper 旁 1 秒切换模型。

### 设计目标

1. **三层渐进式来源发现**：本机零配置自动发现（`<500ms`）→ 主流 6 大厂商单框贴 Key 自动嗅探 → 折叠收纳的高级自定义网关。
2. **严格“就绪绿灯”语义**：绝不把未填 Key、未检测到环境变量或本机服务未在线的渠道误标为“已就绪”。
3. **全协议统一与人话诊断**：Rust 统一负责 OpenAI Compatible / Anthropic Messages / Gemini REST 请求构造、响应解析、模型名清洗与错误码映射；Swift 统一负责 `URLSession` 发包与耗时测速。
4. **零弹窗密钥保存**：按签名身份自适应路由至系统 Keychain 或 `0700/0600` 应用私有文件存储（`FileSecretStore`），重编译升级零弹窗保留密钥。
5. **多 Profile + 顶栏 1 秒切模**：顶栏胶囊实时展示活跃模型与就绪态，点击即切，无需重启。

---

## 2. 跨端总体架构与职责切分（坚守零 `tokio` 铁律）

```mermaid
flowchart LR
    subgraph SwiftUI["SwiftUI 薄壳 (HolmApp / HolmKit)"]
        Switcher["ModelQuickSwitcher\n顶栏 1 秒切模胶囊"]
        Settings["ModelHubSettingsView\n三层渐进配置页"]
        ShaperUI["ShaperOverlayView\nStep Loop 驱动面板"]
    end

    subgraph SwiftRuntime["Swift 原生异步与平台层 (HolmKit)"]
        Store["ModelHubStore (@Observable @MainActor)\n多 Profile / 模型缓存 / 就绪态"]
        Discovery["LocalDiscoveryService\nEnv 读取 + <500ms 禁代理并行探测"]
        HttpClient["LlmHttpClient: LlmCompleting & LlmSessionProviding\nURLSession 发包 / ContinuousClock 测速"]
        Secrets["PlatformSecretStore\nKeychainStore 或 0700/0600 FileSecretStore"]
    end

    subgraph RustCore["Rust 纯同步层 (holm-model-hub + holm-ffi)"]
        Presets["Preset 注册表 (6 云端 + 2 本机)"]
        Sniffer["Key 前缀嗅探 & 脱敏掩码"]
        Codec["多协议 Request 构造 & Response 解析\n(OpenAI / Anthropic / Gemini / Ollama)"]
        Clean["模型名清洗 & 档位合并排序"]
        Diag["异构错误体 -> 人话 LlmMappedError"]
    end

    Settings --> Store
    Switcher --> Store
    ShaperUI --> HttpClient
    Store --> Discovery
    Store --> Secrets
    Store --> HttpClient
    Store -- "同步 UniFFI 调用" --> RustCore
    HttpClient -- "build_*_request / parse_*_response" --> RustCore
    HttpClient -- "仅在组装 URLRequest 瞬间读取 Key" --> Secrets
```

### 2.1 Rust vs Swift 边界划分

| 能力域 | 归属层 | 理由与约束 |
| --- | --- | --- |
| 6 大厂商 Preset 元数据、URL、精选推荐模型列表 | **Rust** (`holm-model-hub`) | 确定性静态真源，未来 Android Compose 壳层可直接复用 |
| API Key 前缀嗅探（`sk-ant-`/`AIza`/`sk-or-`/`sk-`）与掩码（`sk-...9a2f`） | **Rust** (`holm-model-hub`) | 纯字符串规则，零状态、易做确定性单测 |
| 多协议请求 JSON 构造（对话、拉取模型、最小探活，含推理/思考适配） | **Rust** (`holm-model-hub`) | 消除 Swift 散乱 JSON 拼接；返回 `LlmHttpRequestSpec`（不含明文 Key） |
| 多协议响应解析（Chat、`GET /models`、Ollama `/api/tags`） | **Rust** (`holm-model-hub`) | 统一处理 OpenAI / Anthropic / Gemini / Ollama 异构结构与 `finishReason` |
| 模型名清洗 `clean_display_model_name`、词边界档位推断、合并去重排序 | **Rust** (`holm-model-hub`) | 规则统一，跨端展示一致 |
| HTTP 状态码与异构错误 JSON -> 中/英文可读诊断 `LlmMappedError` | **Rust** (`holm-model-hub`) | 统一错误分类与操作指引，绝不泄漏原始 JSON 给用户 |
| `<500ms` 本机 Env 扫描与 `127.0.0.1` 禁代理 Ollama / LM Studio 探活 | **Swift** (`LocalDiscoveryService`) | 需访问进程 `ProcessInfo.environment` 与异步隔离 `URLSession` |
| `URLSession` 异步发包、会话快照绑定、取消与 `ContinuousClock` 测速 | **Swift** (`LlmHttpClient`) | 遵循 Holm 铁律：零 `tokio`、原生 Swift `Task` 取消 |
| 签名环境判定（`SecCodeCopyStaticCode` + `SecCodeCopySigningInformation`）与密钥存储 | **Swift** (`PlatformSecretStore`) | Apple 平台安全 API 与 POSIX `0700/0600` 原子文件操作 |
| 多 Profile 持久化、老配置大小写映射迁移、5 分钟内存缓存、顶栏胶囊与三层 UI | **Swift** (`ModelHubStore` & Views) | 原生状态驱动 `@Observable` 渲染与 SwiftUI 交互 |

### 2.2 密钥零跨 FFI 注入原则

为最小化密钥暴露面：
- **请求构造不传明文 Key**：Rust `build_chat_request` / `build_models_request` / `build_probe_request` 返回 `LlmHttpRequestSpec`，其中的鉴权要求通过结构化枚举 `AuthInjection { None, BearerAuthorization, XApiKey, XGoogApiKey }` 描述，**而非拼接在 URL Query 或 Rust 请求体里**（特别地，Gemini 使用 `x-goog-api-key` 请求头而非 `?key=` Query 参数，避免密钥落入网络代理日志或异常 URL 描述中）。
- Swift `LlmHttpClient` 仅在构建 `URLRequest` 的瞬间向 `SecretStore` 读取密钥并写入对应 HTTP Header（以及从 `SecretStore` 读取可选 `sensitiveHeaderAccounts`）。
- 仅当用户主动执行「Key 嗅探」或「生成脱敏掩码」时，向纯同步 Rust 函数传入瞬时字符串，Rust 立即返回分类结果或 `sk-...xxxx` 掩码且**不在任何结构体、Session 或日志中驻留原始 Key**。

---

## 3. 三层渐进式来源发现与严格就绪模型

### 3.1 Layer 1：macOS 零配置后台自动发现（`<500ms` 非阻塞）

在 `HolmAppModel.bootstrapAndLoad()` 启动后通过异步后台任务执行（**严禁 `await` 阻塞首屏岛屿加载**），同时在用户打开 Model Hub 设置页时按需触发静默刷新。

#### 3.1.1 本机环境变量扫描（仅 macOS）
- 扫描白名单（精确 6 个变量）：
  1. `OPENAI_API_KEY` → 映射预设 `openai`
  2. `ANTHROPIC_API_KEY` → 映射预设 `anthropic`
  3. `GEMINI_API_KEY` → 映射预设 `gemini`
  4. `DEEPSEEK_API_KEY` → 映射预设 `deepseek`
  5. `DASHSCOPE_API_KEY` → 映射预设 `dashscope`
  6. `OPENROUTER_API_KEY` → 映射预设 `openrouter`
- **实现边界与重启持久化**：
  - macOS 仅读取当前进程注入的环境变量（`ProcessInfo.processInfo.environment`），**禁止**在 App 启动时调用 `zsh -lic 'env'` 等交互式登录 Shell 子进程（防止用户的 `.zshrc` 卡顿、弹权限框或阻塞超过 500ms）；通过抽象协议 `EnvironmentProviding` 注入，便于单测确定性覆盖。
  - **CLI 透传与 GUI 限制说明**：[`scripts/run-macos.sh`](../scripts/run-macos.sh) 默认使用 `open "$APP_DIR"`（经 LaunchServices 启动，不会自动继承当前终端 `export` 的变量）。WS-D 需更新 `scripts/run-macos.sh`，当当前终端存在上述 6 个白名单环境变量时，通过 `open --env VAR=VAL` 透传（或提供 `--direct` 直接执行 `./build/Holm.app/Contents/MacOS/Holm`）。同时在 Layer 1 提示文案中补充轻提示：`macOS 从 Finder 启动不读取 ~/.zshrc，可直接粘贴 Key`。
  - **导入即持久化**：当用户点击某个环境变量发现项的「作为配置启用 / 保存为独立 Profile」时，**必须将该环境变量读取到的 Key 写入 `SecretStore`**（分配独立 `secretAccount`），确保用户下次直接从 Finder / Dock 启动时配置依然完整可用，绝不因仅存 `envVarFallback` 而退化为未配置状态。
  - **iOS 平台隔离**：`#if os(macOS)` 限定，iOS 端不执行进程环境变量扫描与本机 `127.0.0.1` 探测，避免触发不必要的本地网络权限弹窗。

#### 3.1.2 本地推理服务并行探活（仅 macOS，`<500ms` 禁代理隔离）
使用专用隔离 `URLSession`（`URLSessionConfiguration.ephemeral`，显式设置 `connectionProxyDictionary = [:]` 绕过系统 HTTP/SOCKS 代理如 Clash/Surge、`waitsForConnectivity = false`、`timeoutIntervalForRequest = 0.45`、`timeoutIntervalForResource = 0.45`），配合 Swift `withTaskGroup` 并行发出两个只读 `GET` 请求，外层附加总预算取消看门狗（`<= 500ms`）：
1. **Ollama**：`GET http://127.0.0.1:11434/api/tags`
   - 在线判定：HTTP `200` 且 Rust `hub_parse_ollama_tags` 成功解析出模型数组（哪怕为空数组 `[]` 也视为服务在线但无已拉取模型，提示用户运行 `ollama pull`）。
   - 对话端点：`http://127.0.0.1:11434/v1`（协议族 `OpenAICompatible`，`requiresAPIKey = false`）。
2. **LM Studio**：`GET http://127.0.0.1:1234/v1/models`
   - 在线判定：HTTP `200` 且 Rust `hub_parse_models_response` 成功解析。
   - 对话端点：`http://127.0.0.1:1234/v1`（协议族 `OpenAICompatible`，`requiresAPIKey = false`）。

#### 3.1.3 在线显示、离线折叠策略
- **本机服务或环境变量未发现**：Layer 1「已发现的本地与环境来源」区域自动折叠/隐藏（仅在设置页顶部或状态栏用单行静默胶囊提示“未检测到本地模型服务 · 点击重新探测 · macOS 从 Finder 启动不读取 ~/.zshrc，可直接粘贴 Key”），绝不占用视觉焦点制造噪音。
- **例外**：若用户当前已激活的 Profile 指向 `ollama` 或 `lm_studio` 但本次探测离线，则**必须在顶栏切模胶囊与该 Profile 卡片上明确显示黄色/红色离线状态**，告知“本地服务未启动（127.0.0.1:11434 无响应）”，绝不静默假装可用。

---

### 3.2 Layer 2：主流 6 大厂商一等公民 Preset 与单框 Key 自动嗅探

#### 3.2.1 官方 Preset 注册表（Rust 静态定义）

| `provider_id` | 显示名称 | `protocol_family` | 默认 `base_url` | 获取 Key 外链 | 初始模型 (`default_model_id`) | 精选推荐模型（含档位徽章） |
| --- | --- | --- | --- | --- | --- | --- |
| `openai` | OpenAI | `OpenAiCompatible` | `https://api.openai.com/v1` | `https://platform.openai.com/api-keys` | `""` | `gpt-4.1-mini` (`Fast`), `gpt-4.1` (`Balanced`), `o4-mini` (`Reasoning`, `is_reasoning_model=true`) |
| `anthropic` | Anthropic (Claude) | `AnthropicMessages` | `https://api.anthropic.com/v1` | `https://console.anthropic.com/settings/keys` | `""` | `claude-3-5-haiku-latest` (`Fast`), `claude-sonnet-4-20250514` (`Balanced`), `claude-opus-4-20250514` (`Reasoning`) |
| `gemini` | Google (Gemini) | `GeminiGenerateContent` | `https://generativelanguage.googleapis.com/v1beta` | `https://aistudio.google.com/apikey` | `""` | `gemini-2.5-flash` (`Fast`), `gemini-2.5-pro` (`Reasoning`), `gemini-2.5-flash-lite` (`Fast`) |
| `deepseek` | DeepSeek | `OpenAiCompatible` | `https://api.deepseek.com/v1` | `https://platform.deepseek.com/api_keys` | `""` | `deepseek-chat` (`Balanced`), `deepseek-reasoner` (`Reasoning`, `is_reasoning_model=true`) |
| `dashscope` | 阿里云百炼 (Qwen) | `OpenAiCompatible` | `https://dashscope.aliyuncs.com/compatible-mode/v1` | `https://bailian.console.aliyun.com/` | `""` | `qwen-turbo` (`Fast`), `qwen-plus` (`Balanced`), `qwen-max` (`Reasoning`), `qwq-plus` (`Reasoning`, `is_reasoning_model=true`) |
| `openrouter` | OpenRouter | `OpenAiCompatible` | `https://openrouter.ai/api/v1` | `https://openrouter.ai/keys` | `""` | `google/gemini-2.5-flash` (`Fast`), `anthropic/claude-sonnet-4` (`Balanced`), `openai/o4-mini` (`Reasoning`, `is_reasoning_model=true`) |

> 本地发现内置来源元数据（归属 `Layer 1`，不与云端 6 厂商混为需要填 Key 的预设）：
> - `ollama`：显示名 `Ollama（本机）`、`OpenAiCompatible`、`http://127.0.0.1:11434/v1`、`requires_api_key = false`、`default_model_id = ""`
> - `lm_studio`：显示名 `LM Studio（本机）`、`OpenAiCompatible`、`http://127.0.0.1:1234/v1`、`requires_api_key = false`、`default_model_id = ""`
> - `custom_gateway`：显示名 `自定义兼容网关`（Layer 3 折叠区）

#### 3.2.2 单框粘贴 Key 自动嗅探流程

```mermaid
flowchart TD
    Edit["用户主动编辑 Key 输入框\n(程序化回填不触发)"] --> Sniff["调用 Rust: sniff_api_key_prefix(key)"]
    Sniff -->|"sk-ant-..."| Ant["Exact(anthropic)\n新建/未配置态自动切换 Anthropic\n已有非空配置弹确认芯片"]
    Sniff -->|"AIza..."| Gem["Exact(gemini)\n新建/未配置态自动切换 Gemini\n已有非空配置弹确认芯片"]
    Sniff -->|"sk-or-..."| Or["Exact(openrouter)\n新建/未配置态自动切换 OpenRouter\n已有非空配置弹确认芯片"]
    Sniff -->|"sk-... (其他)"| Amb["Ambiguous([openai, deepseek, dashscope])\nUI 弹出 3 选 1 快捷候选胶囊\n(sk-proj- 优先高亮 OpenAI)"]
    Sniff -->|"其他非空格式"| Unk["Unknown\n保持当前选择的厂商或自定义网关"]
```

- **交互防误触规则**：
  1. **严格区分用户主动编辑 vs 程序化回填**：`ModelHubSettingsView` 切换选中的 Profile、打开页面初始化回填 `SecureField` 时置位 `isProgrammaticKeyUpdate = true`（或仅在 `newValue != lastLoadedKeyValue` 且处于主动输入态时调用 `sniff_api_key_prefix`），**绝不**在切换 Profile 时误触发嗅探切换厂商。
  2. **已有非空配置保护**：当编辑目标 Profile **尚未配置密钥且未修改过自定义 `Base URL`**（如新建向导态）时，`Exact(provider)` 可直接自动切换至目标 Preset；当编辑的是**已保存有非空 Key 或自定义 `Base URL` 的现有 Profile** 时，即使命中 `Exact(provider)` 且与当前 `providerId` 不同，也**禁止**直接覆写 `baseURL` 和 `modelId`，而是弹出非破坏性确认芯片（`检测到疑似 Anthropic 密钥，点击切换为 Anthropic 预设`）。
  3. **`Ambiguous([openai, deepseek, dashscope])`**：若用户当前已选中三者之一，保持当前选中并在输入框下方展示另外两个快捷候选芯片方便一键切换；否则默认高亮首选候选（若前缀为 `sk-proj-` 首选 `openai`）并展示 3 个厂商快捷按钮。

---

### 3.3 Layer 3：高级 / 自定义兼容网关（默认折叠）

- 以 `DisclosureGroup("高级：自定义兼容网关")` 形式置于设置页底部，默认收起，确保 90% 只想填一个 Key 的用户界面极简。
- 展开后支持创建或编辑 `provider_id = "custom_gateway"` 的 Profile：
  - **协议族 Picker**：`OpenAI Compatible` / `Anthropic Messages` / `Gemini REST`
  - **Base URL**：支持任意 `http://`（内网/本地转发）或 `https://` 端点；Rust `normalize_base_url` 统一规范尾部斜杠与误粘贴的端点后缀
  - **模型 ID**：支持从 `/models` 动态拉取或直接手动填写任意自定义 Model ID
  - **鉴权开关**：`需要 API Key` 开关（关闭时允许无 Key 访问内部代理网关）
  - **可选自定义请求头（敏/非敏隔离）**：支持附加 Header（例如内网代理 Token）。非敏感普通 Header 存入 `Profile.customHeaders`，敏感 Header（`authorization` / `api-key` / `token` / `secret` 等或用户勾选“敏感头”）值一律存入 `SecretStore`，Profile 仅保存索引 `sensitiveHeaderAccounts`；并严格校验 Header 名/值禁止含 `\r` `\n`、禁止覆盖协议自带鉴权头（`Authorization`、`x-api-key`、`x-goog-api-key`）。
  - **macOS ATS 局域网兼容**：[`package-macos-app.sh`](../scripts/package-macos-app.sh) 生成的 `Info.plist` 增加 `NSAppTransportSecurity` → `NSAllowsLocalNetworking = true`，确保本地及局域网 `http://` 网关（`127.0.0.1`、`localhost`、内网 IP）在 Apple ATS 下稳定直连而不削弱公网 HTTPS 强制安全校验；若用户填写公网明文 `http://` 遭遇 `-1022`（`NSURLErrorAppTransportSecurityRequiresSecureConnection`），由错误映射给出明确的 HTTPS 升级指引。

---

### 3.4 严格“就绪绿灯（Readiness）”状态机

彻底杜绝“刚选了 OpenAI 预设、Key 还是空的就显示绿灯”的假就绪问题。任何渠道或 Profile 的就绪状态由确定性函数评估：

| 状态枚举 | 视觉表现 | 判定条件 |
| --- | --- | --- |
| `unconfigured` | 灰色圆点 + `未配置密钥` / `未指定模型` | `requiresAPIKey && !hasSecret`，或 `modelId.trim().isEmpty`（含刚导入但暂无已拉取模型的本机 Ollama），或 `baseURL` 非法 |
| `offline` | 琥珀色/红色圆点 + `本机服务离线` | 本机渠道（`ollama` / `lm_studio`）且最近一次本机探活未连通 |
| `probing` | 小型旋转指示器 + `正在测试连接…` | 正在执行手动测活或本机探测中 |
| `error(LlmMappedError)` | 红色圆点 + `可读错误标题` | 最近一次测活或真实 Shaper 调用返回鉴权/额度/网络失败 |
| `ready(latencyMs: Int?)` | **绿色圆点** + `已就绪`（若已测活则附 `320 ms`） | 配置合法、密钥满足（或免密钥且本机在线/自定义免密），且最近一次探活未报错 |

> **铁律与残留清理规则**：
> 1. 切换 Preset 到某厂商但未填写 API Key 且未导入环境变量时，状态**必须**为 `unconfigured`，顶栏切模胶囊不得显示绿点。
> 2. **任何变更必清旧测速**：一旦用户修改了 Profile 的 Key、`baseURL`、`protocolFamily` 或 `modelId`（包括通过顶栏切模胶囊调用 `switchActiveModel(modelId:)`），**必须立即清空该 Profile 的 `lastVerifiedLatencyMs = nil`、`lastVerifiedAtMs = nil` 并清除旧 `error`**，防止把旧模型/旧密钥测出的绿色延迟数字误显示在新配置上。

---

## 4. 多协议统一适配、动态模型列表与一键测活

### 4.1 三大协议族 + Ollama 发现规范（Rust 纯同步编解码）

#### 4.1.0 统一 URL 规范化与防重复后缀剥离 (`normalize_base_url`)
- 去除首尾空白与末尾多余 `/`。
- 校验 Scheme 仅允许 `http` 或 `https`，Host 非空。
- 统一剥离用户从文档/控制台误粘贴的常见对话路径尾缀：
  - `/chat/completions`
  - `/messages`
  - `/models/{id}:generateContent` 或 `:generateContent`
  确保后续无论是调用对话端点还是 `GET .../models` 均不会拼出 `.../chat/completions/models` 或 `.../messages/models` 导致 404。

#### 4.1.1 `OpenAiCompatible`（OpenAI / DeepSeek / 百炼 / OpenRouter / LM Studio / Ollama 对话 / 自定义）
- **对话请求**：`POST {normalized_base_url}/chat/completions`
  - Header：`Content-Type: application/json`，若提供 Key 则 `Authorization: Bearer <key>`
  - **非推理模型 Body**：`{"model": "...", "messages": [{"role":"system","content":...},{"role":"user","content":...}], "temperature": ...}`（非 probe 不强制限死 `max_tokens`；probe 模式带 `"max_tokens": 16`）。
  - **OpenAI 原生推理模型兼容（`o1` / `o3` / `o4` / `gpt-5` 等 `is_reasoning_model == true`）**：
    - **省略 `temperature` 字段**（OpenAI 原生对 `o1`/`o3`/`o4` 传 `0.2` 会直接报 HTTP 400 `Unsupported parameter: 'temperature'`）；
    - probe 模式改发 `"max_completion_tokens": 256`（内部推理 token 计入该预算，避免 `16` token 被内部推理耗尽引发假 `EmptyResponse`）；
    - `is_reasoning_model` 判断规则：由 `ChatRequestParams.is_reasoning_model: Option<bool>` 允许显式传入；未传入时 Rust 基于 Preset `curated_models` 元数据及模型 ID 词边界识别（`o1`/`o3`/`o4`/`gpt-5`/`deepseek-reasoner`/`qwq` 等，且仅对非 DeepSeek 等需要 `max_completion_tokens` 与禁 `temperature` 的 OpenAI 系推理模型省略 `temperature`——具体由 `ReasoningParamPolicy` 区分：`Standard` vs `OpenAiReasoning`）。
- **对话解析**：读取 `choices[0].message.content`；若 `content` 为空字符串且仅存在 `reasoning_content` 等字段，严格返回 `InvalidResponse`（`EmptyResponse` 分类）。
- **模型列表**：`GET {normalized_base_url}/models`，解析 `data[].id`（可选读取 `owned_by`）。

#### 4.1.2 `AnthropicMessages`（Anthropic Claude / 兼容代理）
- **对话请求**：`POST {normalized_base_url}/messages`（默认 `https://api.anthropic.com/v1/messages`）
  - Header：
    - `Content-Type: application/json`
    - `x-api-key: <key>`
    - `anthropic-version: 2023-06-01`
  - Body：
    - `"model"`: `"..."`
    - `"max_tokens"`: `params.max_tokens.unwrap_or(8192)`（探活模式 `16`；生产对话默认 **`8192`**，充分覆盖仓库中 ~14–16 KB / 4,000–5,300 tokens 的完整 `CreateIsland` `IslandIr` JSON 输出，彻底避免 `4096` 截断！）
    - `"temperature"`: `...`
    - `"system"`: **仅当 `!system_prompt.trim().is_empty()` 时写入**（探活时省略空 `system`，避免部分代理校验非空字符串失败）
    - `"messages"`: `[{"role": "user", "content": "..."}]`
- **对话解析**：遍历 `content[]`，提取所有 `type == "text"` 的 `text` 字段拼接并 `trim`；若结果为空且 `stop_reason` 为 `"max_tokens"` 给出截断提示，否则返回 `InvalidResponse`。
- **模型列表**：`GET {normalized_base_url}/models?limit=1000`（携带 `x-api-key` 与 `anthropic-version: 2023-06-01`），解析 `data[].id` 与可选 `display_name`。

#### 4.1.3 `GeminiGenerateContent`（Google Gemini）
- **对话请求**：`POST {normalized_base_url}/models/{model_id}:generateContent`（自动剥离用户误输入的 `models/` 前缀防重复）
  - Header：
    - `Content-Type: application/json`
    - `x-goog-api-key: <key>`（**安全规范：绝不将 Key 拼入 URL Query**）
  - Body：
    - `"systemInstruction"`: **仅当 `!system_prompt.trim().is_empty()` 时写入** `{"parts": [{"text": "<system>"}]}`
    - `"contents"`: `[{"role": "user", "parts": [{"text": "<user>"}]}]`
    - `"generationConfig"`: `{"temperature": ...}`；探活模式设置 **`"maxOutputTokens": 256`**（Gemini 2.5 Pro/Flash 默认开启思考模式且思考 token 计入 `maxOutputTokens`，设 `256` 可确保在思考后仍有充足预算输出 `"OK"`）。
- **对话解析**：
  1. 先检查 `candidates`：若为空且 `promptFeedback.blockReason` 存在，映射为可读的安全拦截错误提示（`PromptBlocked` / `InvalidResponse`）；
  2. 取 `candidates[0]`：检查 `finishReason`，若为 `"SAFETY"` / `"RECITATION"` / `"PROHIBITED_CONTENT"` / `"BLOCKLIST"` / `"SPII"` 等拦截原因，立即返回结构化安全/合规拦截可读错误（不漏判为空响应）；
  3. 遍历 `candidates[0].content.parts[]`，跳过 `thought == true` 的思维链分段，拼接剩余 `text` 字段；若拼接结果为空且 `finishReason == "MAX_TOKENS"`，明确提示“输出因 token 上限被截断”。
- **模型列表**：`GET {normalized_base_url}/models?pageSize=1000`（Header `x-goog-api-key: <key>`，避免默认每页 50 条截断主力模型），解析 `models[]`，仅保留 `supportedGenerationMethods` 包含 `"generateContent"` 的模型（若字段缺失则保留），并将 `name` 剥离 `"models/"` 前缀作为 `raw_id`。

#### 4.1.4 `OllamaTags`（仅用于本机 Ollama 模型发现）
- **模型发现**：`GET http://127.0.0.1:11434/api/tags`，解析 `models[].name`、`details.parameter_size`、`details.quantization_level`。
- **对话与测活**：复用 `OpenAiCompatible`（`http://127.0.0.1:11434/v1`）。

---

### 4.2 双层模型列表合并、缓存与降级

1. **触发时机**：
   - 用户填入有效 Key 失焦 / 点击验证 / 切换预设且已有 Key / 检测到本机在线服务时，触发后台 `refreshModels(for:)`；
   - 设置页模型选择器旁提供「刷新模型列表」按钮（带旋转态）。
2. **内存缓存策略**：
   - 缓存键：`ModelCacheKey(providerId, normalizedBaseURL, secretFingerprint)`，其中 `secretFingerprint` 为 Key 的非可逆短指纹（SHA-256 前 8 字节十六进制，仅驻留 Swift 内存）；
   - TTL：**300 秒（5 分钟）**；手动点击「刷新」跳过缓存强制请求。
3. **双层合并算法（Rust `merge_and_filter_models`）**：
   - 输入：`provider_id`、`remote_models: Option<&[DiscoveredModelRaw]>`、`selected_model_id: Option<&str>`、`search_query: &str`；
   - 当 `remote_models` 成功返回时：
     - 保留所有远端可用模型作为基础列表，若某 `raw_id` 命中精选清单，继承其精选推荐标记（`is_recommended = true`）、精选说明与人工校准的 `CapabilityTier`；
     - 精选清单中的模型若不在远端列表中，不强制混入“可用”列表（避免推荐了账号无权限的模型），但若用户原选中的 `model_id` 不在列表内则单独标记保留为自定义条目；
     - 若为本机服务（`ollama` / `lm_studio`）且远端列表为空 `[]`，返回空列表并由 UI 展示“本机未加载模型，请运行 `ollama pull` 或在 LM Studio 加载模型”。
   - 当 `remote_models == None`（拉取失败 / 未填 Key / 网络受限）时：
     - **自动降级**为 Preset 的精选推荐模型列表（标注分组 `推荐模型（离线精选）`），并在 UI 展示温和提示“未拉取到在线列表，已显示精选模型” + 允许底部随时手动输入任意 `Custom Model ID`。
4. **分组与搜索过滤**：
   - 分组顺序：`本机已加载`（Ollama/LM Studio 在线时）→ `精选推荐` → `全部可用模型`；
   - 搜索过滤：不区分大小写，按空格分词 `AND` 匹配 `raw_id`、`display_name`、`provider_id`。

---

### 4.3 模型名清洗 (`clean_display_model_name`) 与词边界档位推断

- **清洗规则（Rust 确定性纯函数）**：
  1. 剥离已知冗余路径前缀：`models/`、`accounts/fireworks/models/`、`publishers/*/models/`；若包含提供商前缀（如 OpenRouter `anthropic/claude-sonnet-4`），保留短提供商标签 `provider_tag = "anthropic"` 单独展示，主名清洗 `claude-sonnet-4`；
  2. 剥离尾部 8 位纯日期或带连字符日期快照后缀：如 `-20250514`、`@20250219`、`-2024-11-20`、`-latest`（仅用于 `display_name` 美化，**`raw_id` 100% 保持原样用于 API 请求**）；
  3. 语义连字符格式美化（例：`gpt-4.1-mini` → `GPT-4.1 Mini`、`claude-sonnet-4-20250514` → `Claude Sonnet 4`、`gemini-2.5-flash` → `Gemini 2.5 Flash`、`deepseek-reasoner` → `DeepSeek Reasoner`、`qwen-plus` → `Qwen Plus`）；
  4. UI 展示策略：主行展示 `display_name` + 能力徽章（`Fast` / `Balanced` / `Reasoning`），副行用等宽字体展示原始 `raw_id`，兼顾可读性与工程师精确确认。
- **能力档位 (`CapabilityTier`) 推断（词边界 + `Fast` 优先防护）**：
  1. 优先使用 Preset 精选定义中的显式标注；
  2. 否则将 `raw_id` 按分隔符（`-` / `_` / `/` / `:` / `.`）拆分为小写 token 序列，**严格按优先级**：
     - **先匹配 `Fast`**（避免如 `gemini-2.5-pro-lite` 或轻量小参数模型被误判）：token 命中 `mini`、`flash`、`haiku`、`turbo`、`lite`、`nano`、`7b`、`8b`、`3b`、`4b` → `Fast`；
     - **再按完整 token 匹配 `Reasoning`**：token 命中 `o1`、`o3`、`o4`、`r1`、`reasoner`、`thinking`、`opus`、`qwq`、`pro`（采用完整 token 匹配而非子串匹配，确保 `gpt-4o`、`apropos` 不会被误判为 `o1`/`pro`）→ `Reasoning`；
     - **其余** → `Balanced`。

---

### 4.4 一键「测试连接 + 延迟测速（ms）」与全量报错人话映射

#### 4.4.1 测活执行流与 `apiKeyOverride` 边界
1. 用户点击「测试连接」按钮（或选择本地服务后点击测活）：
2. 密钥来源语义边界：
   - `apiKeyOverride == nil`（如直接测试已保存 Profile）：从 `SecretStore` 读取密钥；
   - `apiKeyOverride == ""`（如用户在编辑框清空了密钥，或未填 Key）：**禁止回退读取 `SecretStore` 中的旧密码**，立即按缺失密钥报错（当 `requiresAPIKey == true` 时）；
   - `apiKeyOverride` 为非空字符串：使用输入框当前值直接发包测活。
3. 调用 Rust `build_probe_request(...)` 生成最小探活请求（单轮 `"Reply with OK"`，空 `system_prompt`，超时 `15s`；OpenAI 推理模型使用 `max_completion_tokens: 256` + 省略 `temperature`，Gemini 使用 `maxOutputTokens: 256`，其余使用 `max_tokens: 16`）；
4. Swift 使用 `ContinuousClock().measure { ... }` 计时并执行 `URLSession.data(for:)`；
5. 若 HTTP `2xx` 且 `parse_chat_response` 成功 → 记录 `latencyMs`（如 `284 ms`），状态更新为 `.ready(latencyMs: 284)`；
6. 若失败 → 调用 Rust `map_llm_error(protocol, statusCode, body, transportErrorKind)` 映射为结构化 `LlmMappedError` 并包装为 Swift `LlmHubError`（实现 `LocalizedError`），**绝不向用户直接展示原始 JSON 错误报文**。

#### 4.4.2 全量报错映射表（Rust `map_llm_error`）

| 错误场景 / HTTP / URLError | `LlmErrorCategory` | 可读中文标题 & 操作指引 | `retryable` |
| --- | --- | --- | --- |
| 本地未配置 Key（`requires_api_key == true`） | `MissingCredentials` | **尚未配置 API Key**：请填入对应服务商密钥或选择在线的本机 Ollama/LM Studio 服务。 | `false` |
| HTTP `401` | `InvalidApiKey` | **API Key 无效或已过期**：请检查密钥是否复制完整（含前缀），或前往服务商控制台重新生成。 | `false` |
| HTTP `403` | `PermissionDenied` | **当前密钥无权限访问该模型或地区受限**：请核对账号权限、项目白名单或网络出口地区。 | `false` |
| HTTP `429` 且错误码/消息含 `insufficient_quota` / `billing` / `credit` / `balance` | `InsufficientQuota` | **账户余额或额度已耗尽**：请前往对应服务商账单控制台充值或更换其他可用模型。 | `false` |
| HTTP `429`（一般限流） | `RateLimited` | **请求过于频繁（触发限流）**：服务商临时限制了请求速率，请稍后重试或切换低并发模型。 | `true` |
| HTTP `404`（模型不存在或路径错误） | `ModelOrEndpointNotFound` | **未找到指定模型或接口路径错误**：请检查 Model ID 拼写，或确认自定义 Base URL 是否完整。 | `false` |
| HTTP `400` 且含 `model` / `context_length` / `max_tokens` / `temperature` | `BadRequestOrUnsupportedModel` | **当前模型不支持该请求参数**：请尝试切换推荐模型或确认所选协议族与服务商匹配。 | `false` |
| HTTP `408` / `504` 或 `URLError.timedOut` | `Timeout` | **连接模型服务超时**：请检查网络连接、系统代理设置，或确认目标服务响应是否过慢。 | `true` |
| `URLError.cannotConnectToHost` / `networkConnectionLost` / `notConnectedToInternet` | `NetworkUnreachable` | **无法连接到服务器**：若是本机模型（Ollama/LM Studio），请确认本地应用已启动；若是云端模型，请检查网络与代理。 | `true` |
| `URLError.appTransportSecurityRequiresSecureConnection` (`-1022`) | `TlsError` | **明文 HTTP 被系统安全策略拦截**：公网端点请改用 `https://`；本地或局域网服务请确认在局域网地址范围。 | `false` |
| `URLError.secureConnectionFailed` / `serverCertificateUntrusted` | `TlsError` | **HTTPS 安全握手失败**：请检查 Base URL 证书配置或系统代理的 HTTPS 拦截设置。 | `false` |
| HTTP `500` / `502` / `503` / `529`（Anthropic overloaded） | `ServerOverloaded` | **服务商暂时过载或维护中**：云端服务返回临时故障，建议稍后重试或用顶栏胶囊暂切备用模型。 | `true` |
| `200` 但解析失败 / 返回空文本 / `finishReason` 或 `blockReason` 拦截 | `InvalidResponse` | **模型返回了空内容、被安全策略拦截或格式异常**：请确认接口地址遵循所选协议族，或重试/切换模型。 | `false` |

---

## 5. 零弹窗 `SecretStore` 架构（彻底消除 macOS ad-hoc Keychain 弹窗）

### 5.1 问题根因与签名身份探测

在 macOS 上，`SecItemAdd` / `SecItemCopyMatching` 依赖应用的代码签名身份（TeamIdentifier + Bundle ID + Designated Requirement）构建 Keychain 访问控制列表（ACL）。当使用 `scripts/package-macos-app.sh` 的 `codesign --force --deep --sign -`（ad-hoc 签名）或通过 `swift run` / `swift test` 运行时，每次重编译生成的 CDHash 均不相同，macOS 无法将其识别为同一可信应用，从而频繁弹出系统钥匙串授权窗口或返回 `-34018`。

### 5.2 自适应存储路由策略（`PlatformSecretStore`）

引入可测试的签名探测协议 `SigningStatusProvider`：

```swift
public enum CodeSigningMode: Sendable, Equatable {
    case stableTeamSigned(teamId: String) // iOS 全量 & macOS Developer-ID / App Store 签名
    case adHocOrUnsigned                  // macOS ad-hoc 签名 / swift run / swift test
}

public protocol SigningStatusProvider: Sendable {
    func currentSigningMode() -> CodeSigningMode
}
```

macOS 运行时 `MacSecuritySigningStatusProvider` 使用 `Security` 框架精确判定（经 `SecCodeCopyStaticCode` 转换 `SecStaticCode`，严格匹配 Swift 6 强类型签名）：

```swift
import Foundation
import Security

public struct MacSecuritySigningStatusProvider: SigningStatusProvider, Sendable {
    public init() {}

    public func currentSigningMode() -> CodeSigningMode {
        #if os(macOS)
        var secCode: SecCode?
        guard SecCodeCopySelf([], &secCode) == errSecSuccess, let secCode else {
            return .adHocOrUnsigned
        }
        var staticCode: SecStaticCode?
        guard SecCodeCopyStaticCode(secCode, [], &staticCode) == errSecSuccess, let staticCode else {
            return .adHocOrUnsigned
        }
        var infoCF: CFDictionary?
        guard SecCodeCopySigningInformation(
            staticCode,
            SecCSFlags(rawValue: kSecCSSigningInformation),
            &infoCF
        ) == errSecSuccess,
        let info = infoCF as? [String: Any] else {
            return .adHocOrUnsigned
        }
        let flags = (info[kSecCodeInfoFlags as String] as? NSNumber)?.uint32Value ?? 0
        let teamId = info[kSecCodeInfoTeamIdentifier as String] as? String
        if (flags & SecCodeSignatureFlags.adhoc.rawValue) == 0,
           let teamId, !teamId.isEmpty {
            return .stableTeamSigned(teamId: teamId)
        }
        return .adHocOrUnsigned
        #else
        return .stableTeamSigned(teamId: "ios-sandbox")
        #endif
    }
}
```

路由结果：
- `.stableTeamSigned` → `KeychainStore`（沿用现有 `Security` 封装，保留服务名 `"app.holm.byok"` 兼容旧数据）。
- `.adHocOrUnsigned` → `FileSecretStore`（零弹窗！重编译/覆盖 `Holm.app` 无限次均无缝继承全部密钥）。

### 5.3 `FileSecretStore` 安全与原子工程规范

- **默认路径**：`~/Library/Application Support/Holm/secrets.json`（构造器允许注入自定义 `baseDirectory: URL`，单元测试全部在隔离临时目录跑，不污染开发者真实目录）。
- **POSIX 零窗口原子权限铁律**：
  1. 确保父目录 `Holm/` 创建及校验权限为 **`0o700`**（仅当前用户可读/写/进入）；
  2. 写入密钥文件时，**严禁**使用 `Data.write(to:)` 后再改权限（避免产生 `0644` 明文竞争窗口），必须使用 `Darwin` POSIX 系统调用：
     - `open(tmpPath, O_WRONLY | O_CREAT | O_EXCL, S_IRUSR | S_IWUSR)` —— 从 inode 创建瞬间即锁定 **`0o600`**；
     - 完整循环 `write` 序列化后的 JSON 字节、`fsync`（可选）并 `close`；
     - 调用 `Darwin.rename(tmpPath, targetPath)` 原子替换目标文件（不经过 `replaceItemAt` 产生额外副本，且保留 `0o600` 权限）；若中途失败则 `unlink(tmpPath)` 清理；
  3. 读取时若发现现有 `secrets.json` 权限宽松于 `0o600`（如被外部工具误改为 `0o644`），立即自动 `chmod(targetPath, S_IRUSR | S_IWUSR)` 收紧修复。
- **文件格式**：
  ```json
  {
    "version": 1,
    "secrets": {
      "holm.profile.01JEXAMPLE...": "sk-..."
    }
  }
  ```
- **Swift 6 原生并发隔离**：`apple/Package.swift` 已锁定 macOS 15+ / iOS 18+，因此 `FileSecretStore`（以及 §7.3.2 的 `ActiveProfileSnapshotBox`）统一使用 Swift 标准库 **`Synchronization.Mutex`** 保护状态，**禁止**使用 `NSLock` + `@unchecked Sendable`，原生满足 Swift 6.3.3 严格并发与 `-warnings-as-errors`。
- **绝对安全红线**：
  1. 密钥值**严禁**写入 `OSLog`、`print`、错误栈或 `DiagnosticError`；
  2. 密钥值**严禁**出现在 `export_island_json` 导出包中；
  3. 密钥值**严禁**拼接进 Shaper Prompt 或 URL Query 参数；
  4. UI 层默认使用 `SecureField`，仅在用户显式点击“显示/隐藏”眼睛图标时本地明文预览。

---

## 6. 多 Profile 管理、老配置迁移与顶栏 1 秒切模

### 6.1 多 Profile 数据模型与存储

支持用户按场景保存多个命名配置（典型预设场景如：`日常极速` / `强推理塑形` / `本机 Ollama`），Profile 元数据与秘密完全分离：

- **非敏感元数据存储**：`~/Library/Application Support/Holm/model_profiles.json`（同样支持测试注入自定义 `profilesDirectoryURL`），包含：
  - `schemaVersion: Int`（当前为 `1`）
  - `activeProfileId: String?`
  - `profiles: [ModelProfile]`
- **单条 `ModelProfile` 字段**：
  - `id: String`（ULID）
  - `name: String`（用户自定义名称，如 `"强推理塑形"`）
  - `providerId: String`（`"openai"` / `"anthropic"` / `"gemini"` / `"deepseek"` / `"dashscope"` / `"openrouter"` / `"ollama"` / `"lm_studio"` / `"custom_gateway"`）
  - `protocolFamily: ProtocolFamily`（`.openAICompatible` / `.anthropicMessages` / `.geminiGenerateContent`）
  - `baseURL: String`
  - `modelId: String`
  - `requiresAPIKey: Bool`
  - `secretAccount: String`（如 `"holm.profile.<id>"`，或迁移自老版本的 `"openai_compatible_api_key"`；仅作索引键，绝不存明文 Key）
  - `sourceKind: ProfileSourceKind`（`manual` / `migratedLegacy` / `importedFromEnv(envVarName)` / `localDiscovered`）
  - `temperature: Double`（默认 `0.2`）
  - `customHeaders: [String: String]`（**仅存非敏感自定义头**）
  - `sensitiveHeaderAccounts: [String: String]`（**敏感自定义头索引映射**：`headerName -> secretAccount`，实际值全部存 `SecretStore`）
  - `lastVerifiedLatencyMs: Int?`
  - `lastVerifiedAtMs: Int64?`
- **删除 Profile 的选择清理与密钥回收 (`deleteProfile(id:)`)**：
  - 若被删除的是当前 `activeProfileId`，置 `activeProfileId = nil` 并清空 `ActiveProfileSnapshotBox`，等待用户明确启用其他配置；
  - 仅当剩余其他 Profile 均不再引用同一 `secretAccount`（以及各个 `sensitiveHeaderAccounts` 值）时，才调用 `secretStore.deleteSecret(for:)` 回收密钥。

### 6.2 老版本 BYOK 无损自动迁移

首次初始化 `ModelHubStore.init(...)` 时（支持注入 `userDefaults: UserDefaults = .standard`），**同步执行** `model_profiles.json` 读取与老配置迁移并立即填充 `ActiveProfileSnapshotBox`，保证 `LlmHttpClient` 在异步 `bootstrapAndDiscover()` 完成前即刻就绪：

1. 若 `model_profiles.json` 尚不存在，读取注入 `userDefaults` 中的旧键：
   - `holm.byok.preset`
   - `holm.byok.baseURL`
   - `holm.byok.model`
2. **枚举 rawValue 大小写显式映射**（旧版 [`OpenAIProviderPreset`](../apple/HolmKit/Sources/HolmKit/Bridge/OpenAICompatibleClient.swift#L7-L11) 为驼峰，Rust 注册表为全小写）：
   - `"openAI"` → `"openai"`
   - `"deepSeek"` → `"deepseek"`
   - `"openRouter"` → `"openrouter"`
   - `"ollama"` → `"ollama"`
3. 校验是否有值得迁移的历史配置（存在任一旧 `UserDefaults` 键，或在 `.stableTeamSigned` 下 `SecretStore` 中存在 `"openai_compatible_api_key"`）；若有，生成首个 `ModelProfile`（`name = "默认配置"`，`secretAccount = "openai_compatible_api_key"`，`sourceKind = .migratedLegacy`），写入 `model_profiles.json` 并设为 `activeProfileId`；
4. **ad-hoc Mac 开发版零弹窗保护**：在 `.adHocOrUnsigned` 下迁移期**不主动**读取旧系统 Keychain，直接以干净无弹窗的 `FileSecretStore` 启动（在设置页提供可选的「从系统钥匙串导入旧密钥」手动按钮）。

### 6.3 顶栏 1 秒切模胶囊（`ModelQuickSwitcher`）

- **入口位置**：
  1. **macOS 主界面顶栏**：[`HolmMacRootView.swift`](../apple/HolmApp/macOS/HolmMacRootView.swift) `.toolbar` 中紧邻「Shaper (⌘J)」左侧；
  2. **iOS 岛屿详情顶栏 & Shaper Sheet 顶部**：[`HolmIOSRootView.swift`](../apple/HolmApp/iOS/HolmIOSRootView.swift) 与 [`ShaperOverlayView.swift`](../apple/HolmKit/Sources/HolmKit/Shaper/ShaperOverlayView.swift) 头部副行，保证在手机半屏 Shaper 弹窗内也能直接切模；
  3. **macOS Shaper Inspector 头部**：同步嵌入微型切模胶囊。
- **视觉与交互**：
  - 胶囊外观：状态小圆点（绿 / 灰 / 红）+ 当前活跃 Profile 名称或清洗后的短模型名（如 `Claude Sonnet 4`）+ 下拉小箭头；
  - 点击展开 SwiftUI `Menu`（或桌面端轻量 `Popover`）：
    - **分区 1 — 已保存配置（Profiles）**：列出所有可用 Profile，当前活跃项打勾 ✓，右侧带就绪点与清洗模型名，点击立即切换；
    - **分区 2 — 已发现的本机/环境快捷模型**（仅在发现且尚未保存为 Profile 时展示；对比本地端点是否已保存时，将同端口 `http://localhost:<port>` 与 `http://127.0.0.1:<port>` 视为等价去重）：点击一键创建持久化 Profile 并切换；
    - **分区 3 — 当前渠道常用模型快切**：若当前活跃 Profile 为云端 Preset 或自定义网关，展示其 `curated_models`（及已缓存远端列表前若干常用项）；**若当前活跃 Profile 为本机服务（`ollama` / `lm_studio`），则展示本次探测到的本机已拉取模型列表**（避免因本地 Preset `curated_models` 为空而使分区 3 空白）；点击直接切换 `modelId` 并清空旧延迟测速；
    - **底栏**：`管理模型与渠道设置…`（打开 `ModelHubSettingsView`）。
- **Shaper 并发一致性守则（会话快照锁定）**：
  - 为 `LlmHttpClient` 实现 `LlmSessionProviding` 协议（`func makeSessionClient() -> any LlmCompleting`），同时为 `LlmCompleting` 提供默认扩展 `func makeSessionClient() -> any LlmCompleting { self }` 兼容测试 Mock；
  - [`ShaperCoordinator.swift`](../apple/HolmKit/Sources/HolmKit/Bridge/ShaperCoordinator.swift) 在 `runStepLoop` 开始时调用 `let sessionClient = llmClient.makeSessionClient()` 锁定本次会话起始 Profile 快照并贯穿至多 3 轮自愈环，**确保不会在第 1 轮途中切模导致第 2 轮自愈跨厂商上下文撕裂**；
  - 若用户在 `.preview`（Ghost 沙箱预览态）期间通过顶栏切模，**保留当前已生成的预览树**（点击“应用新版本”仅提交本地 SQLite 无需再调 LLM），新模型从下一次 `startShaping` 立即生效；非运行态切换完全即时生效、零重启。

---

## 7. 精确工程契约（Rust / UniFFI / Swift 接口定义）

### 7.1 Rust 新建 Crate：`crates/holm-model-hub`

在 workspace 根 [`Cargo.toml`](../Cargo.toml) 增加 `"crates/holm-model-hub"`。

#### 7.1.1 依赖约束 (`crates/holm-model-hub/Cargo.toml`)
```toml
[package]
name = "holm-model-hub"
version = "0.1.0"
edition = "2021"
description = "Purely synchronous model hub registry, key sniffing, multi-protocol codec, model name cleaner, and diagnostic mapper for Holm"

[dependencies]
serde = { version = "1.0", features = ["derive"] }
serde_json = "1.0"
thiserror = "2.0"
```
> **严禁引入** `tokio`、`reqwest`、`hyper`、`async-trait` 或任何系统网络/文件系统 IO 依赖。

#### 7.1.2 模块布局
```text
crates/holm-model-hub/src/
├── lib.rs          # 公共重导出
├── presets.rs      # 6 大云端 Preset + 2 本机元数据 + 精选模型清单
├── sniff.rs        # API Key 前缀嗅探与掩码脱敏 (mask_api_key)
├── protocol.rs     # OpenAI / Anthropic / Gemini / Ollama 请求构造与响应解析
├── models.rs       # clean_display_model_name、词边界 CapabilityTier 推断、双层合并过滤
└── diagnostics.rs  # HTTP 状态码 / 异构 JSON / 传输异常 -> LlmMappedError
```

#### 7.1.3 核心 Rust 类型与纯函数签名

```rust
// crates/holm-model-hub/src/presets.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProtocolFamily {
    OpenAiCompatible,
    AnthropicMessages,
    GeminiGenerateContent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CapabilityTier {
    Fast,
    Balanced,
    Reasoning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProviderLayer {
    LocalDiscovered,
    OfficialPreset,
    CustomGateway,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CuratedModelSpec {
    pub raw_id: String,
    pub display_name: String,
    pub tier: CapabilityTier,
    pub summary: String,
    pub is_default: bool,
    pub is_reasoning_model: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderPresetSpec {
    pub provider_id: String,
    pub display_name: String,
    pub layer: ProviderLayer,
    pub protocol_family: ProtocolFamily,
    pub default_base_url: String,
    pub requires_api_key: bool,
    pub env_var_name: Option<String>,
    pub api_key_help_url: Option<String>,
    pub default_model_id: String,
    pub curated_models: Vec<CuratedModelSpec>,
}

pub fn list_provider_presets() -> Vec<ProviderPresetSpec>;
pub fn get_provider_preset(provider_id: &str) -> Option<ProviderPresetSpec>;
```

```rust
// crates/holm-model-hub/src/sniff.rs
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeySniffMatch {
    Empty,
    Exact { provider_id: String },
    Ambiguous { candidate_provider_ids: Vec<String> }, // e.g. ["openai", "deepseek", "dashscope"]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeySniffResult {
    pub match_kind: KeySniffMatch,
    pub masked_preview: String,
}

pub fn sniff_api_key_prefix(raw_key: &str) -> KeySniffResult;
pub fn mask_api_key(raw_key: &str) -> String;
```

```rust
// crates/holm-model-hub/src/protocol.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AuthInjection {
    None,
    BearerAuthorization,
    XApiKey,
    XGoogApiKey,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HttpMethod {
    Get,
    Post,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HttpHeaderEntry {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LlmHttpRequestSpec {
    pub method: HttpMethod,
    pub url: String,
    pub headers: Vec<HttpHeaderEntry>, // 不含敏感 API Key 明文
    pub auth_injection: AuthInjection,
    pub body_json: Option<String>,
    pub timeout_secs: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatRequestParams {
    pub protocol: ProtocolFamily,
    pub base_url: String,
    pub model_id: String,
    pub system_prompt: String,
    pub user_prompt: String,
    pub temperature: f64,
    pub max_tokens: Option<u32>,
    pub timeout_secs: u32,
    pub has_api_key: bool,
    pub is_probe: bool,
    pub is_reasoning_model: Option<bool>,
}

pub fn normalize_base_url(raw_url: &str) -> Result<String, HubCodecError>;
pub fn build_chat_request(params: &ChatRequestParams) -> Result<LlmHttpRequestSpec, HubCodecError>;
pub fn build_probe_request(
    protocol: ProtocolFamily,
    base_url: &str,
    model_id: &str,
    has_api_key: bool,
    is_reasoning_model: Option<bool>,
) -> Result<LlmHttpRequestSpec, HubCodecError>;
pub fn build_models_request(
    protocol: ProtocolFamily,
    base_url: &str,
    has_api_key: bool,
) -> Result<LlmHttpRequestSpec, HubCodecError>;

pub fn parse_chat_response(protocol: ProtocolFamily, raw_body: &str) -> Result<String, LlmMappedError>;
pub fn parse_models_response(protocol: ProtocolFamily, raw_body: &str) -> Result<Vec<DiscoveredModelRaw>, LlmMappedError>;
pub fn parse_ollama_tags_response(raw_body: &str) -> Result<Vec<DiscoveredModelRaw>, LlmMappedError>;
```

```rust
// crates/holm-model-hub/src/models.rs
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredModelRaw {
    pub raw_id: String,
    pub display_hint: Option<String>,
    pub owned_by: Option<String>,
    pub parameter_size: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelSourceGroup {
    LocalRunning,
    CuratedRecommended,
    RemoteAvailable,
    CustomManual,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NormalizedModelItem {
    pub raw_id: String,
    pub display_name: String,
    pub provider_tag: Option<String>,
    pub tier: CapabilityTier,
    pub source_group: ModelSourceGroup,
    pub is_recommended: bool,
    pub subtitle: Option<String>,
}

pub fn clean_display_model_name(raw_id: &str, display_hint: Option<&str>) -> (String, Option<String>);
pub fn infer_capability_tier(raw_id: &str) -> CapabilityTier;
pub fn merge_and_filter_models(
    provider_id: &str,
    remote_models: Option<&[DiscoveredModelRaw]>,
    selected_model_id: Option<&str>,
    search_query: &str,
) -> Vec<NormalizedModelItem>;
```

```rust
// crates/holm-model-hub/src/diagnostics.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransportErrorKind {
    None,
    TimedOut,
    CannotConnect,
    NetworkOffline,
    TlsFailure,
    AppTransportSecurity,
    Cancelled,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LlmErrorCategory {
    MissingCredentials,
    InvalidApiKey,
    PermissionDenied,
    InsufficientQuota,
    RateLimited,
    ModelOrEndpointNotFound,
    BadRequestOrUnsupportedModel,
    Timeout,
    NetworkUnreachable,
    TlsError,
    ServerOverloaded,
    InvalidResponse,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LlmMappedError {
    pub category: LlmErrorCategory,
    pub http_status: Option<u16>,
    pub title: String,
    pub message: String,
    pub actionable_hint: String,
    pub retryable: bool,
}

pub fn map_llm_error(
    protocol: ProtocolFamily,
    http_status: Option<u16>,
    raw_body: &str,
    transport_error: TransportErrorKind,
) -> LlmMappedError;
```

---

### 7.2 UniFFI 绑定扩展 (`crates/holm-ffi`)

在 [`crates/holm-ffi/Cargo.toml`](../crates/holm-ffi/Cargo.toml) 新增 `holm-model-hub = { path = "../holm-model-hub" }`，并在 `crates/holm-ffi/src/model_hub.rs`（由 `lib.rs` 导出）暴露严格扁平的 `Ffi*` Record / Enum（零 `serde_json::Value`、零递归）与纯同步 `#[uniffi::export]` 函数：

#### 7.2.1 具体解析结果枚举（替代泛型 Result，参照 `FfiShapeStep` 模式）

```rust
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiChatParseOutcome {
    Parsed { content: String },
    Failed { error: FfiLlmMappedError },
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiModelsParseOutcome {
    Parsed { models: Vec<FfiDiscoveredModelRaw> },
    Failed { error: FfiLlmMappedError },
}
```

#### 7.2.2 UniFFI 导出函数清单

| UniFFI 导出函数 | 入参 | 返回值 | 说明 |
| --- | --- | --- | --- |
| `hub_list_presets()` | — | `Vec<FfiProviderPreset>` | 含 6 云端 + 2 本机元数据与精选列表 |
| `hub_sniff_api_key(raw_key: String)` | `raw_key` | `FfiKeySniffResult` | 前缀嗅探 + 脱敏掩码（`sk-...9a2f`） |
| `hub_mask_api_key(raw_key: String)` | `raw_key` | `String` | 通用密钥脱敏掩码 |
| `hub_normalize_base_url(raw_url: String)` | `raw_url` | `Result<String, HolmFfiError>` | URL 合法性、尾斜杠与误粘贴后缀清洗 |
| `hub_build_chat_request(params: FfiChatRequestParams)` | 扁平请求参数 | `Result<FfiLlmHttpRequestSpec, HolmFfiError>` | 三协议对话请求构建（含推理/思考/8192 适配） |
| `hub_build_probe_request(protocol, base_url, model_id, has_api_key, is_reasoning_model)` | 扁平参数 | `Result<FfiLlmHttpRequestSpec, HolmFfiError>` | 最小探活请求构建（含推理/思考 token 适配） |
| `hub_build_models_request(protocol, base_url, has_api_key)` | 扁平参数 | `Result<FfiLlmHttpRequestSpec, HolmFfiError>` | `/models`（含 `?pageSize=1000`/`?limit=1000`）请求构建 |
| `hub_parse_chat_response(protocol, raw_body)` | `protocol`, `raw_body` | `FfiChatParseOutcome` | 解析三大协议回复文本与 `finishReason` |
| `hub_parse_models_response(protocol, raw_body)` | `protocol`, `raw_body` | `FfiModelsParseOutcome` | 解析远端 `/models` |
| `hub_parse_ollama_tags(raw_body)` | `raw_body` | `FfiModelsParseOutcome` | 解析 Ollama `/api/tags` |
| `hub_clean_model_name(raw_id, display_hint)` | `raw_id`, `Option<String>` | `FfiCleanedModelName` | `{ display_name, provider_tag }` |
| `hub_merge_and_filter_models(...)` | `provider_id`, `Option<Vec<FfiDiscoveredModelRaw>>`, `Option<String>`, `search_query` | `Vec<FfiNormalizedModelItem>` | 双层合并、分组与搜索过滤 |
| `hub_map_llm_error(protocol, http_status, raw_body, transport_kind)` | 原始错误上下文 | `FfiLlmMappedError` | 全量错误人话映射 |

> 注：UniFFI 生成 Swift 枚举时会将 Rust `ProtocolFamily::OpenAiCompatible` 转为 `FfiProtocolFamily.openAiCompatible`（小写 `i`）。Swift 侧的 `ModelHubCoreClient` 负责在 FFI 边界将其显式双向映射为 Swift 领域枚举 `ProtocolFamily.openAICompatible`，保证内部 Swift API 命名完全一致。

---

### 7.3 Swift 接口与组件契约 (`HolmKit` & `HolmApp`)

#### 7.3.1 文件布局与无依赖环规划
```text
apple/HolmKit/Sources/HolmKit/
├── Bridge/                                 # [WS-B] 桥接类型、存储、探测、HTTP 客户端（零 UI 依赖）
│   ├── ModelHubBridgeTypes.swift           # ProtocolFamily, CapabilityTier, LlmMappedError, LlmHubError, DiscoveredModelRaw, LocalDiscoverySnapshot, ConnectionProbeResult, ActiveProfileSnapshotBox (使用 Synchronization.Mutex)
│   ├── KeychainStore.swift                 # 保留 SecretStore 协议与 KeychainStore
│   ├── FileSecretStore.swift               # POSIX open(O_CREAT|O_EXCL, 0o600) + rename + Mutex
│   ├── PlatformSecretStore.swift           # SecCodeCopyStaticCode + SecCodeCopySigningInformation 自适应路由
│   ├── ModelHubCoreClient.swift            # 桥接 HolmCoreFFI Model Hub 函数的协议与 Live 实现（含 FfiProtocolFamily 双向映射）
│   ├── LocalDiscoveryService.swift         # <500ms Env 与禁代理隔离 localhost 并行探测
│   ├── LlmHttpClient.swift                 # 多协议 URLSession + LlmCompleting & LlmSessionProviding + 测速
│   ├── OpenAICompatibleClient.swift        # 保留 LlmCompleting / OpenAIProviderPreset 等旧类型（严禁标 @available deprecated，以免 -warnings-as-errors 破坏现有测试），新增 LlmSessionProviding 默认扩展
│   └── ShaperCoordinator.swift             # [WS-C] runStepLoop 开始时调用 makeSessionClient() 锁定本轮模型快照
├── ModelHub/                               # [WS-C] Profile 状态中心与 UI
│   ├── ModelHubTypes.swift                 # ModelProfile, ModelProfileDraft, ProfileSourceKind, ReadinessState, CachedModelList
│   ├── ModelHubStore.swift                 # @Observable @MainActor 状态中心 + 5 分钟缓存 + 同步初始化迁移 (可注入 UserDefaults)
│   ├── ModelQuickSwitcher.swift            # 顶栏 1 秒切模胶囊 + Popover/Menu
│   └── ModelHubSettingsView.swift          # 三层渐进式配置界面
apple/HolmApp/Shared/
└── ByokSettingsView.swift                  # [WS-C] 转发包装至 ModelHubSettingsView（保持调用稳定）
```

#### 7.3.2 核心 Swift 协议与签名（Swift 6.3.3 严格并发兼容）

```swift
import Foundation
import Synchronization

// 1. 错误包装（满足 LocalizedError，使 ShaperCoordinator 展示可读中文提示）
public struct LlmHubError: Error, LocalizedError, Sendable, Equatable {
    public let mapped: LlmMappedError

    public init(_ mapped: LlmMappedError) {
        self.mapped = mapped
    }

    public var errorDescription: String? {
        "\(mapped.title)：\(mapped.actionableHint)"
    }
}

// 2. 线程安全的活跃配置快照容器（Swift 6 原生 Synchronization.Mutex，无需 @unchecked Sendable）
public final class ActiveProfileSnapshotBox: Sendable {
    public struct Snapshot: Sendable, Equatable {
        public let profileId: String
        public let protocolFamily: ProtocolFamily
        public let baseURL: String
        public let modelId: String
        public let requiresAPIKey: Bool
        public let temperature: Double
        public let secretAccount: String
        public let customHeaders: [String: String]
        public let sensitiveHeaderAccounts: [String: String]
    }

    private let state: Mutex<Snapshot?>

    public init(initial: Snapshot? = nil) {
        self.state = Mutex(initial)
    }

    public func current() -> Snapshot? {
        state.withLock { $0 }
    }

    public func update(_ snapshot: Snapshot?) {
        state.withLock { $0 = snapshot }
    }
}

// 3. 会话快照锁定协议（确保 Shaper 单轮 1..3 次自愈始终使用起始模型）
public protocol LlmSessionProviding: LlmCompleting {
    func makeSessionClient() -> any LlmCompleting
}

public extension LlmCompleting {
    func makeSessionClient() -> any LlmCompleting { self }
}

// 4. 多协议客户端（替代 OpenAICompatibleClient 并兼容 LlmCompleting）
public struct LlmHttpClient: LlmSessionProviding, Sendable {
    public init(
        snapshotProvider: @escaping @Sendable () -> ActiveProfileSnapshotBox.Snapshot?,
        secretStore: any SecretStore,
        core: any ModelHubCoreClient = LiveModelHubCoreClient(),
        session: URLSession = .shared
    )

    public func makeSessionClient() -> any LlmCompleting
    public func complete(system: String, user: String) async throws -> String

    /// `apiKeyOverride`:
    /// - `nil`: 从 SecretStore 按 profile/account 读取；
    /// - `""`（空/纯空白）: 明确视为未提供密钥，禁止回退读取 SecretStore。
    public func probeConnection(
        protocolFamily: ProtocolFamily,
        baseURL: String,
        modelId: String,
        requiresAPIKey: Bool,
        secretAccount: String?,
        apiKeyOverride: String?,
        customHeaders: [String: String],
        sensitiveHeaderAccounts: [String: String]
    ) async -> ConnectionProbeResult

    public func fetchModels(
        protocolFamily: ProtocolFamily,
        baseURL: String,
        requiresAPIKey: Bool,
        secretAccount: String?,
        apiKeyOverride: String?,
        customHeaders: [String: String],
        sensitiveHeaderAccounts: [String: String]
    ) async throws -> [DiscoveredModelRaw]
}

// 5. 平台探测服务（<500ms 预算，独立禁代理 URLSession）
public protocol LocalDiscoveryProviding: Sendable {
    func discoverAll() async -> LocalDiscoverySnapshot
}

// 6. ModelHubStore (@Observable @MainActor)
@Observable
@MainActor
public final class ModelHubStore {
    public private(set) var profiles: [ModelProfile]
    public private(set) var activeProfileId: String?
    public private(set) var readinessByProfileId: [String: ReadinessState]
    public private(set) var discoverySnapshot: LocalDiscoverySnapshot
    public private(set) var isDiscovering: Bool
    public private(set) var modelsByCacheKey: [String: CachedModelList]

    public init(
        secretStore: any SecretStore,
        core: any ModelHubCoreClient = LiveModelHubCoreClient(),
        discoveryService: any LocalDiscoveryProviding = LocalDiscoveryService(),
        httpClient: LlmHttpClient? = nil,
        profilesDirectoryURL: URL? = nil,
        userDefaults: UserDefaults = .standard,
        signingStatusProvider: any SigningStatusProvider = MacSecuritySigningStatusProvider(),
        activeSnapshotBox: ActiveProfileSnapshotBox = ActiveProfileSnapshotBox()
    ) // 同步加载 model_profiles.json 并完成老配置迁移，立即可用

    public var activeProfile: ModelProfile? { ... }
    public var activeReadiness: ReadinessState { ... }

    public func bootstrapAndDiscover() async
    public func refreshLocalDiscovery() async
    public func switchActiveProfile(id: String)
    public func switchActiveModel(modelId: String)
    public func upsertProfile(
        _ draft: ModelProfileDraft,
        apiKeyInput: String?,
        sensitiveHeaderValues: [String: String]
    ) throws -> ModelProfile
    public func deleteProfile(id: String) throws
    public func importEnvDiscoveryAsProfile(_ item: EnvKeyDiscovery) throws -> ModelProfile
    public func importLocalServiceAsProfile(_ item: LocalServiceDiscovery, preferredModelId: String?) throws -> ModelProfile
    public func testConnection(profileId: String) async -> ConnectionProbeResult
    public func testDraftConnection(_ draft: ModelProfileDraft, apiKeyInput: String?, sensitiveHeaderValues: [String: String]) async -> ConnectionProbeResult
    public func refreshModels(for profileId: String, force: Bool) async
    public func refreshDraftModels(
        providerId: String,
        protocolFamily: ProtocolFamily,
        baseURL: String,
        requiresAPIKey: Bool,
        secretAccount: String?,
        apiKeyInput: String?,
        customHeaders: [String: String],
        sensitiveHeaderAccounts: [String: String],
        force: Bool
    ) async
}
```

#### 7.3.3 `HolmAppModel` 集成要点
- `HolmAppModel.secretStore` 类型由固定 `KeychainStore` 升级为 `any SecretStore`（默认通过 `PlatformSecretStore.makeDefault()` 构建）。
- `HolmAppModel` 持有 `public let modelHub: ModelHubStore` 与 `private let activeSnapshotBox: ActiveProfileSnapshotBox`。
- `HolmAppModel.bootstrapAndLoad()` 在启动时并行触发 `modelHub.bootstrapAndDiscover()`，**不阻塞 `store.loadIslands()`**。
- `ShaperCoordinator` 构造函数继续接收 `any LlmCompleting`（即 `LlmHttpClient` 实例），并在 `runStepLoop` 开始时通过 `llmClient.makeSessionClient()` 锁存会话起始模型快照。
- 将原 `HolmAppModel.applyPreset(_:)` / `loadStoredApiKey()` / `saveApiKey(_:)` 收口或转发至 `modelHub`（兼容现有代码编译），新配置一律通过 `ModelHubStore` 管理。

---

## 8. 界面布局与交互细节规范

### 8.1 三层渐进式 `ModelHubSettingsView` 结构

```text
┌────────────────────────────────────────────────────────────────┐
│ 模型与渠道中心 (Model Hub)                            [完成]   │
├────────────────────────────────────────────────────────────────┤
│ [Layer 1: 本机与环境自动发现] (仅在检测到有效项时展开)          │
│   ● Ollama（本机在线 · 3 个模型）        [一键启用] [刷新]      │
│   ● 环境变量 OPENAI_API_KEY (sk-...9a2f) [一键启用]             │
│   (未发现时折叠为单行提示：macOS 从 Finder 启动不读取 ~/.zshrc)  │
├────────────────────────────────────────────────────────────────┤
│ [已保存配置 Profile 栏]                                         │
│   [✓ 日常极速 (GPT-4.1 Mini) ●]  [强推理塑形 ●]  [+ 新建配置]   │
├────────────────────────────────────────────────────────────────┤
│ [Layer 2: 选择厂商 & 填写 Key]                                  │
│   厂商网格（6 大一等公民卡片）：                                │
│   [OpenAI] [Claude] [Gemini] [DeepSeek] [百炼 Qwen] [OpenRouter]│
│                                                                │
│   API Key：[ •••••••••••••••••••••••• ]  [获取 Key ↗] [测试连接] │
│   ↳ 仅用户主动编辑触发嗅探：sk-ant-... 识别 Anthropic           │
│   ↳ sk-... 提示快捷切换：[OpenAI] [DeepSeek] [百炼]             │
│                                                                │
│   模型选择：[ Claude Sonnet 4 (Balanced) ▾ ]  [刷新列表]       │
│     ├─ 搜索模型...                                              │
│     ├─ 精选推荐：Claude Haiku (Fast) / Sonnet 4 / Opus 4       │
│     ├─ 全部可用模型（自动清洗名 + 原始 ID 副标）                 │
│     └─ 底部：手动输入自定义 Model ID...                         │
│                                                                │
│   就绪状态条：● 已就绪 · 延迟 248 ms（或可操作中文错误指引卡片）│
├────────────────────────────────────────────────────────────────┤
│ ▸ [Layer 3: 高级 / 自定义兼容网关] (默认折叠，支持敏/非敏头隔离) │
└────────────────────────────────────────────────────────────────┘
```

### 8.2 顶栏 1 秒切模胶囊 (`ModelQuickSwitcher`)

- **视觉规范**：复用 [`DesignTokens.swift`](../apple/HolmKit/Sources/HolmKit/DesignSystem/DesignTokens.swift) 圆角与语义色（`DesignTokens.Radius.pill`、`DesignTokens.toneColor(.positive/.warning/.critical)`）。
- **状态文案**：
  - 已就绪：`🟢 日常极速 · GPT-4.1 Mini`（空间紧凑时仅显示模型短名 `GPT-4.1 Mini`）；
  - 本机离线：`🟠 本机 Ollama · 离线`；
  - 未配置：`⚪ 未配置模型`。

---

## 9. 可并行开发拆解（Workstreams）与测试验收标准

### 9.1 并行子任务切分（无依赖环）

各子任务严格隔离文件路径：**WS-A** 与 **WS-B** 可在本文档冻结后**立即完全并行**启动；**WS-C** 依赖 WS-B 桥接类型，可同步开发 UI 骨架并随后合流；**WS-D** 负责全链端到端集成测试、脚本/ATS 完善与整库门禁验证。

| Workstream | 独占文件范围 | 交付内容 | 依赖关系 |
| --- | --- | --- | --- |
| **WS-A：Rust 模型中枢、FFI 与 XCFramework** | `Cargo.toml`, `crates/holm-model-hub/**`, `crates/holm-ffi/Cargo.toml`, `crates/holm-ffi/src/lib.rs`, `crates/holm-ffi/src/model_hub.rs`, `crates/holm-ffi/tests/**`, `apple/HolmKit/Sources/HolmCoreFFI/holm_ffi.swift`, `apple/Frameworks/HolmCore.xcframework`（通过 `./scripts/build-xcframework.sh` 刷新） | Preset 注册表、Key 嗅探/掩码、三协议 + Ollama 编解码（含推理/思考/`8192`/`finishReason`/分页）、词边界名清洗与过滤、错误人话映射（含 ATS）、具体 `FfiChatParseOutcome`/`FfiModelsParseOutcome` 导出与 `cargo test` | 无外部依赖，立即开工 |
| **WS-B：Swift 桥接类型、零弹窗存储、探测与 HTTP 客户端** | `apple/HolmKit/Sources/HolmKit/Bridge/{ModelHubBridgeTypes,FileSecretStore,PlatformSecretStore,LocalDiscoveryService,LlmHttpClient,ModelHubCoreClient,OpenAICompatibleClient}.swift`, `apple/HolmKit/Tests/HolmKitTests/{FileSecretStoreTests,LocalDiscoveryServiceTests,LlmHttpClientTests}.swift` | `Mutex` 并发保护、POSIX `O_CREAT\|O_EXCL` `0700/0600` + `rename` 存储、`SecCodeCopyStaticCode` 路由、`<500ms` 禁代理探测、统一 `LlmCompleting` + `LlmSessionProviding`、`LlmHubError`（禁加 `@available deprecated`）及对应单测 | 可先以 `ModelHubCoreClient` 协议并行开发并单测；Live 实现待 WS-A 产物 |
| **WS-C：多 Profile Store、三层 UI 与 App 集成** | `apple/HolmKit/Sources/HolmKit/ModelHub/**`, `apple/HolmKit/Sources/HolmKit/Bridge/ShaperCoordinator.swift`, `apple/HolmKit/Sources/HolmKit/Shaper/ShaperOverlayView.swift`, `apple/HolmApp/**`, `apple/HolmKit/Tests/HolmKitTests/ModelHubStoreTests.swift` | `ModelHubStore`（`UserDefaults` 注入 + 同步大小写迁移 + 5 分钟缓存 + 删除回收）、`ModelHubSettingsView`（编辑态嗅探隔离）、`ModelQuickSwitcher`、`ShaperCoordinator` 会话快照锁定、`HolmAppModel` 与双端顶栏集成及 Store 单测 | 依赖 WS-B `Bridge` 公开类型与协议 |
| **WS-D：脚本、ATS 打包、跨端联调与门禁验收** | `scripts/package-macos-app.sh`, `scripts/run-macos.sh`, `apple/HolmKit/Tests/HolmKitTests/ModelHubIntegrationTests.swift` | `Info.plist` 增加 `NSAllowsLocalNetworking`、`run-macos.sh` 支持 `open --env` 透传、Live UniFFI + `ShaperCoordinator` 三协议联调测试、全量 `./scripts/check.sh --with-xcframework` 与 ad-hoc 无弹窗打包回归 | 依赖 WS-A + B + C 合流 |

---

### 9.2 完整测试与验收矩阵

#### A. Rust 单元测试 (`cargo test --workspace`)
1. **Preset 完整性**：校验 6 大官方厂商均有合法 `https://` `default_base_url`；所有来源的 `default_model_id == ""`，所有目录模型 `is_default == false`；Gemini 包含 `gemini-2.5-flash-lite` (`Fast`)，本地服务 `requires_api_key == false`。
2. **Key 前缀嗅探与脱敏**：
   - `sk-ant-api03-xxxx` → `Exact("anthropic")`
   - `AIzaSyDxxxx` → `Exact("gemini")`
   - `sk-or-v1-xxxx` → `Exact("openrouter")`
   - `sk-proj-xxxx` / `sk-1234567890` → `Ambiguous(["openai", "deepseek", "dashscope"])`
   - `custom-token` → `Unknown`
   - `mask_api_key`: 长 Key 返回 `sk-...9a2f`（保留前 3 后 4），极短 Key（`< 8` 字符）返回全掩码 `***`，绝不泄漏中间片段。
3. **三协议请求构造与响应解析**：
   - `normalize_base_url`：自动剥离 `/chat/completions`、`/messages`、`:generateContent` 误粘贴后缀，确保 `/models` 路径正确；
   - OpenAI Compatible：常规模型校验 `BearerAuthorization`、`POST .../chat/completions`、`GET .../models`；**OpenAI 推理模型 (`o4-mini` / `o3` / `o1`) 校验省略 `temperature` 且探活使用 `"max_completion_tokens": 256`**；
   - Anthropic Messages：校验 `XApiKey` + `anthropic-version: 2023-06-01` + 默认 `max_tokens: 8192`（探活 `16`）、空 `system_prompt` 时省略 `system` 字段、`GET .../models?limit=1000`、`content[].text` 拼接；
   - Gemini REST：校验 `XGoogApiKey`（确认 **URL 中不含 `?key=`**）、`models/{id}:generateContent`、空 `system_prompt` 省略 `systemInstruction`、探活 `maxOutputTokens: 256`、跳过 `thought: true` 分段、**拦截 `candidates[0].finishReason == "SAFETY"` / `"RECITATION"`**、解析 `GET .../models?pageSize=1000` 并过滤 `generateContent`；
   - Ollama `/api/tags` 解析多模型与参数规模元数据（含空数组 `[]` 正常解析）。
4. **模型名清洗、词边界档位与双层合并**：
   - `models/gemini-2.5-flash` → `"Gemini 2.5 Flash"`
   - `claude-sonnet-4-20250514` → `"Claude Sonnet 4"`
   - `anthropic/claude-sonnet-4` → `display_name: "Claude Sonnet 4"`, `provider_tag: Some("anthropic")`
   - `infer_capability_tier`：`gpt-4o` → `Balanced`（不被 `o` 误判），`gemini-2.5-pro-lite` → `Fast`（`Fast` 优先），`o4` / `claude-opus-4` / `gemini-2.5-pro` → `Reasoning`；而在 `merge_and_filter_models("openai", ...)` 中，`o4-mini` 继承 Preset 精选定义显式标注的 `Reasoning`；
   - 远端模型失败降级仅保留精选清单；远端成功时精选元信息准确合并且搜索关键词不区分大小写过滤生效。
5. **全量报错映射**：模拟 OpenAI 401/429(`insufficient_quota` vs `rate_limit_exceeded`)/404/400、Anthropic 401/529(`overloaded_error`)、Gemini 400/403(`PERMISSION_DENIED`)、传输层 `TimedOut` / `CannotConnect` / `TlsFailure` / `AppTransportSecurity`，断言输出可读中文标题与指引且**不包含原始 JSON 花括号泄漏**。

#### B. Swift 单元测试 (`swift test --package-path apple -Xswiftc -warnings-as-errors`)
1. **HTTP 协议与错码覆盖 (`LlmHttpClientTests` + `MockURLProtocol`)**：
   - 三协议请求头（含 `customHeaders` 与来自 `SecretStore` 的 `sensitiveHeaderAccounts` 注入，且拒绝含 `\r\n` 或覆盖鉴权头的非法 Header）、URL 与 JSON 体端到端断言；
   - 模拟 HTTP `401` / `429`（额度 vs 限流）/ `500` / `URLError(.timedOut)` / `URLError(.cannotConnectToHost)` / `URLError(.appTransportSecurityRequiresSecureConnection)`，验证抛出 `LlmHubError`（`errorDescription` 可读中文）且测速返回正整数 `latencyMs`；
   - 验证 `apiKeyOverride == ""` 时禁止回退读 `SecretStore`；
   - 验证 `/models` 5 分钟缓存命中不重复发包，强制刷新触发新网络请求；拉取失败降级返回精选列表。
2. **本机 `<500ms` 并行禁代理发现 (`LocalDiscoveryServiceTests`)**：
   - 模拟 Ollama 离线（超时或连接拒绝）+ LM Studio 在线，验证总发现耗时严格 `< 500ms` 且不阻塞主线程，仅展示在线的 LM Studio；验证探测配置 `connectionProxyDictionary == [:]`；
   - 模拟 Ollama 在线但模型列表为空 `[]`，验证 `importLocalServiceAsProfile` 保持 `modelId = ""` 且状态为 `.unconfigured`；
   - 模拟 `EnvironmentProviding` 注入 `ANTHROPIC_API_KEY`，验证发现结果仅含脱敏预览，点击启用后密钥持久化写入 `SecretStore`。
3. **零弹窗 `PlatformSecretStore` 与 `FileSecretStore` (`FileSecretStoreTests`)**：
   - 使用隔离临时目录验证 `FileSecretStore` 创建目录权限为 `0o700`、密钥文件权限为 `0o600`（`open(O_CREAT|O_EXCL, 0o600)` + `rename`），且并发读写通过 `Synchronization.Mutex` 在 Swift 6 严格并发下无竞态；
   - 验证即使外部将文件权限改为 `0o644`，下次读取后自动收紧为 `0o600`；
   - 注入 `StubSigningStatusProvider` 分别测试 `.adHocOrUnsigned`（路由到 `FileSecretStore`，零 Keychain 调用）与 `.stableTeamSigned`（路由到 `KeychainStore`）。
4. **严格就绪绿灯、老迁移、防误触与多 Profile 热切换 (`ModelHubStoreTests`)**：
   - 仅选中 Preset 但未填 Key 时，`readiness == .unconfigured`（绝不标绿）；
   - 修改 Key / URL / Model 或 `switchActiveModel` 后，`lastVerifiedLatencyMs` 与 `lastVerifiedAtMs` 立即重置为 `nil`；
   - 删除活跃 Profile 时清空选择，重启后仍不自动启用剩余 Profile，且按引用计数安全清理 `SecretStore`；
   - 注入独立 `UserDefaults`，验证老版 `"openAI"` / `"deepSeek"` / `"openRouter"` / `"ollama"` 驼峰预设名同步正确映射为小写 `providerId` 并迁移成功，且同端口 `localhost` 与 `127.0.0.1` 正确去重；
   - 验证程序化回填不触发 Key 嗅探，且已有非空 Profile 遇到不同厂商 Key 时弹确认芯片不强覆写。
5. **跨端联调 (`ModelHubIntegrationTests`)**：
   - 联合 Live `HolmCoreFFI` + `ShaperCoordinator` + `MockURLProtocol` 验证分别使用 OpenAI / Anthropic / Gemini 完成 `beginShape -> stepShape -> ReadyForPreview` 闭环；
   - 验证 `ShaperCoordinator` 在第 1 轮 LLM 请求期间外部切换活跃 Profile 时，第 2 轮自愈仍锁定起始 `makeSessionClient()` 快照，且 `.preview` 态切模不丢失已有沙箱预览。

#### C. 构建与端到端交付门禁
1. 运行 `./scripts/check.sh --with-xcframework` 全绿通过（`cargo fmt`、`cargo clippy -D warnings`、`cargo test`、`swift test -warnings-as-errors`（含现有 25 个测试零告警）、macOS App 构建、iOS 18 Simulator 编译与 `HolmApp` iOS typecheck）。
2. 运行 `./scripts/package-macos-app.sh` 生成 ad-hoc 签名的 `build/Holm.app`：
   - 配置 OpenAI / Anthropic / Gemini / Ollama 中的任意渠道保存 Key；
   - 重新运行 `./scripts/package-macos-app.sh` 覆盖重建并二次启动 `build/Holm.app`，**验证全程零 Keychain 系统弹窗、已存 Key 完整保留、顶栏切模胶囊立即可用**；
   - 验证通过 `OPENAI_API_KEY=sk-... ./scripts/run-macos.sh` 启动可立即在 Layer 1 检测到环境变量；
   - 检查 `export_island_json` 导出内容与系统日志中不包含任何 API Key 明文或敏感头明文。
