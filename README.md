# DJCat

DJCat 每天从网易云音乐查询指定艺人的演出，提供本地状态页，并通过企业微信自建应用发送新演出提醒。

## 本地开发

首次启动时，将 `config.example.toml` 复制为 `config.toml`。在第一个终端运行 Rust 后端。

```powershell
Copy-Item config.example.toml config.toml
cargo run --locked -- serve
```

前端使用 Node.js 24 和 pnpm 12。如果还没有 pnpm 12，可以用 `npm install --global pnpm@12.26.0` 安装项目锁定的版本。然后在项目根目录的第二个终端运行。

```powershell
pnpm --dir frontend install --frozen-lockfile
pnpm --dir frontend run dev
```

打开 [Vite 开发页](http://127.0.0.1:5173/)。React 界面支持热更新。Vite 把数据接口、艺人和设置操作、图片以及 `/media-status` WebSocket 代理到 Axum（默认 `127.0.0.1:3000`），并保留浏览器使用的 `Host`。如果修改了后端监听地址，可在启动 Vite 前设置 `$env:DJCAT_DEV_BACKEND = 'http://127.0.0.1:3001'`。

页面使用 TypeScript、shadcn/ui 和 Tailwind CSS。通用组件在 `frontend/src/components/ui`，主题颜色和页面布局在 `frontend/src/status.css`。可以单独运行 `pnpm --dir frontend run typecheck` 检查类型。

Rust 服务启动时会加载配置文件同目录下的 `.env`。已有的进程环境变量优先，修改 `.env` 后需重启 Rust 服务。天地图的浏览器应用域名限制需允许实际访问管理页的地址。

## 本地运行生产构建

使用同一个 Rust 服务提供前端和接口。在项目根目录运行以下命令，然后打开 [管理页](http://127.0.0.1:3000/)。

```powershell
pnpm --dir frontend install --frozen-lockfile
pnpm --dir frontend run build
cargo run --locked -- serve
```

前端构建会先检查 TypeScript 类型。Cargo 将 `frontend/dist` 嵌入二进制。更新前端后，重新构建前端并运行 Cargo 即可。Docker 镜像会在构建阶段完成这两步，运行时只启动 DJCat。

首页上方列出最近演出。通过「添加艺人」可以搜索名称，多选后一次添加，也可以在弹窗中选择「导入 ID」并粘贴 JSON 数字数组。右键点击艺人头像，或使用该艺人的「更多操作」按钮，可以复制 ID 或移除艺人。「批量选择」支持全选、全不选和将所选 ID 作为 JSON 数组复制到剪贴板，复制的内容可以直接粘贴导入。右上角「设置」打开抓取计划和企业微信通知。若只想查询一次，可运行 `cargo run --locked -- 747030`。单次查询模式不写入服务的状态，也不会发送通知。

程序每天在配置的当地时间和随机窗口内选择一次启动时刻，默认北京时间 09:00–09:15。抓取计划中的「最短请求间隔」和「随机追加上限」以秒为单位。每次请求完成后等待最短间隔，再随机追加 0 到上限之间的时长，默认是 61 秒加 0–60 秒。两项都可设为 0，负数按 0 保存。分页、重试和资料查询共用此间隔。新设置用于之后计算的等待时间。重启后会继续未完成的批次，当天错过的批次会在启动后补跑。

在「设置 → 抓取计划」点击「立即抓取」，可以对当前监控的艺人额外抓取一次。临时抓取与每日抓取共用请求间隔，已有批次会先完成。抓取进度显示在按钮旁，每日计划时间保持原设定。

监控艺人、抓取计划和通知开关记录在 redb。新增艺人从下一轮开始抓取，首次查询演出前会先获取名称和缓存头像。移除艺人后会立即从管理页消失，并跳过后续尚未发出的请求。修改计划后会重新计算下一轮启动时间。如果已经在抓取，会先完成本轮再应用新的计划。旧版 TOML 中的艺人、计划和开关在首次打开数据库时导入一次。导入后可从 TOML 删除这几项。

`storage.path` 的相对路径以配置文件所在目录为基准。抓取失败时，状态页显示错误并保留最近一次成功的演出列表。首次发现某个艺人的未结束演出时创建通知，之后按艺人 ID 和演出 ID 去重。

头像和封面下载到数据库旁的 `images/` 目录。更换图片需要重新下载，下载失败时会继续使用已有缓存。艺人资料和补齐旧演出封面的请求使用与演出抓取相同的间隔。Docker 部署时图片与数据库一起保存在 `/app/data` 持久卷里。

管理页通过 `/media-status` 的 WebSocket 接收抓取结果、头像、名称、场馆坐标和抓取进度。首次连接和断线重连会同步完整状态，之后只推送变化的字段和卡片。经反向代理访问时，需为该路径转发 WebSocket 升级请求，并保留浏览器访问时使用的 `Host`。

## 距离与演出地图

在右上角「设置」的「我的位置」中，可以搜索城市、地址、地标，也可以直接点击搜索框下方的地图选点。选中搜索结果或点击地图后，浏览器会保存位置，并在搜索框和地图上显示。清除位置可使用搜索框右侧的按钮。距离与地图标记使用网易云提供的场馆坐标，地图只标注有坐标的演出。

首页的演出地图默认显示全国范围，可用鼠标滚轮缩放。深蓝灰色标记表示演出场馆，蓝色标记表示已保存的个人位置。点击场馆标记可以查看演出时间和详情。

地图使用天地图 WMTS 的矢量底图和中文注记，地点搜索使用天地图地名搜索 API。在[天地图服务中心的「我的应用」](https://cloudcenter.tianditu.gov.cn/center/development/myApp)登录后创建浏览器端应用，按实际访问地址配置域名限制，然后在 `.env` 中设置 `TIANDITU_WEB_KEY`。

部署后的 `/assets/licenses.md` 提供 Leaflet 等前端依赖的许可证。

## 企业微信

将下列环境变量填入 `.env`，再到管理页开启通知。

| 变量 | 内容 |
| --- | --- |
| `WECOM_API_BASE` | 自建企业微信网关的地址前缀。网关应转发 `/cgi-bin/gettoken` 和 `/cgi-bin/message/send`。 |
| `WECOM_CORP_ID` | 企业 ID |
| `WECOM_AGENT_ID` | 本项目使用的企业微信应用 Agent ID |
| `WECOM_AGENT_SECRET` | 该应用的 Secret |
| `WECOM_TO_USER` | 接收提醒的企业微信成员 UserID |

启用前已发现且仍未结束的演出也会进入发送流程。通知失败后按退避时间重试。

## Debian ARM64 部署

在服务器上复制配置模板，保留默认的数据库路径或将其放在容器的 `/app/data` 内。有需要时复制 `.env.example` 为 `.env` 并填入该实例的企业微信参数。

```sh
cp config.example.toml config.toml
docker compose up -d --build
```

Compose 将容器内的 3000 端口发布到宿主机的 11300 端口，并用 `djcat-data` 卷保存数据库。容器能否访问企业微信由 `WECOM_API_BASE` 指定的网关地址决定。修改部署目录的 `.env` 后，运行 `docker compose up -d` 更新容器配置。

在支持 ARM64 模拟的 x86-64 开发机上，用 Buildx 生成同一 ARM64 镜像。

```sh
docker buildx build --platform linux/arm64 --load -t djcat:local .
docker image inspect djcat:local --format '{{.Os}}/{{.Architecture}}'
docker save -o djcat-arm64.tar djcat:local
```

把镜像归档传到服务器，在部署目录加载并启动。

```sh
docker load -i djcat-arm64.tar
docker compose up -d --no-build
```
