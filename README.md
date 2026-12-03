# DJCat

<img src="frontend/src/favicon.svg" alt="" width="48" height="48">

DJCat 是一个可自托管的网易云音乐演出监控工具。添加关注的艺人后，它会定期查询演出，在 Web 管理页展示结果，并可通过企业微信提醒你有新演出。

[快速开始](#快速开始) · [使用指南](#使用指南) · [配置](#配置) · [部署](#部署) · [本地开发](#本地开发)

## 功能

- **管理关注列表** · 按名称搜索艺人，或批量导入、导出艺人 ID。
- **定时查询演出** · 自定义每日抓取时间和请求间隔，也可手动触发。
- **查看场馆和距离** · 在地图上浏览有场馆坐标的演出，设置个人位置后查看距离。
- **接收企业微信提醒** · 通过自建应用发送新演出通知，按艺人 ID 和演出 ID 去重。

## 快速开始

以下命令均在仓库根目录运行。企业微信和地图可在启动后按需配置。

### Docker Compose

适用于已安装 Docker 和 Compose 的 ARM64 主机。其他架构可参考[构建 ARM64 镜像](#构建-arm64-镜像)。

```sh
cp config.example.toml config.toml
docker compose up -d --build
```

打开 [Web 管理页](http://localhost:11300/)。远程部署时，将 `localhost` 换成服务器地址。

### 从源码运行

准备 Rust 1.90 或更高版本和 Node.js 24。项目锁定 pnpm 12.26.0，可用 `npm install --global pnpm@12.26.0` 安装，也可用 `npx --yes pnpm@12.26.0` 代替下方的 `pnpm`。

Windows PowerShell 用户可用 `Copy-Item config.example.toml config.toml` 代替 `cp`。

```sh
cp config.example.toml config.toml
pnpm --dir frontend install --frozen-lockfile
pnpm --dir frontend run build
cargo run --locked -- serve
```

打开 [Web 管理页](http://127.0.0.1:3000/)。前端构建会检查 TypeScript 类型，Cargo 会将 `frontend/dist` 嵌入二进制。更新前端后，重新构建前端并运行 Cargo。

## 使用指南

1. 在管理页点击 **添加艺人**，按名称搜索并多选，或通过 **导入 ID** 粘贴 JSON 数字数组，例如 `[747030]`。
2. 打开 **设置 → 抓取计划**，点击 **立即抓取**。按钮旁会显示进度，结果会自动更新到首页。
3. 按需调整每日计划，或在 **设置 → 企业微信** 中开启已配置的通知。

艺人的 **更多操作** 菜单也可通过右键点击头像打开，支持复制 ID 和移除艺人。使用 **批量选择** 可一次复制多个 ID，格式与导入一致。

### 抓取计划

- 每天在配置的时区和随机窗口内启动一次，默认是北京时间 09:00–09:15。手动抓取在当前批次结束后执行，与每日任务共用请求间隔。
- 请求完成后默认等待 61 秒，再随机追加 0–60 秒。分页、重试、艺人资料和封面补齐共用该间隔，两项均可设为 0。
- 重启后会继续未完成的批次，并补跑当天错过的计划。抓取失败时，管理页会显示错误并保留最近一次成功的演出结果。

### 单次查询

指定网易云音乐艺人 ID，即可把演出列表输出到终端。

```sh
cargo run --locked -- 747030
```

## 配置

从 [`config.example.toml`](config.example.toml) 创建服务配置。可用 `cargo run --locked -- serve /path/to/config.toml` 指定配置文件。

| 配置项 | 模板默认值 | 用途 |
| --- | --- | --- |
| `web.bind` | `127.0.0.1:3000` | 管理页监听地址，可用 `DJCAT_WEB_BIND` 覆盖 |
| `storage.path` | `data/djcat.redb` | redb 数据库路径，相对路径基于配置文件所在目录 |

关注列表、抓取计划和通知开关可在管理页修改，变更保存在 redb 中。升级时，旧版 TOML 中的艺人、计划和通知开关会在首次打开数据库时导入一次。

要使用外部集成，将 [`.env.example`](.env.example) 复制为配置文件同目录下的 `.env` 并填写所需变量。已有的进程环境变量优先，修改后需重启服务。Compose 部署时，在部署目录修改 `.env` 后运行 `docker compose up -d`，由 Compose 更新容器环境。

### 天地图

在天地图服务中心创建浏览器端应用，按管理页实际访问地址设置域名限制，并将密钥填入 `TIANDITU_WEB_KEY`。底图和中文注记使用天地图 WMTS，地点搜索使用天地图地名搜索 API。 [天地图应用管理](https://cloudcenter.tianditu.gov.cn/center/development/myApp)

打开 **设置 → 我的位置**，搜索城市、地址或地标，也可直接在地图上选点。位置保存在当前浏览器，可通过搜索框右侧的按钮清除。距离和地图标记使用网易云音乐提供的场馆坐标，点击场馆标记可查看演出详情。

### 企业微信

填写以下变量后，在 **设置 → 企业微信** 中开启 **企业微信通知**。

| 环境变量 | 用途 |
| --- | --- |
| `WECOM_API_BASE` | 自建网关的 HTTP(S) 地址前缀，需转发 `/cgi-bin/gettoken` 和 `/cgi-bin/message/send` |
| `WECOM_CORP_ID` | 企业 ID |
| `WECOM_AGENT_ID` | 自建应用的 Agent ID |
| `WECOM_AGENT_SECRET` | 自建应用的 Secret |
| `WECOM_TO_USER` | 接收提醒的单个企业微信成员 UserID |

开启通知时，已发现且尚未结束的演出也会进入发送流程。发送失败后会按退避时间重试。

## 部署

[`compose.yaml`](compose.yaml) 将容器的 3000 端口映射到宿主机的 11300 端口，并将 `djcat-data` 卷挂载到 `/app/data`。请将数据库放在该目录内。头像和封面缓存保存在数据库旁的 `images/` 目录，并随数据库一同持久化。企业微信网关地址需能从容器内访问。

反向代理需为 `/media-status` 转发 WebSocket 升级请求，并保留浏览器访问时使用的 `Host`。管理页访问权限由部署环境控制。

### 构建 ARM64 镜像

在支持 ARM64 模拟的 x86-64 开发机上构建并导出镜像。

```sh
docker buildx build --platform linux/arm64 --load -t djcat:local .
docker save -o djcat-arm64.tar djcat:local
```

将镜像归档传到服务器，在已准备好 `compose.yaml` 和 `config.toml` 的部署目录加载并启动。

```sh
docker load -i djcat-arm64.tar
docker compose up -d --no-build
```

## 本地开发

复制配置模板后，在第一个终端启动 Rust 后端。

```sh
cargo run --locked -- serve
```

在第二个终端启动前端开发服务器。

```sh
pnpm --dir frontend install --frozen-lockfile
pnpm --dir frontend run dev
```

打开 [Vite 开发页](http://127.0.0.1:5173/)。Vite 提供热更新，并将 API、图片和 WebSocket 请求代理到 `http://127.0.0.1:3000`。后端地址有变更时，在启动 Vite 前设置 `DJCAT_DEV_BACKEND`。

Rust 和 Axum 后端位于 [`src/`](src/)，React、TypeScript 和 Tailwind CSS 前端位于 [`frontend/src/`](frontend/src/)，通用组件使用 shadcn/ui。

```sh
cargo test --locked
pnpm --dir frontend run typecheck
```

## 参与贡献

欢迎通过 GitHub Issues 反馈问题或提出建议。报告问题时，请附上运行方式、复现步骤和相关日志。提交 Pull Request 时，请描述变更并附上验证结果。

## 许可证

仓库目前尚未声明项目级许可证。仓库内附有 [shadcn/ui 组件的许可证](frontend/src/components/ui/LICENSE)，生产构建的 `/assets/licenses.md` 提供打包的前端依赖的许可证信息。
