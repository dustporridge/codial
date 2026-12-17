# Rust 服务端验收记录

原 TypeScript 版本的对照基线为 `c6d2c3e`。Rust 版使用 `codial/analysis.sqlite3`，不迁移旧版数据。以下记录区分已验证的提交与[下一轮重构目标](../ARCHITECTURE.md)。

## 工程级业务模块规划（2026-12-17）

- [MCP 测试](../../server/server/src/mcp.rs)使用 Spring 样例验证分页读取、提交与替换草稿、拒绝旧提案、应用和重新读取。只读模式下仅暴露规划查询。
- [合并测试](../../server/application/src/module_plan.rs)覆盖人工归属保护、跨工程隔离、重复主归属和保留未提交链路。
- 本轮 Rust 工作区测试通过 69 项，忽略 1 项。Web 通过 241 项测试及 TypeScript 类型检查。尚未使用真实外部 ACP Agent 验证业务归纳质量。

## 前端组件分类基线 `c5b4c33`

- [前端专项测试](../../server/engine/tests/frontend.rs)覆盖路由页面、业务与编排组件、展示子组件、公共 UI、Store 动作、跨页归属和缓存重算。前端职责判定按调用与渲染事实进行。工程模块自动命名仍使用锚点名称和路由线索。
- 目录、页面画布、分类解释和请求摘要已做联合验证。当前程序第三层仍显示旧称，协议值为 `foundation`。本轮设计统一称为出口层，显示名迁移列入 P0。
- 已有功能摘要级 HTTP 关联。尚未交付统一出口 ID、目标服务消歧和跨工程逐跳影响反查。
- Windows x64 的本次验证通过 33 项 Rust 测试、217 项 Web 测试、5 项集成测试及类型检查、Clippy 和 Release 构建。混合样例单轮首扫 512 ms，未修改重扫 301 ms，改一个文件后 322 ms，最后一次复用 1,601 个文件。该记录仅供对照，不作为性能门槛。

## 已接入

- Cargo workspace 包含 domain、engine、application、infra、server。服务端全 Rust，Web、客户端 SDK 和构建脚本保留 TypeScript 或 JavaScript。
- 在 `server` 使用 `cargo build --release --locked` 独立构建。Web 直接从 `server/target/release` 取得本机程序并生成分发清单，或校验显式指定的外部制品。Web 打包、启动和 prepack 不调用 Cargo。已验证 Windows x64 本地 npm 包离线安装、CLI、SDK 和 Vite 代理。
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
- 性能脚本 `node tests/native/benchmark.mjs 400 2` 在临时目录生成两个工程、800 个接口、2,400 个 Java 文件。每次都启动新的 Release 进程。脚本核对实际复用量和结果数量，耗时仅供本机对照，不设固定阈值。

## Spring 与 Vue 3 分类专项

- Java 用包限定名标识单元，按显式导入、同包和通配导入定位。接口存在唯一实现时可追到实现类。重载方法使用参数签名，优先比较实参数量，再比较已知静态类型，仍有歧义时停止展开。
- Feign 客户端记录为出口层请求。MapStruct 转换器归支撑层。若入口直接调用某个方法，该方法又直接调用出口层，可据此把未分类的 Java 类识别为核心层实现。入口改调其他方法后会撤回失去依据的推断。
- 按调用方法关联 MyBatis 注解和 XML 语句，支持同一 XML 内的一层静态 `include`。XML 表集合相同但方法和表的对应关系变化时也会刷新快照。
- Vue 支持相对路径、常用的 `@/` 到 `src/` 映射、静态懒加载、嵌套与默认子路由。模板中的局部组件可用 PascalCase 或短横线标签。跟踪初始化调用、组合式函数和 Pinia 动作，独立驱动业务的子组件进入核心层，展示子组件和辅助逻辑作为支撑单元保留。仅含状态的选项式 store 可归数据体。已解析的页面方法可通过调用边反查所属链路。
- [复核流程](Agent分类修正.md) 支持按工程、技术栈和原因筛选。结构指纹涵盖参数类型、调用结构、路由和资源引用。重载方法可独立裁决，目录、关系图和功能链路使用同一方法标识。
- 本轮修改了 Java 单元标识、解析缓存和裁决指纹。已有预览工作区请用新版重新扫描，历史裁决可能需要重新确认。没有迁移旧 ID 或旧数据。

## 早期 Rust 迁移验证记录

Windows x64 通过 21 项 Rust 测试、206 项 Web 测试、4 项构建工具测试、4 项跨进程联调，以及类型检查、Clippy、SDK 生成一致性检查、Vite 代理和 npm 包离线安装。专项样例见 [解析回归](../../server/engine/tests/resolution.rs) 和 [跨端联调](../../tests/native/server.test.mjs)。

Windows x64 上交替运行上一份预览构建 `f37f2bcc` 和本次构建 `00c08346`，两个 Java 工程共 2,400 个文件、800 个接口，各测 4 轮。表中为耗时中位数，单位为毫秒。

| 场景 | 上一构建 | 本次构建 | 本次范围 | 解析 / 复用 |
| --- | ---: | ---: | ---: | ---: |
| 首次扫描 | 396 | 394 | 385～419 | 2400 / 0 |
| 未修改重扫 | 216 | 215.5 | 211～223 | 0 / 2400 |
| 修改一个文件 | 264 | 267 | 256～277 | 1 / 2399 |

`node tests/native/benchmark.mjs 400 2 --mixed` 创建一个 Spring 工程和一个 Vue 工程，合计 1,602 个文件、800 个入口。400 个页面均名为 `index.vue`，共享一个请求文件。每次扫描后从 SQLite 逐条校验页面路径与请求方法。3 轮首扫、未修改重扫和单文件修改的中位数分别为 364、203、250 毫秒。单文件修改复用 1,601 个文件。

以上为本机合成样例。程序每次都以独立进程运行，计时不包含写样例和验证结果。新旧版本差异落在本次波动范围内，不能据此推断真实工程的耗时或分类准确率。

## 当前边界

- 当前只实际构建并验证 Windows x64。没有在真实外部数据库上测试 tbls，也没有在自动化测试里操作系统文件选择弹窗。
- 每次扫描仍需读取文件和更新调用图。工程级签名避免重写未变化的 SQLite 分区，运行时仍会装载整个工作区的内存快照。
- 静态匹配覆盖部分框架语法，反射、动态 SQL、复杂重载、运行时拼接 URL 及复杂别名需要更多实测样例。原服务端测试未全部移植，不能据此认定历史功能完全等价。
- [ACP 接入](../backend/acp/README.md) 已支持托管安装、认证验证、会话与 MCP 注入。自动化测试使用模拟 Agent，未逐一验证所有厂商的真实账号复用。

## 检查命令

在仓库根目录执行以下命令。Rust 产物先由 Cargo 生成，再交给 Web 打包。

```powershell
cargo fmt --all --manifest-path server/Cargo.toml -- --check
cargo clippy --workspace --manifest-path server/Cargo.toml --locked --all-targets -- -D warnings
cargo test --workspace --manifest-path server/Cargo.toml --locked
cargo build --release --manifest-path server/Cargo.toml --locked
npm --prefix clients run typecheck
npm --prefix clients test
npm --prefix clients run build:prod
npm --prefix clients run test:integration
node tests/native/benchmark.mjs 400 2 --mixed
```

协议变更时，在 `clients` 目录执行 `npm run sdk:generate`、`npm run sdk:check` 和 `npm run sdk:coverage -- --strict`。打包验证见[发布指南](../publishing.md)。
