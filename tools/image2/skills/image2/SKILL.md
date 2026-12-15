---
name: image2
description: 在工作室的 Codex 或 Bedrock 对话中用 API Console 的 GPT-Image-2 画图、文生图、按参考图改图和继续编辑上一张图。适用于“帮我画一张”“用 Image2”“修改这张图”等实际出图请求。仅讨论方案、写提示词、分析图片或指定其他渠道时不要调用。
---

# BlackBlade ImageGen

通过本技能目录下的 `scripts/image2.exe` 调用工作室网关。保持当前工作目录，以便解析用户的文件和输出路径。无需切换模型、改 Codex 配置、读取密钥或运行其他生图工具。

- 生成时保留用户指定的主体、构图、画幅、文字和风格。编辑时选择用户指明的本地图片，续改时优先使用上一轮返回的原图路径。明确要改动和保留的细节。不要把工作区内无关的文件发送给网关。
- 用独立参数传入提示词和路径，避免拼接 shell 指令。优先使用当前 SKILL.md 所在目录的 scripts/image2.exe。以下 PowerShell 示例使用 Codex 的默认安装位置。

```powershell
$cli = Join-Path $HOME '.agents/skills/image2/scripts/image2.exe'
& $cli generate --prompt '海边灯塔，日落时分，水彩插画' --size 1536x1024 --quality medium
& $cli edit --input '.\原图.png' --prompt '只把天空改成星夜，保留构图与灯塔'
& $cli status
```

每次请求返回一张 PNG。未指定时使用 CLI 默认值。草图可用 low，成图可用 medium 或 high。若用户指定保存位置，传入新的 `--output` PNG 路径。编辑会把所选图片发给 API Console 处理，保留原文件。仅对已授权的图片执行编辑。

命令可能耗时数分钟。等待同一进程完成，别因暂时无输出重复发起计费请求。超时或结果不确定时保留请求 ID 并告知用户。需要检查可用性时用 status，它只检查模型列表。遇到认证问题提示用户在 CC Switch 中核对工作室账号和团队令牌，勿要求用户在对话里粘贴密钥。

成功时解析 stdout 的 JSON，检查 `path` 指向的图片，在回复中用绝对路径展示成图并说明保存位置。不要把终端输出当作图片。
