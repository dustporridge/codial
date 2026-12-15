# Web 与服务端的独立构建

## 服务端构建

从仓库根目录运行 `npm ci`。服务端开发版用 `npm run server:build`，发行版用 `npm run server:release`。构建脚本使用锁定的 Cargo 依赖，产物按模式和目标平台隔离。每个平台只需构建一次，各客户端共用。

```text
server/artifacts/release/win32-x64/
  codial.exe
  manifest.json
  openapi.json
```

清单包含平台、构建模式、版本、API 版本和程序与 OpenAPI 两个 SHA-256 值。校验用于发现产物错配，仍需通过可信渠道获取产物。

接口变化后在根目录依次运行 `npm run server:release`、`npm run sdk:generate` 和 `npm run sdk:check`，提交生成的类型和接口指纹。`npm run sdk:coverage` 检查 SDK 请求与 OpenAPI 的方法和路径，不代表接口行为已验收。

## Web 开发与打包

在 `clients/web` 下执行以下命令。

| 命令 | 作用 |
| --- | --- |
| `npm run dev` | 同时启动 Vite 和已有 Rust 程序，优先 Debug，可用 `CODIAL_SERVER_PROFILE=release` 指定 |
| `npm run dev:ui` | 仅启动 Vite，连接已运行的服务 |
| `npm run dev:server` | 仅启动 Rust 程序 |
| `npm run build` | 构建 UI、SDK 和类型，无需服务端文件 |
| `npm run build:prod` | 验证并复制发行程序、清单和协议 |
| `npm pack` | 自动执行 prepack 再生成本地 tarball |

默认打包当前系统和架构。多平台包需先准备对应平台的 Release 目录，在 `CODIAL_SERVER_TARGETS` 以逗号分隔目标，例如 `win32-x64,linux-x64`。使用 `CODIAL_SERVER_ARTIFACTS` 指定外部制品根目录。缺少文件、混用版本、校验和或接口指纹不符时停止打包。客户端不会编译服务端。

## 发布前检查

在根目录运行 `npm run typecheck`、`npm test`、`npm run server:verify`、`npm run sdk:check`、`npm run test:pack`。最后一项在临时目录打包并离线安装，验证 CLI 和 HTTP SDK。只有实际测试过的目标平台可计入验证范围。当前 npm 包使用 `preview` 标签，发布需单独执行。
