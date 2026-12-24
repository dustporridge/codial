# Spec · 从需求到验收

[总览](../README.md) · [文档格式和验收条件](文档与验收.md)

每次需求变更创建一份 Spec。项目工作台、工程、业务域和业务模块各自维护常驻状态文档。一个 Spec 可以涉及多个节点，同一节点也能关联多个 Spec。

## 桌面端流程

1. 选择工作区。已有工程先扫描并核对目标模块。全新项目可先关联项目工作台。
2. 在 Agent 对话中选择 `/spec-create`，说明目标、范围、验收标准和非目标。Agent 使用 `codial_spec_targets` 查询真实节点，再用 `codial_spec_create` 创建独立草稿。记录返回的 ID，超时先查是否已创建。
3. 在中间下方的 Spec 面板核对需求、开发方案、关联节点和追踪缺口。确认需求后再启动任务。创建草稿不会执行代码或自动绑定普通聊天。
4. `/spec-run` 请求 Agent 实施，可能修改源码和运行命令。先核对分支、工作区和权限。`/spec-check` 对照任务和证据检查缺口，最终由人验收。
5. 验收后逐个复核关联节点的常驻文档，检查差异后采纳或拒绝更新。底部面板跟随 Spec，右侧详情跟随当前选中节点。

## 数据与协作

[Spec 用例](../../server/modules/spec/src/explorer/commands.rs)管理版本与阶段，[协作实现](../../server/modules/spec/src/explorer/collaboration.rs)处理会话关联。节点正文与待审提案见 [knowledge](../../server/modules/spec/src/knowledge)。关联会话按工作区、Spec ID 和本地 `chatId` 定位。

编辑前读最新版本。只改节点关联时使用 `associate`，保留任务进度。遇到版本冲突时重新拉取记录与节点，检查旧提案是否仍然适用。文档版本不承担源码回退，涉及代码改动时单独管理 Git 分支和提交。
