# edition-rs

Edition 的新实现。一个进程、一份组合根；模块内用六边形架构和 DDD。`chassis` 只做胶水：带租户的事务、幂等键、outbox 领取循环、口令封装。它直接调用 `sqlx`、`tokio`、`argon2`、`aes-gcm`，不包一层。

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
| `chassis` | 租户事务、幂等键、outbox 领取循环、口令封装 |

内部版不启用 `release` 和 `delivery`。交付版在现有模块里增加聚合。

依赖从外向内：`domain` 不依赖框架；用例持有事务。对象存储、搜索、邮件、DNS、TLS 由各模块适配器直接调用对应的库。模块之间只走公开 API。组合根是 `crates/app`。

```text
cargo run -p app
```

`GET /health` 返回 `{"status":"ok"}`。
