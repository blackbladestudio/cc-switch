# Codex 第三方模型目录维护

CC Switch 的原生 Responses、ProxyChat 供应商按模型名匹配本机 `codex debug models --bundled` 的模型定义。同名采用本机条目，本机缺少的模型从 [OpenAI Codex 快照](../src-tauri/src/resources/openai-codex/models.json) 补齐。两边都没有匹配条目时沿用对应协议模板。官方账号登录后可选哪些模型仍由原有账号路径决定。客户端不在启动时下载快照。

快照来自 `openai/codex` 仓库的 `codex-rs/models-manager/models.json`。固定提交和 SHA-256 记录在 [source.json](../src-tauri/src/resources/openai-codex/source.json)。同目录有原始 LICENSE 和 NOTICE，客户端关于页也能查看。Bedrock 适配以同一提交的 `amazon_bedrock/catalog.rs` 和 `capabilities.rs` 为依据。

## 检查和更新

在仓库根目录使用 Node.js 22 和项目的 pnpm。

| 命令 | 行为 |
| --- | --- |
| `pnpm catalog:verify` | 离线检查三个随包文件的哈希、模型名唯一性和必要字段。 |
| `pnpm catalog:check` | 解析官方 main 的提交，再按该提交比对新增、删除和变化的字段。另行检查授权文件及 Bedrock 规则。 |
| `pnpm catalog:check <完整提交 SHA>` | 对照指定官方提交，保留本地文件。 |
| `pnpm catalog:update <完整提交 SHA>` | 从同一提交获取文件，校验后更新快照、授权文件和来源记录。不会更改用户配置或线上 Registry。 |

检查命令返回 0 表示相同，2 表示存在差异，1 表示网络、参数或校验错误。模型变化只打印字段名，不打印整段提示词。更新后复查 Git 差异，尤其注意模型最低客户端版本、工具协议和推理能力。更新命令记录 Bedrock 源码指纹，规则变化时需对照 [适配实现](../src-tauri/src/codex_config/openai_catalog.rs) 复查。重新编译后新快照才会进入安装包。

## 回归验证

```powershell
pnpm catalog:verify
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib -- codex_config:: services::team_provider:: --test-threads=1
$env:CODEX_TEST_BIN = (Get-Command codex.exe).Source
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib -- studio_catalog_cli_roundtrip --ignored
```

最后一项用临时 CODEX_HOME 加载生成目录，不发起推理。该测试预先从本机候选中移除 6.3 条目，确保即使将来本机已自带 6.3 也能验证兜底路径。

## 团队使用

参见 [团队供应商配置](user-manual/zh/2-providers/2.5-team-providers.md)。团队示例中保留原有默认模型和推理强度，新增的 6.3 Astra 是可选项。发布团队配置前应确认网关允许该模型，并先将支持此目录的客户端提供给成员。旧版客户端可能忽略 `bedrock` 标记，或将没有显式窗口的模型填成通用模板。
