# BlackBlade ImageGen、VideoGen 和 ModelGen（Windows）

在 Codex 中输入 `$image2 画一张海边灯塔的水彩插画`。也可以给出本地图片并说明哪些细节要修改。Codex 可按描述自动选择技能，遇到多个生图技能时显式使用 `$image2`。

## BlackBlade VideoGen（Seedance 2.0）

同事可以在 CC Switch 选择 Codex，进入 Skills，通过「从 ZIP 安装」导入工作室提供的技能压缩包。v4.0.56 起，Windows 版在同步工作室供应商后自动注册 BlackBlade VideoGen。检查 Codex 开关，再打开新会话。图片和视频技能可独立启停。

- `$seedance 生成 5 秒 720p 横屏视频，晨雾在山谷中散开，镜头缓慢前移。`
- `$seedance 以我选中的这张图片为首帧，镜头向前推进，生成 4 秒视频。`
- `$seedance 继续查询任务 task_… 并保存视频。`

生成会占用个人 API Console 额度。输出为无声 MP4，默认保存在当前工作区的 `output/seedance/`。首帧生成会上传指定图片。已收到任务编号时可在中断后续查，不要重复提交。工作室上游密钥不分发给客户端。

## BlackBlade ModelGen（Tripo 3D）

从 v4.0.57 开始，Windows 版同步工作室 Codex 供应商后自动注册 BlackBlade ModelGen。在新会话里用 `$modelgen` 生成模型。默认使用 H3.1 和标准 PBR 贴图，按个人 API Console 额度计费。可选 H3.5 预览版、P1 和 P2。用于游戏道具的低面数模型可指定面数上限。四边面输出支持 H3.1 和 P2。

- `$modelgen 生成一个圆肚陶罐，只要几何体，不要贴图。`
- `$modelgen 用这张图片生成 P1 低模，上限 5000 面。`
- `$modelgen 用正面.png 和背面.png 生成 P2 四边面模型，上限 8000 面。`
- `$modelgen 继续下载任务 task_… 的模型和预览图。`

图片模式只上传指定的 PNG 或 JPEG，每张上限 20 MiB。多视图需要正面，加左侧、背面或右侧至少一张。结果默认保存到工作区的 `output/modelgen/`，根据文件内容保留 GLB、FBX 或 ZIP。上游有预览图时另存一份。若任务中断，凭编号续查可避免重复扣费。签名下载地址由网关刷新，文件有保留期限，请及时备份。

可通过 CC Switch 的「Skills → 从 ZIP 安装」导入独立技能包。开发环境构建下方共用工具后也可运行 `image2.exe model install` 为 Codex 安装，再用 `image2.exe model status` 只读检查模型和图片上传权限。

## ImageGen 安装与验证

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

CLI 只读查询当前用户 CC Switch 数据库中的 BlackBlade 团队 Codex 供应商。网关固定为 `https://apiconsole.blackblade.com`，不跟随重定向。模型目录和文件下载使用 `/v1`，Tripo 上传、生成和查询使用 `/v3`。使用工作室网络和受信任的 Windows 根证书。认证失败时检查个人团队令牌及模型权限。

## 调用

```powershell
& $cli generate --prompt '蓝色陶瓷茶壶，橙色手柄，白色背景' --quality low --output '.\茶壶.png'
& $cli edit --input '.\茶壶.png' --prompt '只把壶身改为绿色' --output '.\茶壶-改色.png'
```

每个生成或编辑请求会产生用量。编辑时指定的本地图片会上传至工作室网关。生成默认 1024x1024，编辑默认 auto，画质默认 medium。默认在当前目录的 `output/image2/` 下创建唯一 PNG，不覆盖原文件。成功后 stdout 返回 JSON 和绝对路径。失败时检查 stderr 和请求 ID。客户端等待上限为 20 分钟，未收到结果时不要直接重复提交。

## CC Switch 分发

Windows 发布任务按目标架构构建共用 CLI，用 `CC_SWITCH_IMAGE2_EXE` 将可执行文件的绝对路径交给 Tauri 构建。CC Switch 启动及团队配置应用后，会为已启用的 `blackblade-chatgpt` 团队供应商安装或更新 ImageGen、VideoGen 和 ModelGen 三项技能。未设置构建变量时不捆绑工具。团队供应商移除后，已安装的 CLI 会拒绝使用旧凭据。

本地验证带 CLI 的应用构建可在编译 CLI 后执行以下命令。

```powershell
$env:CC_SWITCH_IMAGE2_EXE = (Resolve-Path tools/image2/target/release/image2.exe).Path
cargo check --locked --lib --manifest-path src-tauri/Cargo.toml
```
