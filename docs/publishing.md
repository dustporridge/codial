# 发布指南

> **状态**：`已落地（与当前打包配置同步）` | **最后核对**：2026-12-14

本仓库**只发布一个 npm 包**：`@dustporridge/codial`。

| 包名 | 说明 | 内容 |
| --- | --- | --- |
| `@dustporridge/codial` | Codial 完整产品（内核 + Web 客户端） | `bin/codial.js`、`dist/core/`、`dist/http/`、`dist/web/` |

## 为什么只有一个包

每个客户端产物**自带一份内核副本**（打包时把 `server/application/dist` 内联进去）：

```
server/application/dist/       →  dist/core/     内核（进程内库 / HTTP 服务端 / CLI / MCP）
server/application/dist/http/  →  dist/http/     browser 产物（客户端 SDK + 协议契约）
vite 产物         →  dist/web/      Web 界面
```

于是：

- 用户装**一个**包就能跑，不需要额外装内核
- 客户端与内核**版本天然一致**（同一份产物，不会错配）
- 内核**不需要**单独发 npm —— 也就不存在「先发 core 还是先发 web」的顺序问题
- 别的客户端（Codex 插件等）可以按同样的方式各发一个包，彼此独立

## Rust 服务端预览

在 `clients/web` 运行 `npm run build:rust` 可组装独立的 `dist-rust`，其中包含本平台的服务端可执行文件、Web 和浏览器 SDK。该目录不进入默认 npm 发布清单。使用前请先按 [原生验证步骤](./dev/Rust服务端.md) 核对支持范围。

## TS 兼容版的分析引擎与平台

`clients/web` 下的 `npm run build:prod` 与 `npm publish` 的 prepack 步骤都调用同一套构建工具。`CODIAL_ENGINE` 控制构建和运行时的选择。

| 模式 | 构建 | 运行 |
| --- | --- | --- |
| `auto`（默认） | 检测到 Cargo 就编译本机版本，缺少 Cargo 时只打包 TS | 优先使用匹配平台和架构的二进制，缺失时用 TS |
| `rust` | 必须提供 Rust 工具链或预编译程序 | 缺少程序时明确失败 |
| `ts` | 不打包原生程序 | 使用 TS 兼容实现 |

可通过 `CODIAL_ENGINE_BIN` 指定可信的本机可执行文件绝对路径。编译、进程启动或协议握手失败都会报错。原生程序随包放入 `dist/core/native/`，单机构建只覆盖当前操作系统和 CPU 架构，同平台还需满足系统库要求。跨平台发布可显式选用 `ts`。发布含原生程序的包前，在根目录执行 `npm run engine:verify`，并用 `npm pack --dry-run` 核对清单。

## 前置条件

1. npm 账号已登录：`npm whoami` 应输出 `dustporridge`。
2. 账号已启用 2FA。当前配置为 **auth-and-writes**，意味着 `npm publish` 会要求输入一次性验证码（OTP）。
3. `@dustporridge` scope 权限可用。

## 发布

**在 `clients/web/` 下执行**（它是打包入口）：

```bash
cd clients/web
npm run build:prod     # core 构建 → vite 构建 → 组合产物
npm publish
```

`npm publish` 会自动触发 `prepack`（= `npm run build --prod`），所以直接 `npm publish` 也可以。

每条命令都会提示输入 2FA 验证码（来自 npm 账号设置页或验证器 App）。

### 不想交互输入 OTP

如果 CI 或脚本里发布，用 granular access token 替代：

```bash
npm publish --otp=123456
```

token 需在 npm 设置页创建时勾选 "Bypass 2FA"。

## 发布前检查

```bash
cd clients/web

# 确认打包内容正确（不真正发布）
npm pack --dry-run

# 确认产物结构
#   dist/core/…   内核
#   dist/http/…   客户端 SDK + 契约
#   dist/web/…    Web 界面
#   bin/codial.js 命令行入口
npm run build && ls -R dist | head -40

# 确认版本号与已发布版本不冲突
npm view @dustporridge/codial versions
```

## 发布后验证

**在干净目录里装一个真实用户的环境**：

```bash
mkdir _verify && cd _verify
npm init -y
npm install @dustporridge/codial

# 起服务（bin 会自动注入 --static 指向内置的 Web 产物）
npx codial serve --port 3780
```

然后验证三个地址都返回 200：

```bash
curl -I http://127.0.0.1:3780/api/health   # 内核 API
curl -I http://127.0.0.1:3780/              # Web 界面
```

> 注意：`@dustporridge/codial` 的 `dependencies` 包含 `@modelcontextprotocol/sdk` / `@mr_mint/elkjs-libavoid` / `better-sqlite3` / `elkjs` / `fast-glob` / `zod`，
> **没有**内核包 —— 内核已经内联进产物了（其中 `better-sqlite3` 为原生 SQLite 模块，由 esbuild 保持外部依赖并在用户安装时随包解析）。

## 迭代发布

版本号在 `clients/web/package.json` 里，需手动改成新的 semver（如 `0.1.1`）。

由于内核是内联的，改了 `server/application/` 里的代码也要**重新发布这个包**才会生效 —— 这就是「内核改动要重新发所有客户端产物」的代价。
