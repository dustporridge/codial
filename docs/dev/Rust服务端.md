# Rust 服务端

[工程分层](../ARCHITECTURE.md) · [构建与分发](../publishing.md) · [实现与验收](Rust重构进度.md)

## 从源码运行

在仓库根目录执行 `npm run server:release`。以 Windows x64 为例，以下 PowerShell 命令使用单独的演示工作区。

```powershell
$server = ".\server\artifacts\release\win32-x64\codial.exe"
& $server init --root .\.codial-home\demo
& $server project add .\clients\web --root .\.codial-home\demo
& $server scan --root .\.codial-home\demo
& $server status --root .\.codial-home\demo
& $server serve --root .\.codial-home\demo --port 3780
```

另开终端在 `clients/web` 运行 `npm run dev:ui`。直接运行裸服务端时默认只提供接口。指定 `--static clients/web/dist/web` 可以托管已构建页面。`serve --read-only` 禁止 HTTP 写入。

## 接口与 Agent

- `codial openapi` 导出当前协议，无需打开工作区。`GET /api/health` 返回 API 版本、运行时和只读状态。
- `codial mcp --root <目录>` 启用 stdio 工具服务。`mcp --read-only` 在工具列表和执行入口都禁用写操作。
- Agent 通过 `codial_classify_queue` 和 `codial_classify_explain` 获取证据，再用 `codial_classify_units` 提交。可以传入结构指纹，防止依据改变后写入过时结论。服务端将 MCP 提交记为 Agent。人工分类优先。
- 扫描返回 `scanStats.parsed` 和 `scanStats.reused`。按工程或栈扫描可传 `projects` 或 `stacks` 字符串数组。`profiles.genericOnly` 关闭框架增强。
- 手动切换、增删工程和扫描共用进程内写锁。复核表使用版本号校验并发写入。独立 CLI 和 MCP 进程写入后，HTTP 服务会检测配置文件和数据库变动。

## 数据库和本地文档

SQLite 文件通过只读连接提取元数据。外部数据库通过 `tbls` 提取元数据，服务进程从 PATH 或 `CODIAL_TBLS` 环境变量定位程序。连接串可通过 `CODIAL_DSN_` 前缀的环境变量引用，传给子进程时使用 `TBLS_DSN`。Windows 下含密码、连接串或自定义连接参数的配置使用当前用户的 DPAPI 保护，连接查询不返回这些字段。其他平台通过环境变量提供敏感连接串。

知识文档和 Skill 写到工作区的 `codial/docs` 和 `codial/skills`，重名时生成带序号的文件。撤销标注只改变关联记录，保留已生成的文档。

## 开发入口

- [领域模型](../../server/domain/src/analysis.rs) 与[复核规则](../../server/domain/src/review.rs)
- [扫描](../../server/engine/src/scan.rs)、[语言解析](../../server/engine/src/syntax.rs) 和[调用图](../../server/engine/src/graph.rs)
- [工作区用例](../../server/application/src/workspace.rs)、[复核](../../server/application/src/review.rs) 和[模块聚合](../../server/application/src/views.rs)
- [SQLite](../../server/infra/src/snapshot.rs)、[原生 HTTP](../../server/server/src/http.rs) 和 [MCP](../../server/server/src/mcp.rs)
- [Web SDK 联调](../../tests/native/server.test.mjs) 和 [npm 离线安装](../../tests/pack/smoke.mjs)
