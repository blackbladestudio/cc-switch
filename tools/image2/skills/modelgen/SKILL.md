---
name: modelgen
description: 通过 BlackBlade API Console 用 Tripo 从文字、本地单图或多视图生成可下载的 3D 模型，或按任务编号续查并保存模型。用于实际生成三维资产、游戏道具、低模或四边面模型的请求。讨论建模方案、询价、写提示词、生成平面效果图、修改已有网格或指定其他建模工具时不触发。
---

# BlackBlade ModelGen

在当前工作区调用本技能目录下的 `scripts/blackblade.exe`。程序从 CC Switch 只读获取个人团队令牌。无需切换聊天模型、索取密钥或查看数据库。按实际安装位置定位工具，Codex 默认路径如下。

```powershell
$cli = Join-Path $HOME '.agents/skills/modelgen/scripts/blackblade.exe'
& $cli model status
```

检查权限只用 `model status`。生成会占用个人额度。仅在用户明确要求生成时提交，默认生成一个模型。按安全与版权要求处理素材，仅上传用户指定且获准交给 Tripo 的本地 PNG 或 JPEG，每张不超过 20 MiB。不要擅自补图或上传整个文件夹。

## 选择输入

- 文字用 `--prompt`，描述单个主体的比例、轮廓、材质和风格，最多 1024 字符。
- 单图用 `--image`。多视图用 `--front` 加 `--left`、`--back`、`--right` 中至少一个，方向不明时先确认。图像模式不接受文字提示词。若用户还要求修改参考图内容，先说明限制，不要静默丢弃要求。
- 默认 `tripo-h3.1`、标准贴图、PBR。纯几何加 `--no-texture`。高精度预览可选 `tripo-h3.5`。低模优先 `tripo-p1`，四边面可用 `tripo-p2 --quad`。用 `--face-limit` 指定面数上限。遵循用户指定的模型和预算，不擅自提高质量档位。用 `model generate --help` 查看参数。

按需求选一条命令，用独立参数传入文字和本地路径。

```powershell
& $cli model generate --prompt '圆肚窄口陶罐，两个小把手，平底' --no-texture
& $cli model generate --image '.\木箱.png' --model tripo-p1 --face-limit 5000
& $cli model generate --front '.\正面.png' --back '.\背面.png' --model tripo-p2 --quad --face-limit 8000
```

## 续查与交付

提交后 stderr 显示 `task_...` 编号。等待原进程完成。超时、中断或下载失败时用 `& $cli model resume --task-id 'task_...'`，只查询并下载原任务。未收到编号时先核对 API Console 的任务记录。不要自动重新提交。认证失败时检查 BlackBlade 团队供应商和所选模型权限，图片输入还需要 `tripo-upload`。

默认保存在当前工作区的 `output/modelgen/`，可用 `--output-dir` 指定目录。成功后根据 stdout JSON 的 `path` 给出模型文件链接，如有 `preview` 则展示预览，并附上任务编号和实际返回的积分。不要展示密钥、上传回执或签名地址。
