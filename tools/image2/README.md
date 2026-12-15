# BlackBlade ImageGen（Windows）

在 Codex 中输入 `$image2 画一张海边灯塔的水彩插画`。也可以给出本地图片并说明哪些细节要修改。Codex 可按描述自动选择技能，遇到多个生图技能时显式使用 `$image2`。

## 安装与验证

从 CC Switch 仓库根目录运行以下 PowerShell 命令。

```powershell
cargo test --locked --release --manifest-path tools/image2/Cargo.toml
cargo build --locked --release --manifest-path tools/image2/Cargo.toml
.\tools\image2\target\release\image2.exe install
$cli = Join-Path $HOME '.agents\skills\image2\scripts\image2.exe'
& $cli status
```

CC Switch 4.0.55 起，团队版在「Skills → 已安装」登记 BlackBlade ImageGen。工作室维护的主副本位于 CC Switch 数据目录的 skills 子目录，Codex 沿用 ~/.agents/skills/image2，其他应用按开关安装。已安装列表中的卸载会阻止后续自动重装，可从技能备份恢复。

安装包内含技能文本，安装后不需要 Rust 或 Python。安装器仅更新带 CC Switch 所有权标记的同名目录。不会修改 PATH 或 Codex 配置。新会话可发现技能。状态命令只检查模型列表，不执行推理。

CLI 只读查询当前用户 CC Switch 数据库中的 BlackBlade 团队 Codex 供应商。网关固定为 `https://apiconsole.blackblade.com/v1`，不跟随重定向。使用工作室网络和受信任的 Windows 根证书。认证失败时检查个人团队令牌及模型权限。

## 调用

```powershell
& $cli generate --prompt '蓝色陶瓷茶壶，橙色手柄，白色背景' --quality low --output '.\茶壶.png'
& $cli edit --input '.\茶壶.png' --prompt '只把壶身改为绿色' --output '.\茶壶-改色.png'
```

每个生成或编辑请求会产生用量。编辑时指定的本地图片会上传至工作室网关。生成默认 1024x1024，编辑默认 auto，画质默认 medium。默认在当前目录的 `output/image2/` 下创建唯一 PNG，不覆盖原文件。成功后 stdout 返回 JSON 和绝对路径。失败时检查 stderr 和请求 ID。客户端等待上限为 20 分钟，未收到结果时不要直接重复提交。

## CC Switch 分发

Windows 发布任务按目标架构构建 CLI，用 `CC_SWITCH_IMAGE2_EXE` 将可执行文件的绝对路径交给 Tauri 构建。CC Switch 启动及团队配置应用后，会为已启用的 `blackblade-chatgpt` 团队供应商安装或更新技能。未设置构建变量时不捆绑工具。团队供应商移除后，已安装的 CLI 会拒绝使用旧凭据。

本地验证带 CLI 的应用构建可在编译 CLI 后执行以下命令。

```powershell
$env:CC_SWITCH_IMAGE2_EXE = (Resolve-Path tools/image2/target/release/image2.exe).Path
cargo check --locked --lib --manifest-path src-tauri/Cargo.toml
```
