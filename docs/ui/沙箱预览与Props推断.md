# 沙箱预览与 Props 推断

[功能总览](README.md) · [交互批注与 Agent 闭环](交互批注与Agent闭环.md) · [预览与版本速查](预览与版本.md)

本篇说明 `codial-ui` 如何在不改动用户业务源码的前提下，为前端工程拉起本地虚拟 Vite 沙箱、自动推断组件 Props 并提供截图与进程回收能力。

[沙箱管理器](../../server/modules/ui/src/sandbox.rs) 负责虚拟入口生成、子进程管理、Props 推断与无头浏览器截图；[HTTP 接口](../../server/app/src/http/ui.rs) 暴露 `/api/ui/preview/*` 路由。

## 1. 虚拟 Vite 沙箱生命周期

当用户在设计模式选中某个前端组件时，桌面端请求 `POST /api/ui/preview/component`：

1. **按工程复用沙箱**：`SandboxManager` 以 `project_id` 为键维护运行中的 `SandboxInstance`（记录 `project_root`、`port` 和子进程 `Child`）。若目标工程的沙箱存活，直接复用已有端口，只切换预览目标文件；切换工程或进程退出时自动分配空闲本地端口重新拉起。
2. **虚拟入口隔离**：沙箱复用用户工程自身的 `node_modules`、Vite 配置和路径别名，通过虚拟入口挂载目标 Vue 3 / React 组件，同时注入页面交互桥接脚本（支持尺寸查询、元素拾取、批注和文案修改）。
3. **进程查看与回收**：通过 `GET /api/ui/preview/sandboxes` 列出当前运行中的所有沙箱实例，通过 `POST /api/ui/preview/sandboxes/stop` 按工程或全部回收子进程，服务端退出时同步清理。

## 2. 组件 Props 推断与场景 Mock

很多业务组件依赖父级传入 Props 或接口数据，直接单独渲染容易空白或报错：

- **静态 Props 推断（`infer_component_props`）**：解析组件文件（Vue `<script setup>` `defineProps` / Options API `props`，或 React TypeScript Props 类型定义），自动推断字段名、类型与合理的默认示例值。
- **场景覆盖与重置**：通过 `/api/ui/preview/component/props` 读取推断结果、保存自定义场景覆盖值或恢复默认。
- **项目级 Mock**：配合项目级 Mock 配置，为组件提供接口返回或全局上下文数据，方便复现空态、加载态和有数据态。

## 3. 截图生成与缓存

`POST /api/ui/preview/component/screenshot` 调用本机可用浏览器（Edge / Chrome 无头模式）打开沙箱预览地址，按指定 `width` / `height` 渲染并落盘 PNG：

- 默认命中已有截图缓存（`cached: true`），传入 `refresh: true` 时强制重拍。
- 截图路径可用于设计稿留档，也可随修改快照一起发送给 Agent 作为视觉上下文。

## 4. 适用边界与回归观察点

- 当前实时组件沙箱面向 **Vite + Vue 3 / React** 工程；能否零配置渲染取决于工程自身依赖是否已安装、全局插件/状态初始化是否依赖特定宿主环境。
- **安全边界**：启动预览会执行本机前端工程代码与依赖，使用前需确认工程可信。
- **回归观察**：验证同工程切换不同组件复用同一端口不泄漏新进程；验证 `stop` 接口能彻底终止子进程并释放端口；验证缺失 Props 的组件经推断后可正常渲染。
