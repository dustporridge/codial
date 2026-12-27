# Found · 功能总览与实现分析

[总览](../README.md) · [工作区登记、切换与备份](工作区与数据.md) · [工程登记与文件边界](工程登记与文件边界.md)

`codial-found` 是工作区与工程的服务端底座。工作区根目录决定数据归属；项目工作台是该工作区的跨工程视图；一个工程对应一个登记的源码目录（可在工作区内外）。主题与界面语言属于[客户端](../client/主题国际化与Sidecar运行.md)，不归 `found` 管理。

## 现状地图

| 专题 | 文档 | 覆盖内容 |
|---|---|---|
| 01 工作区与存储 | [工作区登记、切换与备份](工作区与数据.md) | `CODIAL_HOME` 全局索引、`.codial/state.sqlite3` 持久化、CAS 并发更新与备份恢复 |
| 02 工程与文件边界 | [工程登记与文件边界](工程登记与文件边界.md) | 工程导入/新建/退役 ID 保护、目录浏览与原生选择器、知识资产目录与模块边界 |

## 核心代码与回归入口

| 核对点 | 当前代码位置 | 回归时观察什么 |
|---|---|---|
| 全局工作区注册表 | [user_registry.rs](../../server/modules/found/src/user_registry.rs)、[index.rs](../../server/modules/found/src/index.rs) | 文件锁与原子替换写入 `workspaces.json`，并发冲突提示刷新重试 |
| 工作区初始化与 CAS | [registration.rs](../../server/modules/found/src/registration.rs) | 拒绝符号链接与未识别 `.codial` 残留，保存前核对旧配置 |
| 工程增删与退役保护 | [projects.rs](../../server/modules/found/src/projects.rs)、[config.rs](../../server/modules/found/src/config.rs) | 去重校验、技术栈合法性、已移除 ID 禁止复用 |
| 文件浏览与资产安全 | [files.rs](../../server/modules/found/src/files.rs) | `codial/docs` 与 `codial/skills` 防目录穿越、无覆盖落盘 |

## 使用与复现

- 已有系统先打开工作区根目录，再分别导入前端、后端和其他服务。要看到跨工程关系，需把参与调用的工程放在同一工作区并完成扫描。
- 从零开始时选择空目录，先在工作台记录项目目标，再新建工程。名称只填单级目录名，不能使用 `.git`、`.codial` 或 `codial`。添加可识别的源码后再扫描。
- 切换工作区后先核对根目录和工程列表。外部启动的 MCP 进程仍指向启动时的工作区，需要重新启动。

## 用命令复现

在 `server` 下操作。示例把仓库的 Web 端作为外部工程导入，使用独立的演示根目录。

```powershell
cargo run -- init --root ../.codial-home/demo
cargo run -- project add ../clients/web --root ../.codial-home/demo
cargo run -- scan --root ../.codial-home/demo
cargo run -- status --root ../.codial-home/demo
```

工程登记见 [projects.rs](../../server/modules/found/src/projects.rs)，扫描衔接见 [projects 工作流](../../server/app/src/workflows/projects.rs)。登记成功但没有单元时，转到 [Classifier](../classifier/README.md) 检查语言探测。
