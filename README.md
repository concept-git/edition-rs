# edition-rs

Edition 的新实现。一个进程、一份组合根；模块内用六边形架构和 DDD。技术组件放在 `platform`：数据库事务和幂等存储、outbox 传输、日志初始化。口令与凭据规则归属 identity。

仓库按**发布版**开工。内部版是它的子集。交付版沿同一批模块往上加，不另起技术模块。

## 三个版本

### 内部版

对标 [Outline](https://www.getoutline.com/)、[BookStack](https://www.bookstackapp.com/)。团队在同一处书写和阅读，页面保存后，有权限的人立刻能搜到。没有发版闸门，也没有对外站点。

留下：用户、口令、会话、空间、嵌套页面、空间级授权、当前内容搜索、回收站。

### 发布版

对标 [GitBook](https://www.gitbook.com/)、[Mintlify](https://www.mintlify.com/)。作者维护草稿，发布形成不可变版本，读者只看到当前主版本。站点先用平台分配的主机名，默认私有。这是本仓库的目标。

在内部版之上增加：租户、页面收窄、修订取回、目录、Release（单主版本、回滚）、Site、只检索已发布版本、机器令牌。

### 交付版

对标 [Document360](https://document360.com/)、[Confluence](https://www.atlassian.com/software/confluence) 里「把知识交到多个站点」的那一层。一个空间可以挂到多个站点，自有域名对外，地址变更后旧链接仍然可达，成员按组授权，内容可以导入导出，操作可以追溯。

在发布版之上增加：用户组与邀请、自有域名、重定向、分组与标签、多站点挂载、Bundle 导入导出、审计。

## 三版都不做

Webhook、访问统计、插件市场、租户自定义内容类型。同类产品把它们做成集成或插件，不属于这条主路径。

## 模块

| 模块 | 发布版 |
| --- | --- |
| `identity` | 租户、用户、口令、会话、机器令牌 |
| `access` | 授权 |
| `authoring` | 空间、页面、修订、目录 |
| `release` | 不可变版本 |
| `delivery` | 站点、已发布阅读与搜索 |
| `platform` | 数据库事务、幂等存储、outbox 传输、日志初始化 |

内部版不启用 `release` 和 `delivery`。交付版在现有模块里增加聚合。

每个业务模块包含独立的 `*-domain`、`*-application`、`*-adapters` crate。依赖从外向内：`domain` 不依赖框架；application 用例持有事务。对象存储、搜索、邮件、DNS、TLS 由各模块适配器直接调用对应的库。模块之间只走公开 API。组合根是 `crates/app`。

```text
cargo run -p server
```

`GET /health` 返回 `{"status":"ok"}`。

## 管理控制台

前端位于 [`web/console`](web/console/README.md)，采用 SvelteKit 和 Tiptap / CodeMirror；以模块 OpenAPI 生成类型和管理表单契约。启动方式、已支持能力和接口边界见控制台说明。

## 后端布局与依赖

```text
crates/
├── server/
├── platform/
│   ├── db/
│   ├── outbox/
│   └── log/
├── identity/{domain,app,io}/
├── access/{domain,app,io}/
├── audit/{domain,app,io}/
├── authoring/{domain,app,io}/
├── release/{domain,app,io}/
└── delivery/{domain,app,io}/
```

- `domain` 保存业务规则与领域类型，无 HTTP、数据库或外层 crate 依赖。
- `app`（`*-app`）保存用例、端口与跨模块契约；可引用其他模块的 `*-app` 契约，不能引用 `*-io`。
- `io`（`*-io`）实现端口、HTTP、Postgres、邮件、对象存储、搜索和跨模块网关。`release` 的 `AuthoringReader` 与 `delivery` 的 `BusinessGateway` 将用例与具体模块装配分离。
- `server` 装配路由、数据库、外部实现与发布后钩子。`platform` 不依赖业务模块；`db` 的租户会话设置只提供 RLS 隔离机制，不判断租户、用户或权限。
- 原 credential 规则进入 `identity-domain`；bearer 算法与口令处理进入 `identity-app`。没有独立 concepts、skills 或 chassis 技术总包。

各模块的 OpenAPI 和 migrations 归属其 `io` crate。原 PostgreSQL `chassis` schema、迁移版本与校验和保持不变，避免目录重构改变现存数据库的迁移历史。前端生成器直接读取新路径。

验证依赖边界：`python3 scripts/check-architecture.py`。基础校验：`cargo test --workspace --lib`。数据库集成测试需要独立 Postgres（使用 `crates/platform/db/postgres/init.sql` 初始化 edition 角色）及 Meilisearch；设置 `DATABASE_URL` 和 `MEILISEARCH_URL` 后执行 `cargo test --workspace --tests -- --test-threads=1`。
