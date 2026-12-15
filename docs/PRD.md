# DraftWhisper PRD（v0.2.0）

**版本：** v0.2.0
**产品名称：** DraftWhisper
**中文名称：** 稿语（暂定）
**产品类型：** AI 桌面配音工作台（Desktop AI Voice Workspace）
**目标平台：** macOS（优先）与 Windows
**文档状态：** v0.2.0 版本；MVP、CLI/MCP 与共享核心引擎已交付，路线图持续更新

---

# 1. 产品概述

## 1.1 产品简介

DraftWhisper 是一款面向视频创作者的 AI 配音桌面工具。

不同于传统 TTS 网站，DraftWhisper 不追求复杂的编辑能力，而是专注于优化视频创作中最频繁的一段工作流：

**修改一句文案 → 重新生成 → 试听 → 放进剪辑软件。**

产品将以一个常驻桌面的悬浮窗口存在，与剪映、Premiere、Final Cut 等剪辑软件配合使用，帮助创作者快速完成 AI 配音。

---

## 1.2 产品定位

一句一句管理你的配音。

不是：

* AI 助手
* 文档编辑器
* TTS 网站

而是：

**AI Voice Workspace**

---

# 2. 产品目标

MVP 只验证一件事情：

> 是否能够让创作者的配音修改效率远高于网页 TTS。

目标：

* 极低操作成本
* 快速重新生成
* 快速试听
* 快速拖入剪辑软件

---

# 3. 用户画像

目标用户：

* AI 视频创作者
* Bilibili UP 主
* 自媒体博主
* 知识分享创作者
* AI 教程创作者

典型使用流程：

```
写稿 → 开始剪视频 → 发现一句需要修改 → 修改文本 → 重新生成 → 试听 → 下载 → 拖入剪辑软件 → 继续剪辑
```

---

# 4. MVP 范围

本版本仅完成最核心能力。

## 包含

✓ 导入口播稿

✓ 按行分句

✓ 调用 TTS API

✓ 自动生成

✓ 播放试听

✓ 单句重新生成

✓ 拖拽导出音频

✓ 本地缓存

✓ 设置页

✓ 本地项目管理

✓ 最近 5 个音频版本

✓ 声音设计与声音克隆

✓ 多 Provider 架构（MiMo、Fish Audio、第三方自定义配置）

---

## 不包含

✕ AI 智能断句

✕ 云同步

✕ 波形编辑

✕ 时间轴

✕ 字幕

✕ Agent

---

# 5. 用户流程

```
导入口播稿 → 按行分句 → 自动生成全部音频 → 试听 → 修改其中一句 → 重新生成这一句 → 拖入剪辑软件 → 完成
```

---

# 6. 功能设计

## 6.1 导入文本

支持：

* 粘贴文本
* txt 文件

导入后：

按换行拆分为句子，忽略空行。

---

## 6.2 按行分句

按照换行拆分：

```
今天我们学习 Agent。

它是什么？

其实很简单。
```

每一行对应一个句子，首尾空白会被去除，空行会被忽略。

例如：

```
今天我们学习 Agent。

它是什么？

其实很简单。
```

导入结果：

```
① 今天我们学习 Agent。

② 它是什么？

③ 其实很简单。
```

---

## 6.3 自动生成

分句完成后：

自动开始生成。

状态：

```
等待 → 生成中 → 完成 → 失败
```

生成完成：

自动缓存到本地。

---

## 6.4 单句 Item

每一句都是独立对象。

显示：

* 文本
* 状态
* 播放
* 重新生成
* 拖拽

---

## 6.5 导演模式

工具栏提供会话级的“导演模式”开关，仅在已选择音色的 MiMo 基础音色下可用。

关闭时点击句子编辑按钮，默认聚焦并全选句子文本；打开时默认展开并聚焦该句的导演指令输入框，光标位于已有内容末尾。两种输入框都支持 Enter 保存、Shift+Enter 换行和 Esc 取消；一次编辑只触发一次重新生成。导演模式不写入项目或设置数据，切换到不支持的服务商或模式时自动关闭。

---

## 6.6 播放

点击：

▶︎

立即试听。

只能播放当前句。

再次点击停止。

---

## 6.7 编辑

点击文本即可编辑。

修改以后：

状态变成：

```
待生成
```

自动触发重新生成。

新版本成为当前音频，旧版本进入最近 5 个版本的历史记录。

---

## 6.8 拖拽

每一句支持：

直接拖拽。

拖到：

* 剪映
* Premiere
* DaVinci
* Final Cut

即可导入。

> MVP 不实现真正的音频剪贴板复制，而是优先保证拖拽体验。

---

## 6.9 本地缓存

所有生成音频缓存到：

```
AppData/

audio/

001.wav

002.wav
```

重新生成会创建带时间戳的新文件。每句保留最近 5 个版本，可在句子卡片中切换；
超出上限、删除项目、删除或重写句子时自动清理不再引用的缓存文件。

---

## 6.10 设置

Settings 是整个应用的设置中心。当前包含通用设置、生成设置和模型与 API 三个分区。
Provider 使用可扩展注册结构，当前注册已完成真实适配的 MiMo、Fish Audio，以及使用 OpenAI SDK 兼容语音协议的第三方自定义配置。

页面结构：

* 通用设置：跟随系统、简体中文、English，可立即切换并持久化
* 生成设置：1–16 的并发生成步进器
* 模型与 API：顶部添加按钮和默认折叠的配置卡片
* 编辑弹窗包含配置名称、Provider、Base URL、API Key、可编辑音色列表、能力开关与可编辑模型 ID
* 切换预置 Provider 时自动填充默认 Base URL、能力、模型和音色，填充值仍可修改
* 自定义配置不预填厂商地址、模型或音色；用户自行填写第三方完整 Endpoint URL、API Key、模型 ID 与音色 ID，应用不补全或改写路径
* 三项能力可分别发起真实合成测试；声音克隆测试支持选择或导入 WAV/MP3 样本
* API Key 按配置 ID 隔离存储在 macOS Keychain，不进入 localStorage
* 第一张配置自动成为默认配置；项目可以选择不同配置
* 能力配置包含声音设计库和声音克隆库；两类资源均可创建多条并在项目设置中快速切换
* 声音设计保存名称与提示词，可生成、播放试听，并通过资源 ID 保持项目引用一致
* 克隆样本保存名称、格式、大小和时长，可播放、重命名或删除
* 克隆样本必须为签名有效的 WAV/MP3、Base64 后小于 10 MB且时长小于 30 秒

用户修改 Base URL、API Key 或模型 ID 后，对应测试结果立即失效。错误显示在对应能力或编辑弹窗内。
项目级 Voice、声音设计描述、声音克隆样本和全局演绎指令继续在脚本编辑器中配置。

---

## 6.11 声音模式

MiMo 支持三个 TTS 模式；Fish Audio 与第三方自定义配置当前接入基础音色模式。下表是新建配置时的默认值，用户可在 Settings 中修改：

| Provider | 模式 | 模型 |
| --- | --- | --- |
| MiMo | 基础音色 | `mimo-v2.5-tts` |
| MiMo | 声音设计 | `mimo-v2.5-tts-voicedesign` |
| MiMo | 声音克隆 | `mimo-v2.5-tts-voiceclone` |
| Fish Audio | 基础音色 | `s2.1-pro-free` |
| 自定义配置 | 基础音色 | 用户填写 |

声音设计：

* 用户输入声音描述，描述不能为空
* 描述通过 `role: user` 发送，待合成文本通过 `role: assistant` 发送

声音克隆：

* 支持导入和复用 WAV、MP3 样本
* 导入时校验文件扩展名、真实文件签名和 Base64 Data URI 大小
* 完整 Data URI 不得超过 10 MB
* 样本以 `data:{MIME};base64,{DATA}` 形式传给 MiMo
* 用户可输入自由文本的演绎指令；该字段可选，不提供预设选项
* 支持输入试听文案并生成独立试听；试听文件不进入项目句子和历史版本
* 删除样本时清除所有本地项目中对该样本的引用

模式、模型或必填配置不匹配时，批量生成和单句重新生成均禁用并显示原因。

---

# 7. UI 设计

## 设计原则

关键词：

* Apple
* Minimal
* Glass
* Floating
* Fast

整体风格：

macOS 原生应用。

---

## 窗口

宽：

420~480px

默认高度：

700px

支持：

* Resize
* Always On Top

---

## 页面结构

```
DraftWhisper

────────────────

导入口播稿

────────────────

Toolbar

Voice

────────────────

Sentence List

────────────────

Status
```

---

## Sentence Card

```
今天我们学习 Agent。

▶︎

↻

☰（拖拽）
```

---

# 8. 设计系统

整体遵循：

Apple Human Interface Guidelines。

设计关键词：

* Liquid Glass
* Vibrancy
* Large Radius
* Soft Shadow
* Blur
* Motion

组件：

GlassButton

GlassCard

GlassInput

GlassToolbar

GlassList

GlassPopover

统一设计语言。

---

# 9. 技术方案

## Desktop

Tauri 2

---

## Frontend

React

TypeScript

Vite

---

## UI

Tailwind CSS

shadcn/ui（作为基础组件）

自定义 Glass Design System

Motion

---

## State

Zustand

---

## Backend

Rust

负责：

* 文件
* 设置
* 拖拽
* 剪贴板
* 缓存
* 系统窗口

---

## Storage

localStorage（项目元数据与设置）

macOS Keychain（API Key）

Audio Files

---

## API

小米 MiMo v2.5 TTS chat-completions 协议；Fish Audio `/v1/tts` REST 协议；第三方自定义配置使用 OpenAI SDK 兼容的 `/v1/audio/speech` 协议

第一版：

支持按 Provider 分发不同协议，并允许修改兼容服务的 Base URL。

---

# 10. 数据结构

Sentence

```
id

text

status

audioPath

audioHistory[]

duration

errorMessage

styleInstruction（逐句导演指令）
```

Project

```
apiConfigId

mode

voiceConfigs:
  basic:
    voice
    performancePrompt
  voice-design:
    presetId
    prompt
  voice-clone:
    sampleId
    samplePath
    performancePrompt

sentences[]（包含最近 5 个 audioHistory 版本）
```

VoiceSample

```
id

name

filePath

format

mimeType

byteSize

encodedSize

createdAt
```

---

# 11. 项目目录

```
DraftWhisper

├── src
│   ├── components
│   ├── features
│   ├── hooks
│   ├── services
│   ├── stores
│   ├── types
│   ├── utils
│   └── assets
│
├── src-tauri
│
├── docs
│   ├── PRD.md
│   ├── ROADMAP.md
│   ├── MVP.md
│   └── UI.md
│
└── public
```

---

# 12. 技术栈

桌面框架：

Tauri 2

语言：

TypeScript

Rust

前端：

React

Vite

样式：

Tailwind CSS

动画：

Motion

UI：

shadcn/ui

状态：

Zustand

代码规范：

Biome

Git：

GitHub

Conventional Commits

---

# 13. MVP 验收标准

用户可以：

✓ 导入口播稿

✓ 按行解析脚本文本（每行一句，忽略空行）

✓ 自动生成全部配音

✓ 播放试听

✓ 修改任意一句

✓ 单独重新生成

✓ 拖拽音频进入剪辑软件

✓ 所有音频自动缓存

✓ 重启软件后配置仍然保留

整个流程无需打开浏览器。

---

# 14. 后续 Roadmap

### v0.1.x 已交付

* MiMo、Fish Audio 与 OpenAI SDK 兼容的自定义 TTS Provider
* 深色模式与中英文界面
* Windows x64 支持，以及 macOS Apple Silicon / Intel 和 Windows 安装包
* 多 API 配置、可复用声音设计与克隆样本、逐句导演指令
* 项目管理、并发生成与每句最近 5 个音频版本

* 常用操作快捷键

### v0.2.0 已交付

* 共享 Rust 核心引擎（`dw-core`），统一承担 TTS 请求、文件锁持久化、音频缓存与凭据存储
* 统一 `draft-whisper` CLI 与内置 stdio MCP，支持工作区音频导出（`manifest.json`）与桌面端实时同步
* `SKILL.md` 与设置页 CLI / Agent 引导、一键安装与卸载
* Kubai Icons 图标迁移、设置页「关于」与开源致谢弹窗、GNU GPL v3.0 协议

### 近期候选

* 自动更新能力
* 菜单栏模式（先根据用户使用场景验证需求）

### v0.5+ 需求验证后再考虑

* AI 智能断句（保留按行编辑作为可预测的默认方式）
* 基于真实音频数据的波形查看或编辑；当前播放动画不代表波形功能
* Provider 插件机制

### 长期探索（暂无版本承诺）

* AI 脚本助手或 Agent 工作流
* 与剪辑时间轴同步
* 云同步

v0.5+ 与长期探索项都是候选方向，不代表版本承诺。优先级以创作者对核心“修改一句、重新生成、试听、交给剪辑”流程的反馈为准。

---

# 产品原则

DraftWhisper 不做一个「功能很多」的软件，而是做一个「让视频创作者几乎不用思考就能完成配音」的工具。

所有功能都遵循三个原则：

1. **更少点击。**
2. **更快反馈。**
3. **更符合剪辑工作流。**
