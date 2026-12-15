# Rust 服务端验收记录

本地 Git 对照基线为 `c6d2c3e`。已确认无需兼容或迁移旧版数据。原生数据库为 `codial/analysis.sqlite3`。联调均使用临时工作区，未向远端推送或发布。

## 已接入

- Cargo workspace 包含 domain、engine、application、infra、server。服务端全 Rust，Web、客户端 SDK 和构建脚本保留 TypeScript 或 JavaScript。
- 服务端独立构建，客户端只校验并复制同平台产物。Web 打包、启动和 prepack 不调用 Cargo。已验证 Windows x64 本地 npm 包离线安装、CLI、SDK 和 Vite 代理。
- 工程及工作区管理、SQLite 静态快照、结构指纹、人工和 Agent 分类优先级、标注、复核队列、操作记录和撤销。MCP 变动可被独立 HTTP 进程读取。
- Tree-sitter 解析 Java、TypeScript、TSX 和 Python。包含 Spring 映射、Vue 路由、React 路由和 Python 装饰器的样例。支持文件解析缓存、按工程和技术栈扫描、规则开关、方法级调用、功能链路、工程模块、提案确认与预览。
- 原服务端未纳入构建或发行。可从 Git 基线查阅行为与测试。本机原始资料在忽略目录 `_tmp/ts-reference`，没有删除。数据格式以新设计为准。

## 验收结果

- SDK 中静态可枚举的 72 个 HTTP 请求均与 Rust OpenAPI 的方法和路径匹配。此检查不代表 72 个端点的全部行为已经逐项验证。仍有部分请求和响应使用客户端手写 DTO。
- 联调覆盖首次扫描、重复扫描、只改一个文件、按工程扫描、移除工程、工作区切换、MCP 和 Web 跨进程同步、复核、标注、知识文档与 Skill、模块规划和撤销保护。
- 安装包测试从空目录启动，切换工作区后导入 Spring 工程，不再单独调用扫描接口。断言入口、方法链路、关系图和业务模块都可查询。再导入含非法 UTF-8 源码的目录，验证首次扫描失败后登记回滚、原有结果保留、CLI 与 MCP 读取一致，并重启验证工作区恢复。
- 局部扫描复用缓存前，按工程 ID、源码目录和扫描配置校验来源。回归测试覆盖移除工程后将相同 ID 分配给另一个目录，再导入第三个工程时旧结果不会复现。
- Spring 与 Vue 联合样例覆盖多入口分流、私有辅助方法、Mapper 接口、MyBatis XML 表引用、前端请求与后端参数路由的关联。使用 SQLite 触发器检查仅修改后端时不会重写前端工程的分析行。
- 使用临时 SQLite 库验证表名、主键、外键、过滤、快照、删除连接与原文件不变。Windows 使用系统当前用户保护含敏感字段的连接配置。其他平台使用 `CODIAL_DSN_` 前缀的环境变量，避免把凭据明文写入工作区。
- 性能脚本 `npm run server:bench -- 400 2` 在临时目录生成两个工程、800 个接口、2,400 个 Java 文件。每次都启动新的 Release 进程。脚本核对实际复用量和结果数量，耗时仅供本机对照，不设固定阈值。

## 本机验证

Windows x64 上通过 14 项 Rust 测试、198 项 Web 测试、2 项构建工具测试、3 项跨进程联调，以及类型检查、Clippy、SDK 生成一致性检查、Vite 代理和 npm 包离线安装。

最终发行构建重复 3 次的结果如下，单位为毫秒。

| 场景 | 中位数 | 范围 | 解析 / 复用文件数 |
| --- | ---: | ---: | ---: |
| 首次扫描 | 610 | 605～669 | 2400 / 0 |
| 未修改重扫 | 327 | 320～351 | 0 / 2400 |
| 修改一个文件 | 422 | 417～446 | 1 / 2399 |

不同时间段的机器负载可能影响绝对值。为排查缓存校验是否带来性能回退，另用本机两份 Release 程序交替运行同一组样例，各 4 次。按首次、未修改、单文件修改排序，较早的 Rust 构建（SHA-256 前缀 `276cd38d`）中位数分别为 716、403、558 毫秒，本次构建（`f37f2bcc`）为 617.5、359、475 毫秒。该样例未复现性能回退，样本量不足以推断真实工程的提升比例。

## 当前边界

- 当前只实际构建并验证 Windows x64。没有在真实外部数据库上测试 tbls，也没有在自动化测试里操作系统文件选择弹窗。
- 每次扫描仍需读取文件和更新调用图。工程级签名避免重写未变化的 SQLite 分区，运行时仍会装载整个工作区的内存快照。
- 静态匹配覆盖部分框架语法，反射、动态 SQL、复杂重载、运行时拼接 URL 及复杂别名需要更多实测样例。原服务端测试未全部移植，不能据此认定历史功能完全等价。
- ACP 是后续独立任务。当前通过 MCP 交互。

## 检查命令

在仓库根目录执行 `cargo fmt --all --manifest-path server/Cargo.toml -- --check`、`cargo clippy --workspace --manifest-path server/Cargo.toml --locked --all-targets -- -D warnings`、`npm run typecheck`、`npm test`、`npm run server:verify`、`npm run sdk:check`、`npm run sdk:coverage -- --strict` 和 `npm run test:pack`。要直接验证本机已生成的安装包，执行 `npm run test:pack -- <包路径.tgz>`。协议变化时先重新构建发行程序并执行 `npm run sdk:generate`。Windows 终端未找到 Cargo 时可临时把 `$HOME\.cargo\bin` 加入当前进程 PATH。
