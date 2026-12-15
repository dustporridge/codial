# @dustporridge/codial

Codial 本地工程工作台预览版。安装包内含 Web 页面、HTTP SDK 和打包时选定平台的 Rust 程序。运行时无需 Rust 工具链。

```sh
codial init --root ./workspace
codial project add ./my-project --root ./workspace
codial scan --root ./workspace
codial serve --root ./workspace
```

打开 [本地工作台](http://127.0.0.1:3780)。只读浏览可用 `codial serve --read-only --root ./workspace`。启动 Agent 工具服务用 `codial mcp --root ./workspace`，仅需查询时追加 `--read-only`。

```js
import { CodialClient } from '@dustporridge/codial';
const api = new CodialClient({ url: 'http://127.0.0.1:3780' });
console.log(await api.projects());
```

本版本的包入口改为 HTTP SDK，已移除进程内 `createCodial`。本地存储使用 `codial/analysis.sqlite3`，需要重新扫描源码。旧版数据不会自动迁移。

在源代码仓库开发时，从根目录执行一次 `npm ci` 和 `npm run server:release`，然后在本目录运行 `npm run dev`。界面独立构建用 `npm run build`，打包用 `npm pack`。
