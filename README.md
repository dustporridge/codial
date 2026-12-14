# Codial

**Codial** 是一个面向大型代码库的**代码理解内核**。它扫描工程源码，抽取调用链、角色分层与依赖关系，输出一份可被程序消费的结构化事实（IR），再通过 HTTP / CLI / MCP 三种方式暴露给 IDE、Web 画布或 AI Agent 使用。

一句话概括：**把「一个几十万行的 Java / Vue 工程」变成「一张 AI 能读懂的调用关系图」**。

---

## 目录

- [核心特性](#核心特性)
- [工作原理](#工作原理)
- [架构](#架构)
- [安装](#安装)
- [快速开始](#快速开始)
- [命令行](#命令行)
- [作为库使用](#作为库使用)
- [支持的技术栈](#支持的技术栈)
- [开发](#开发)
- [文档](#文档)
- [License](#license)

---

## 核心特性

| 能力 | 说明 |
| :-- | :-- |
| **多语言扫描** | 一套内核适配 Java、Python、Vue、React，外加 MyBatis XML 映射文件的符号解析 |
| **调用链还原** | 从 HTTP 入口一路穿透到 Mapper，输出完整 `Entry → Chain → Unit` 链路 |
| **角色分层** | 自动判定每个单元属于入口 / 功能 / 资源 / 数据体 / 支撑层，并附带判定依据 |
| **事实即数据** | 扫描结果统一持久化至 `codial/codial.db`（SQLite），任何人（包括 AI）都能用同一份事实做判断 |
| **单一契约** | HTTP 是客户端与应用服务之间的边界，Web、IDE 插件、Electron 共享同一套 `/api/*` |
| **Agent 友好** | 内置 MCP Server，IDE 里的 Agent 可直接通过 stdio 调用 |
| **数据库无关** | 通过 [tbls](https://github.com/k1LoW/tbls) 读取实际库结构，设计与实际可做差异比对 |

---

## 工作原理

```
    ┌───────────────┐
    │  源码工程目录  │  Java / Python / Vue / React / MyBatis XML
    └───────┬───────┘
            │ ① StackAdapter 扫描
            ▼
    ┌───────────────┐
    │   IR v4 事实   │  L0 原始工程 / L1 基础分类 / L2 功能链路 / L3 业务模块
    │   codial.db    │  SQLite 分层物化（better-sqlite3）
    └───────┬───────┘
            │ ② 角色分类 + 硬规则裁决
            ▼
    ┌───────────────┐
    │  视图 / 分类   │  分层图、关系图、领域视图、上下文包
    └───────┬───────┘
            │ ③ 统一暴露
            ▼
   ┌─────────┼─────────┬──────────┐
   ▼         ▼         ▼          ▼
 Web 画布  IDE 插件   MCP      CLI
```

**第 ① 步：扫描。** 每种语言由一个 `StackAdapter` 负责。适配器只做「词法级」的抽取——类、方法、注解、字段、路由声明——不理解业务，也不做判断。

**第 ② 步：分类。** 原始抽取出来的单元是「平的」。`taxonomy` 模块负责把它们归入角色，并应用硬规则裁决冲突（例如：Service / Mapper / Converter 无论被谁引用，都不能被判定为「数据体」）。每条判定都带 `held`（依据），方便复核。

**第 ③ 步：暴露。** 内核不关心谁在消费它。HTTP Server、CLI、MCP Server 都只是同一份内核之上的薄壳。

---

## 架构

| 位置 | 职责 |
| --- | --- |
| `clients/web` | React 客户端，保留 npm 发行入口 |
| `server/application/src/api` | 客户端契约、操作清单和浏览器 SDK |
| `server/application/rust` | 原生服务端、工作区与 SQLite |
| `server/application/src/expose` | 兼容版 HTTP、CLI、MCP 适配器 |
| `server/application/src/services` | 工作区、扫描、分类与提案管理 |
| `server/application/src/engine` | 内部协议、分析任务客户端与子进程 |
| `server/engine` | Rust 分析库和兼容进程入口 |
| `tooling/client-kit` | 编排开发服务并组装发行包 |
| `tests/integration` | 使用构建产物验证 Web 和服务端 |

全 Rust 服务端已在 Windows x64 通过基础联调，当前处于迁移预览阶段。`server/application/rust` 通过库调用使用 `server/engine`，HTTP、CLI、只读 MCP 和 SQLite 在同一应用中实现。保持现有 TS 兼容版为默认发行入口。参见 [Rust 服务端与验证步骤](docs/dev/Rust服务端.md)、[工程架构](docs/ARCHITECTURE.md)和[发布说明](docs/publishing.md)。

```powershell
npm run server:verify
cd clients/web
npm run dev:rust
```

## 安装

### 环境要求

- **Node.js ≥ 18**（开发建议使用最新 LTS）

### 安装

```bash
git clone https://github.com/dustporridge/codial.git
cd codial
npm install
```

这是一个 npm workspaces monorepo，`npm install` 会一次性安装全部子包依赖。

也可以直接从 npm 装（发布后）：

```bash
npm i -g @dustporridge/codial
codial --help
```

---

## 快速开始

### 1. 注册一个工作区

```bash
cd codial/server/application
npm run dev -- workspace create my-project /path/to/your/project
```

工作区就是一个「要分析的工程目录」。Codial 会在其中建立 `codial/` 目录存放扫描产物。

### 2. 扫描

```bash
npm run dev -- scan
```

扫描结果写入 `<工作区>/codial/facts.json`。该文件是**唯一的事实来源**——后续所有视图、报告、Agent 上下文都从它派生。

### 3. 起服务，打开画布

```bash
cd codial/clients/web
npm run dev
```

这一条命令就够了：内核（API）+ Vite（前端热更新）一起起。

浏览器打开 http://127.0.0.1:5199 即可看到关系画布。

> 生产模式下只需要内核托管静态产物，一个端口搞定：
> ```bash
> cd codial/clients/web
> npm run build        # 打包（core + Web 一起）
> node bin/codial.js serve
> # → http://127.0.0.1:3780
> ```

---

## 命令行

内核 CLI 名为 `codial`：

```bash
codial --help
```

### 工作区管理

| 命令 | 作用 |
| :-- | :-- |
| `codial workspace list` | 列出已注册的工作区 |
| `codial workspace add <name> <dir>` | 注册一个已有目录 |
| `codial workspace create <name> [dir]` | 新建默认工作区目录 + `codial/` 注册表 |
| `codial workspace remove <id\|dir>` | 注销 |
| `codial workspace use <id\|dir>` | 设为当前工作区 |

### 数据与视图

| 命令 | 作用 |
| :-- | :-- |
| `codial init` | 初始化当前目录的 `codial/` 注册表 |
| `codial add-project <id> <path> [--name <name>]` | 把一个子工程接入工作区（Monorepo 场景） |
| `codial remove-project <id>` | 移除子工程 |
| `codial scan` | 扫描并写入 `facts.json` |
| `codial graph` | 输出模块关系图 |
| `codial context <module>` | 生成供 Agent 消费的上下文包 |
| `codial project` | 生成 `docs/Codial/*.md` 形式的项目文档 |
| `codial check` | 运行一致性检查 |
| `codial status` | 查看工作区状态 |
| `codial search <query>` | 按名称 / 路径 / 角色搜索 |

### 服务

| 命令 | 作用 |
| :-- | :-- |
| `codial serve [--port 3780] [--static <dir>] [--no-static] [--allow-root <dir>]` | 启动内核 HTTP 服务 |
| `codial dev [--port 3780]` | 内核 + Vite 联动开发模式 |
| `codial mcp [--root <workspace>]` | 以 stdio 启动 MCP Server |

---

## 作为库使用

`@dustporridge/codial` 内联了内核，所以装这一个包就能用：

```typescript
import { createCodial } from '@dustporridge/codial';

// 第一个参数是工作区目录，默认取当前工作目录
const codial = createCodial('/path/to/project');

const facts = await codial.scan();   // 扫描 → 写入 facts.json，返回结构化事实
console.log(facts.units.length, facts.entries.length);
```

HTTP 客户端（零 Node 依赖，浏览器可用）：

```typescript
import { CodialClient } from '@dustporridge/codial/http/client';

const client = new CodialClient({ url: 'http://127.0.0.1:3780' });

await client.ping();                      // 健康检查
const workspaces = await client.workspaces();
const facts = await client.facts();
```

协议契约（类型）：

```typescript
import type { Entry, Chain, Facts } from '@dustporridge/codial/http/contract';
```

---

## 支持的技术栈

| 技术栈 | 适配器 | 覆盖内容 |
| :-- | :-- | :-- |
| Java | `server/application/src/kernel/scan/java.ts` | 类 / 接口 / 方法 / 注解 / 路由 / 字段、Spring 角色、MyBatis Mapper 接口 |
| MyBatis XML | `server/application/src/kernel/scan/mybatis.ts` | namespace、statement id、resultType、表名映射 |
| Python | `server/application/src/kernel/scan/python.ts` | 模块 / 函数 / 类、装饰器、类型标注 |
| Vue | `server/application/src/kernel/scan/vue.ts` | SFC 模板 / script / setup、路由、组合式函数 |
| React | `server/application/src/kernel/scan/react.ts` | 组件 / props / hooks、路由声明 |

角色识别对 Spring 生态有专门适配：`@RestController` / `@FeignClient` / `@Service` / `@Repository` / `@Configuration` 等注解，以及「按目录约定推断」（如 `task/` 下的 `service.py` 视为 Service）。

---

## 开发

### 常用脚本

**日常开发都在 `clients/web/` 下**（它是唯一的客户端入口，也是打包入口）：

```bash
cd clients/web

npm run dev          # ★ 一条命令：core 构建 → 内核 + vite + core 监听重建
npm run build        # ★ 打包：core 构建 → vite 构建 → 组合产物（= npm publish 的内容）
npm run build:prod   # 生产打包（压缩、不带 sourcemap）
npm test             # vitest
npm run typecheck    # tsc --noEmit
```

`npm run dev` 会同时起三个东西：

| 进程 | 作用 | 地址 |
| :-- | :-- | :-- |
| 内核 | tsx 跑 `server/application/src` 源码，只提供 `/api` | http://127.0.0.1:3780 |
| vite | React 开发服务器（热更新），把 `/api` 代理到内核 | http://127.0.0.1:5199 |
| core watcher | 监听 `server/application/src` 改动 → 重建 `server/application/dist` → vite 触发 HMR | — |

> **为什么需要 core watcher**：Web 消费的是 core 的**构建产物**（`server/application/dist/http/client.js`），
> 不是源码。改了契约/客户端而不重建，前端会安静地用旧产物 —— 最难查的一类问题。

在仓库根目录执行（转发到对应 workspace）：

| 脚本 | 作用 |
| :-- | :-- |
| `npm run build` | 构建 core → clients/web（含产物组合） |
| `npm run build:core` | 只构建 core |
| `npm run build:web` | 只构建 clients/web（会自动先构建 core） |
| `npm run test` | 运行全部单元测试 |
| `npm run typecheck` | 对全部子包做类型检查 |
| `npm run typecheck:test` | 对测试代码做类型检查 |
| `npm run clean` | 清理各包 `dist/` |

单包开发（以 core 为例）：

```bash
cd server/application
npm run dev -- serve --root <workspace>   # tsx 直接跑 TS，不用先 build
npm run dev:watch                          # 改代码自动重启
npm test                                   # vitest
```

### 代码规范

- **TypeScript strict**：所有子包开启 `strict`，提交前必须通过 `npm run typecheck`
- **注释用中文**：核心判定逻辑的注释解释「为什么」，而不是复述代码在做什么
- **测试先行**：分类规则、扫描解析等核心逻辑都有对应单测（`server/application/test/`、`clients/web/test/`）
- **应用层维护两套协议**。`server/application/src/api/contracts` 定义公共 API，`server/application/src/engine/protocol` 定义内部引擎消息。`server/application/test/ir-types.test.ts` 校验 IR 与公共契约，`npm run engine:verify` 验证原生进程和发行包。

---

## 文档

| 文档 | 内容 |
| :-- | :-- |
| [设计思路与专题索引](./docs/设计思路.md) | 四层抽象、工作台目标与各专题开发文档 |
| [工程架构](./docs/ARCHITECTURE.md) | 核心模型、模块职责与实现 |
| [uml.md](./uml.md) | UML 建模说明 |
| [docs/publishing.md](./docs/publishing.md) | `@dustporridge/codial` 发布指南 |
| `server/application/src/` 各模块头注释 | 详细的模块级设计说明 |

---

## License

[MIT](./LICENSE) © Codial Contributors
