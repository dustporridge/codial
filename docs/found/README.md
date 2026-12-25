# Found · 工作区与工程

[总览](../README.md) · [登记、切换与备份](工作区与数据.md)

工作区根目录决定数据归属。项目工作台是这个工作区的跨工程视图。一个工程对应一个登记的源码目录，可以位于工作区外。

## 使用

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
