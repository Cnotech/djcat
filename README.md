# DJCat

<img src="frontend/src/favicon.svg" alt="" width="48" height="48">

DJCat 是一个可自托管的网易云音乐演出监控工具。添加关注的艺人后，它会定期查询演出，在 Web 管理页展示结果，并可通过企业微信提醒你有新演出。

## 功能

- **管理关注列表** · 按名称搜索艺人，或批量导入、导出艺人 ID。
- **定时查询演出** · 自定义每日抓取时间和请求间隔，也可手动触发。
- **查看场馆和距离** · 在地图上浏览有场馆坐标的演出，设置个人位置后查看距离。
- **接收企业微信提醒** · 通过自建应用发送新演出通知，按艺人 ID 和演出 ID 去重。

## 快速开始

### Docker Compose

```sh
cp config.example.toml config.toml
cp .env.example .env
docker compose up -d --build
```

打开 [Web 管理页](http://localhost:11300/)。远程部署时，将 `localhost` 换成服务器地址。

构建镜像时会将 `config.toml` 复制到 `/app/config.toml`。修改配置后，重新运行 `docker compose up -d --build` 使其生效。密钥请放在 `.env` 中，避免打包进镜像。

### 从源码运行

准备 Rust 1.90 或更高版本和 Node.js 24，推荐通过 `corepack` 安装和管理 `pnpm`。

```sh
cp config.example.toml config.toml
cp .env.example .env

pnpm --dir frontend install
pnpm --dir frontend run build

cargo run
```

打开 [Web 管理页](http://127.0.0.1:3000/)。前端构建会检查 TypeScript 类型，Cargo 会将 `frontend/dist` 嵌入二进制。更新前端后，重新构建前端并运行 Cargo。

### 单次抓取

```sh
cargo run -- fetch
cargo run -- fetch 6452
```

省略歌手 ID 时，读取 `config.toml` 指向的数据库，抓取当前关注列表中的全部歌手。可用 `cargo run -- --config /path/to/config.toml fetch` 指定配置文件。如果服务正在使用这个数据库，请先停止服务。

指定歌手 ID 时直接查询该歌手。单次抓取的结果会输出到终端。

## 本地开发

复制配置模板后，在第一个终端启动 Rust 后端。

```sh
cargo run
```

在第二个终端启动前端开发服务器。

```sh
cd frontend
pnpm install
pnpm dev
```

打开 [Vite 开发页](http://127.0.0.1:5173/)。Vite 提供热更新，并将 API、图片和 WebSocket 请求代理到 `http://127.0.0.1:3000`。后端地址有变更时，在启动 Vite 前设置 `DJCAT_DEV_BACKEND`。

## 配置文件

从 [`config.example.toml`](config.example.toml) 创建配置文件。服务默认读取当前目录的 `config.toml`，也可用 `cargo run -- --config /path/to/config.toml` 指定配置文件。

| 配置项 | 模板默认值 | 用途 |
| --- | --- | --- |
| `web.bind` | `127.0.0.1:3000` | 管理页监听地址，可用 `DJCAT_WEB_BIND` 覆盖 |
| `storage.path` | `data/djcat.redb` | redb 数据库路径，相对路径基于配置文件所在目录 |

## 环境变量

从 [`.env.example`](.env.example) 创建环境变量文件。

### 企业微信

填写以下变量后，在 **设置 → 企业微信** 中开启 **企业微信通知**。

| 环境变量 | 用途 |
| --- | --- |
| `WECOM_API_BASE` | 【可选】自建网关的 HTTP(S) 地址前缀，推荐使用 [serverchan-wecom-proxy](https://hub.docker.com/r/easychen/serverchan-wecom-proxy) |
| `WECOM_CORP_ID` | 企业 ID |
| `WECOM_AGENT_ID` | 自建应用的 Agent ID |
| `WECOM_AGENT_SECRET` | 自建应用的 Secret |
| `WECOM_TO_USER` | 接收提醒的单个企业微信成员 UserID |

开启通知时，已发现且尚未结束的演出也会进入发送流程。发送失败后会按退避时间重试。

### 天地图

在天地图服务中心创建浏览器端应用，按管理页实际访问地址设置域名限制，并将密钥填入 `TIANDITU_WEB_KEY`。底图和中文注记使用天地图 WMTS，地点搜索使用天地图地名搜索 API。 [天地图应用管理](https://cloudcenter.tianditu.gov.cn/center/development/myApp)
