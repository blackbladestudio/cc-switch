---
name: seedance
description: 通过工作室 API Console 用 Seedance 2.0 文生视频、以用户指定的本地图片为首帧生成视频，或继续查询和下载已有视频任务。用于“用 Seedance 生成视频”“把这张图做成短片”等实际生成请求。讨论费用、撰写提示词、分析视频、生成静态图片或指定其他服务时不触发。
---

# BlackBlade VideoGen

在当前工作目录运行本技能目录内的 `scripts/blackblade.exe`。程序从 CC Switch 读取工作室团队令牌。无需切换聊天模型或索取密钥。只在用户要求生成时提交，按次产生用量。检查可用性只用 `video status`。

- 将用户指定的主体、镜头、画幅、时长和运动写入提示词。默认 720p、16:9、5 秒、无声。仅支持无声 MP4。不要添加音乐或音轨。
- 如需首帧，仅上传用户明确指定并获准使用的本地 PNG、JPEG 或 WebP。不要搜索其他素材。遵循当前会话的安全和版权要求。
- 用独立参数传递提示词和文件名。下例的安装路径适用于 Codex 默认部署，请以当前 SKILL.md 所在目录为准。

```powershell
$cli = Join-Path $HOME '.agents/skills/seedance/scripts/blackblade.exe'
& $cli video status
& $cli video generate --prompt '海面上晨雾散开，镜头缓慢向灯塔推进' --resolution 720p --ratio 16:9 --duration 5
```

可选参数包括 `--first-frame '.\灯塔.png'` 和 `--output '.\成片.mp4'`。用 `video generate --help` 查看可选值。首帧模式会上传指定图片，原图保留。

提交成功后 stderr 会给出 `task_...` 编号。等待同一进程完成。中断、超时或下载失败时，使用已知编号执行 `& $cli video resume --task-id 'task_...'`，只查旧任务。没有收到编号时先核查 API Console 任务记录。不要自动重新提交。认证失败时请用户在 CC Switch 检查 BlackBlade 团队供应商和令牌权限。

成功后读取 stdout 的 JSON，用 `path` 对应的绝对路径提供 MP4 链接，附上任务编号。不要展示密钥或上游签名地址。
