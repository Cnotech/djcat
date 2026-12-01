# DJCat

DJCat 每天从网易云音乐查询指定艺人的演出，提供本地状态页，并通过企业微信自建应用发送新演出提醒。

## 本地运行

复制 `config.example.toml` 为 `config.toml`，然后运行。

```powershell
Copy-Item config.example.toml config.toml
cargo run --locked -- serve
```

在浏览器打开 [管理页](http://127.0.0.1:3000/)。首页上方列出最近演出，下方通过「添加艺人」维护监控列表。右键点击艺人头像，或使用该艺人的「更多操作」按钮，可以移除艺人。右上角「设置」打开抓取计划和企业微信通知。若只想查询一次，可运行 `cargo run --locked -- 747030`。单次查询模式不写入服务的状态，也不会发送通知。

程序每天在配置的当地时间和随机窗口内选择一次启动时刻，默认北京时间 09:00–09:15。持续运行时，请求逐个发送，每次请求完成后等待 61 到 121 秒。分页和重试也使用同一间隔。重启后会继续未完成的批次，当天错过的批次会在启动后补跑。

在「设置 → 抓取计划」点击「立即抓取」，可以对当前监控的艺人额外抓取一次。临时抓取与每日抓取共用请求间隔，已有批次会先完成。抓取进度显示在按钮旁，每日计划时间保持原设定。

监控艺人、抓取计划和通知开关记录在 redb。新增艺人从下一轮开始抓取，移除后立即从管理页消失，并跳过后续尚未发出的请求。修改计划后会重新计算下一轮启动时间。如果已经在抓取，会先完成本轮再应用新的计划。旧版 TOML 中的艺人、计划和开关在首次打开数据库时导入一次。导入后可从 TOML 删除这几项。

`storage.path` 的相对路径以配置文件所在目录为基准。抓取失败时，状态页显示错误并保留最近一次成功的演出列表。首次发现某个艺人的未结束演出时创建通知，之后按艺人 ID 和演出 ID 去重。

头像和封面下载到数据库旁的 `images/` 目录。更换图片需要重新下载，下载失败时会继续使用已有缓存。艺人资料和补齐旧演出封面的请求使用与演出抓取相同的间隔。Docker 部署时图片与数据库一起保存在 `/app/data` 持久卷里。

## 距离与演出地图

在右上角「设置」的「我的位置」中，可以搜索城市、地址、地标，或在地图上选点。确认位置后，浏览器会保存它并计算各场演出的估算直线距离，可以随时清除位置。距离与地图标记使用网易云提供的场馆坐标，地图只标注有坐标的演出。

首页的演出地图默认显示全国范围，可用鼠标滚轮缩放。红色标记表示演出场馆，蓝色标记表示已保存的个人位置。点击场馆标记可以查看演出时间和详情。

地图使用天地图 WMTS 的矢量底图和中文注记，地点搜索使用天地图地名搜索 API。在[天地图服务中心的「我的应用」](https://cloudcenter.tianditu.gov.cn/center/development/myApp)登录后创建浏览器端应用，按实际访问地址配置域名限制，然后将 Key 填到 `TIANDITU_WEB_KEY`。本地启动从进程环境变量读取，Docker Compose 从项目的 `.env` 读取。设置后重启服务。

## 企业微信

在运行时提供下列环境变量，再到管理页开启通知。Docker Compose 可以从项目目录的 `.env` 读取它们，本地运行用进程环境变量。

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

Compose 将状态页发布到宿主机的 `127.0.0.1:3000`，并用 `djcat-data` 卷保存数据库。容器能否访问企业微信由 `WECOM_API_BASE` 指定的网关地址决定。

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
