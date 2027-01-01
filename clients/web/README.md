# @dustporridge/codial

> 实验性客户端。首次使用建议从[桌面端](../desktop/README.md)开始。

Codial 本地工程工作台预览版。安装包内含 Web 页面、HTTP SDK 和打包时选定平台的 Rust 程序。运行时无需 Rust 工具链。

直接运行 `codial`，打开 [本地工作台](http://127.0.0.1:3780)。通过顶栏「工程」选择或输入目录，Web 会自动扫描新增工程。未指定目录时优先使用 `CODIAL_WORKSPACE`、当前目录中的工作区、最近选中的工作区。首次启动时会在 `~/.codial/default` 建立默认工作区，可通过 `CODIAL_HOME` 更改存储根目录。

命令行也可以分步登记并扫描工程。

```sh
codial init --root ./workspace
codial project add ./my-project --root ./workspace
codial scan --root ./workspace
codial serve --root ./workspace
```

只读浏览可用 `codial serve --read-only --root ./workspace`。启动 Agent 工具服务用 `codial mcp --root ./workspace`，仅需查询时追加 `--read-only`。

```js
import { CodialClient } from '@dustporridge/codial';
const api = new CodialClient({ url: 'http://127.0.0.1:3780' });
console.log(await api.projects());
```

本版本的包入口改为 HTTP SDK，已移除进程内 `createCodial`。本地存储使用 `.codial/state.sqlite3`，需要重新扫描源码。旧版数据不会自动迁移。

从源码开发时，在仓库根目录执行一次 `npm ci`。进入 `server` 运行 `cargo run -- serve`，另开终端进入 `clients/web` 运行 `npm run dev:ui`。发布前在 `server` 执行 `cargo build --release --locked`，再到 `clients/web` 执行 `npm pack`。客户端会携带本机的 Release 程序。
