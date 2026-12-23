# 用 Cargo 构建服务端，用 npm 分发 Web 客户端

## 日常开发

使用 Node.js 22.13 或更高版本。首次在 `clients` 目录运行 `npm ci`，这里是 npm 工作区和锁文件所在位置。桌面端与服务端使用各自的 Cargo 命令，开发 Web 时才需要启动 Vite。

| 终端 | 工作目录 | 命令 |
| --- | --- | --- |
| Rust | `server` | `cargo run -- serve` |
| Web | `clients/web` | `npm run dev:ui` |

打开 [Web 工作台](http://127.0.0.1:5199)。请求由 Vite 转发到本机 3780 端口。若服务端使用其他端口，例如 `cargo run -- serve --port 3781`，在 Web 终端执行 `$env:CODIAL_PORT='3781'` 再启动 Vite。工作区选择和调试命令见 [Rust 服务端](./server/Rust服务端.md)。

只改 Web 可以保持服务端运行。也可以先在 `server` 执行一次 `cargo build`，然后在 `clients/web` 使用 `npm run dev` 同时启动已有程序和 Vite。两种方式选其一。

## 打包本机版本

以下命令从仓库根目录执行。只要 Rust 代码、编译配置和目标平台未变化，就可以重复使用同一份 Release。

```powershell
cd server
cargo build --release --locked
cd ../clients/web
npm pack
```

Windows x64 的编译结果是 `server/target/release/codial.exe`。其他系统文件名为 `codial`。如自定义构建目录，请把 `CARGO_TARGET_DIR` 设置为两个终端都能使用的绝对路径。

`npm pack` 会执行 Web 的 `prepack`。它构建页面、SDK 和类型，调用已编译程序的 `openapi` 子命令获取接口定义，核对 SDK 指纹并复制程序。无需先运行 `npm run build:prod`。本地缺少 Release 时会报错，不会隐式调用编译器或打入 Debug。生成的 `.tgz` 在 `clients/web` 下。

```text
package/
  bin/codial.js
  dist/web/
  dist/http/
  dist/types/
  dist/server/win32-x64/
    codial.exe
    manifest.json
    openapi.json
```

仅需构建页面和 SDK 时在 `clients/web` 运行 `npm run build`。修改接口后，先重新编译 Release，再在 `clients` 执行 `npm run sdk:generate`、`npm run sdk:check` 和 `npm run typecheck`，核对生成的类型与接口指纹。如果打包提示接口不匹配，应先确认服务端二进制和 SDK 来自同一源码版本。

## 验证并发布

从 `clients/web` 开始，取得包的绝对路径，再回到 `clients` 运行验证。文件名请替换为 `npm pack` 实际输出。

```powershell
$package = (Resolve-Path ./dustporridge-codial-0.2.0-preview.0.tgz).Path
cd ..
npm run test:pack -- $package
```

确认版本、平台和离线安装测试结果后，再执行正式发布命令。发布指定的 tarball 能保证用户安装的内容和验收包一致。

```powershell
npm publish $package --access public --tag preview
```

安装者需要 Node.js，无需安装 Rust。上述发布示例使用 `preview` 标签，本机包默认只支持打包时的系统和架构。

## 复用外部构建

使用 `CODIAL_SERVER_ARTIFACTS` 指定已准备好的制品根目录。每个平台的子目录为 `release/<平台>/`，包含二进制、`manifest.json` 和 `openapi.json`。客户端直接校验这些文件，不运行外部程序来提取协议。显式目录不完整时会停止打包。

从仓库根目录运行 `node tooling/server/build.mjs release` 可在当前平台构建并导出上述三件文件到 `server/artifacts/release/<平台>/`。该命令供需要传递完整制品的流程使用。本机从源码打包只需要前面的 Cargo 命令。

多平台发布前分别构建并验证每个平台，再汇总到同一制品根目录。以下示例假设已准备好 Windows x64 和 Linux x64 两份制品，在 `clients/web` 运行。

```powershell
$env:CODIAL_SERVER_ARTIFACTS = (Resolve-Path ../../server/artifacts).Path
$env:CODIAL_SERVER_TARGETS = 'win32-x64,linux-x64'
npm pack
```

服务端版本、API 指纹或文件校验值不一致时打包失败。SHA-256 用于检查一致性，制品应从可信来源获取。
