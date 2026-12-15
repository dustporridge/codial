# Codial

Codial 在本机扫描源码，按工程展示代码分类、功能链路和业务模块。Web 与 Agent 共用独立的 Rust 服务端。当前是预览版本，已实现范围和待完成项见[验收记录](docs/dev/Rust重构进度.md)。

## 本地开发

使用 Node.js 22.13 或更高版本。自行构建服务端时还需要 Rust 和本机 C/C++ 工具链。Windows 的 MSVC 目标需要 Visual Studio Build Tools 的 C++ 桌面开发组件与 Windows SDK。

```sh
npm ci
npm run server:release
npm run dev
```

打开 [Web 工作台](http://127.0.0.1:5199)。开发服务器将 `/api` 转发给本机 3780 端口。第一次运行会在 `.codial-home/native-dev` 建立开发工作区。可以通过 `CODIAL_WORKSPACE` 指定已有工作区。

在顶栏点「工程」旁的加号选择目录，也可以在工程菜单里点「输入工程路径」。Web 会自动扫描新增工程，完成后可在左侧查看基础分类、功能链路和业务模块。

已有同平台产物时，设置 `CODIAL_SERVER_ARTIFACTS` 指向含 `release` 或 `debug` 子目录的制品根目录，即可跳过服务端构建。只改 Web 时进入 `clients/web` 运行 `npm run dev`，只构建界面和 SDK 用 `npm run build`。

## 生产包

```sh
cd clients/web
npm run build:prod
npm pack
```

打包复用 Release 产物，不会自动执行 Cargo。默认只包含本机平台。安装后的 `codial` 命令会启动本地服务和静态页面。包入口导出 HTTP 客户端 `CodialClient`，不再提供进程内 `createCodial`。

## 文档

- [设计思路](docs/设计思路.md) · [工程架构](docs/ARCHITECTURE.md) · [Rust 服务端](docs/dev/Rust服务端.md)
- [前端分类](docs/front/README.md) · [后端分类](docs/backend/README.md)
- [构建与发布](docs/publishing.md) · [迁移验收](docs/dev/Rust重构进度.md)

Rust 版从源码重新生成分析库，不导入旧版扫描结果、标注和裁决。原工程文件保留在原处。
