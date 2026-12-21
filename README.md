# 账号配置（cpr-mgt）

[Codex Proxy RS](https://github.com/zyycn/codex-proxy-rs) 的独立插件，支持为每个 OpenAI Responses 上游账号设置 Fast、Ultrafast 或禁用加速。默认继承宿主策略，无需调整账号分组或 Client Key。

![账号配置管理页，示例数据](docs/light.png)

[深色模式](docs/dark.png) · [移动端](docs/mobile.png)

## 安装与使用

当前安装包适用于 **Linux x86_64（glibc 2.34 及以上）**。插件清单声明的宿主版本范围为 `>=3.68.0-rc.4, <3.69.0`。

**从 v0.1.0 升级**　安装 v0.1.1 后，在已有插件的版本列表中确认切换，即可修复管理页的 ES Module 报错。插件 ID 和规则存储格式保持不变，无需卸载。

1. 在插件管理页选择 GitHub 来源，填写 `Victor-Tau/cpr-mgt`，标签填写 `v0.1.1`。也可从 [Releases](https://github.com/Victor-Tau/cpr-mgt/releases) 下载与网关运行平台匹配的 `.tar.gz` 和 `.sha256`，校验后上传安装包。插件与宿主以相同系统身份运行，请核对来源后再接受完整信任。
2. 确认 `local.cpr-mgt` 已启用，打开插件的「账号配置」页。在功能绑定中可将 Provider 限定为 `openai`。要覆盖所有 Client Key，请让 Key 和分组范围保持为空。
3. 搜索名称、邮箱或本地账号 ID，选择模式。展开右侧的模型范围后可以填写实际的上游模型 ID，每行一个，区分大小写。留空时应用到该账号的全部模型。
4. 点击「保存更改」一次提交所有页面中待保存的设置。顶部统计和筛选按已保存的规则计算。其他管理员先保存时，本次提交会被拒绝，重新加载前请保留需要的改动。

| 模式 | 处理方式 |
| --- | --- |
| 继承 | 清除账号规则，保留宿主处理后的请求 |
| 禁用加速 | 将 `fast`、`priority`、`ultrafast` 改为 `default`，保留其他值 |
| Fast | 设置 `service_tier` 为 `priority` |
| Ultrafast | 设置 `service_tier` 为 `ultrafast` |

**强制模式会覆盖分组的禁用设置。** 插件无法直接读取所选账号对该模型声明的档位，因而不会自动降档。请按已确认支持的模型设置范围。上游可能拒绝请求或按更高档位计费。用量页可核对最终发送的档位，实际加速由上游决定。

## 生效范围

- 宿主在选号后先应用分组策略，插件在 `attempt` 阶段按账号 ID 与映射后的上游模型精确匹配。未命中时原样交给下一层。换号重试时重新判断。
- 覆盖 OpenAI Provider 的 Responses 生成请求，包含 HTTP 和 WebSocket。Chat Completions、Messages、其他平台不参与。后续中间件仍可改写档位，Codex OAuth 的特定 Guardian 审核和分类请求会由宿主移除档位。
- 规则通过宿主的插件私有状态按版本保存。每次符合条件的尝试读取一份当前规则，读取失败时交给宿主按插件失败策略处理。账号信息来自宿主基础事实接口，无需提供凭据。
- 停用插件可恢复宿主策略，已有私有状态会保留。安装及更新流程见[宿主插件指南](https://github.com/zyycn/codex-proxy-rs/blob/bba94881d03dd4c0559a30f7bcbe3b5e1573175e/docs/plugins.md)。

## 从源码构建

项目使用固定提交的[宿主 SDK](https://github.com/zyycn/codex-proxy-rs/blob/bba94881d03dd4c0559a30f7bcbe3b5e1573175e/backend/crates/gateway-plugin/sdk/README.md)，进程协议 7，middleware v6，management v2。构建环境需要 rustup、Rust 1.99.1、系统链接器、Node.js 24 和 npm。

在仓库根目录执行以下命令。打包脚本按锁文件安装前端依赖、检查并构建页面，编译本机平台的插件，然后将与 SDK 同一提交的打包工具安装到 `target/tools/`。也可通过 `CPR_PLUGIN_CLI` 指定已编译的同版本工具路径。

```bash
cargo +1.99.1 fmt --check
cargo +1.99.1 clippy --locked --all-targets -- -D warnings
cargo +1.99.1 test --locked
bash package.sh
```

生成的安装包和校验文件位于 `dist/`。管理页依赖宿主注入的桥，单独打开 HTML 无法访问账号。测试使用内存中的 SDK 会话和模拟宿主回调，不连接真实账号。
