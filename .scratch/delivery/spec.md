# 交付版规格

一个进程的模块化单体，最终目标是交付版。内部版和发布版是同一批模块上的子集，不另起技术模块。

不做：Webhook、访问统计、插件市场、租户自定义内容类型、第二把管理令牌。

## 结构

组合根是 `app`。业务模块是 `identity`、`access`、`authoring`、`release`、`delivery`、`audit`。`audit` 到审计那张单再加入工作区。

每个业务 crate：

```text
src/lib.rs       只重新导出 api
src/api.rs       其他模块可以引用的类型和函数
src/domain/      纯规则，只依赖标准库
src/usecase/     持有事务，定义端口
src/adapters/    http、postgres，以及这个模块自己用的外部客户端
```

`domain` 不依赖框架、`sqlx` 或 HTTP。数据在适配器边界检查一次，里面信任它。非法状态用枚举写不出来。

其他模块只依赖某个模块的公开 `api`。跨模块传递 id 和已经发生的事实。一个数据库事务只留在一个模块里。需要后续动作时，在同一个事务里写 outbox；订阅者再开自己的事务。

`chassis` 是胶水，不是业务模块，也不是第二套框架。预期约 500 行，硬上限 1,000。只做这五件事，函数直接调用 `sqlx`、`tokio`、`argon2`、`aes-gcm`：

- 打开事务并 `SET LOCAL app.tenant_id`
- 幂等键：同一指纹重放，不同指纹拒绝，保留 24 小时
- outbox 入队、领取、完成
- tokio 上的领取循环；崩溃后同一行可以再被领取
- 口令校验，以及用 aes-gcm 密封后再打开

不包装 `object_store`、Meilisearch、`lettre`、`hickory-resolver`、`rustls`。用到它们的模块在自己的适配器里直接调用。

对象存储、搜索、发信分别随保存页面、已发布搜索、邀请这三张单出现。探活随这些依赖加入：依赖挂了返回 503，探活也变为 503，不返回空列表。

## 数据

一个 PostgreSQL。业务表都有 `tenant_id`，强制 RLS，策略比较 `tenant_id` 与 `current_setting('app.tenant_id')`。schema 之间不建外键，跨模块引用是 UUID v7。正文、附件和 bundle 的字节在对象存储，库里存内容哈希。本地对象存储是一个目录。

| schema | 表 |
| --- | --- |
| `chassis` | `idempotency_keys` `outbox` |
| `identity` | `tenants` `users` `sessions` `machine_tokens` `teams` `memberships` `invitations` |
| `access` | `grants` `page_restrictions` |
| `authoring` | `spaces` `pages` `revisions` `toc_nodes` `collections` `collection_nodes` `tags` `page_tags` |
| `release` | `releases` `current_releases` `import_jobs` `export_jobs` |
| `delivery` | `sites` `mounts` `domains` `redirects` `documents` |
| `audit` | `events` `tombstones` `exports` |

`pages.revision` 是乐观锁。`current_releases.space_id` 唯一。`documents` 是某个站点上某一已发布页面的读模型，不写回 `authoring.pages`。Meilisearch 每个已发布版本一个索引，不进 Postgres。

迁移用 `sqlx migrate`，一个 schema 一个目录。时间类型用 `time`。没有 ORM。

## 身份与授权

管理会话和机器令牌都是 `Authorization: Bearer` 里的不透明令牌。

每个命令先向 `identity` 要主体，再向 `access` 要允许或拒绝。主体种类是 `member` 或 `operator`。`operator` 对客户内容没有隐式授权，访问检查只认 `member` 的授权。

授权落在站点和空间上。新站点默认私有。页面限制只会收窄，不会把没有空间授权的人放进来。

机器令牌可撤销，范围是固定枚举，可多选：`identity`、`content`、`release`、`delivery`、`audit`。范围决定能碰到哪类管理命令；空间和站点仍要授权。不另做一把管理令牌。

连续五次错误口令锁定用户。租户可以冻结；冻结后不能登录，已有会话也不能改数据。加入用户组必须先接受邀请。最后一位所有者必须先移交才能被删除。

## 内容与发布

空间是内容的家，种类是 `authored` 或 `synced`。页面格式是 `markdown`、`html`、`text`。正文上限 2MiB。保存带上修订号；基线过期时返回 409 和对方当前页面，不覆盖。回收站可以恢复。取回历史修订会产生新的修订号。目录深度不超过 7。分组深度不超过 3。

保存页面时，页面、修订和 outbox 在同一个事务里写下。

Release 不可变。一个空间只有一个当前版本，提升和回滚都改这根指针。归档保留 7 份。提升发生在 authoring 那次事务之后的另一个事务里。`authored` 空间可以在保存后自动提升。`authored` 拒绝 bundle 导入。`synced` 接受 bundle；热修造成漂移，下一次覆盖前必须确认。失败的导入或导出重试不会创建第二份 Release。

Bundle 只有一种格式：一份清单，列出路径、格式、内容哈希和目录位置，字节在对象存储。

一个空间可以挂到多个站点。站点拥有 slug，空间拥有页面路径，路径不能形成前缀冲突。读者只看见当前已发布版本。投影或索引失败时，继续提供上一份完整版本，并且不撤回已经提升的 Release。未验证的域名不能成为主域名。地址变更写下重定向，旧路径到达新地址。

审计记录已经提交的事实。主体被擦除后留下墓碑；此后迟到的事件不能再把这个人认出来。

## HTTP

错误是 RFC 9457，`application/problem+json`，机器可读的 `code` 用英文。管理端写命令接受 `Idempotency-Key`。OpenAPI 用 `utoipa` 从入站类型生成，并纳入版本库。

管理端：

- `POST /auth/register` `POST /auth/login` `POST /auth/logout` `POST /auth/refresh` `POST /auth/password`
- `GET /me`
- `GET /tenants/{tenant}`，以及冻结
- `.../teams` `.../invitations` `.../tokens` `.../grants`
- `.../spaces` `.../pages` `.../revisions` `.../toc` `.../collections` `.../tags`
- `.../spaces/{space}/releases`：构建、提升、回滚、丢弃
- `.../imports` `.../exports`
- `.../sites` `.../mounts` `.../domains` `.../redirects`
- `.../audit`

读者端按站点主机名区分：

- `POST /auth/session`
- `GET /api/content/site`
- `GET /api/content/pages/{path}`
- `GET /api/content/search`

## 测试与预算

持久化测试使用真实 PostgreSQL，连接串是 `DATABASE_URL`。库没起来时测试失败，不跳过。先写会失败的行为测试，看到它因为预期原因失败，再写最小实现。测试从 HTTP 或模块公开 API 调用，检查调用者看得到的结果。

手写预算大约：`chassis` 500，`identity` 1,600，`access` 500，`authoring` 2,200，`release` 1,800，`delivery` 1,800，`audit` 500，`app` 250。生产 Rust 超过 11,000 行就先删掉重复的端口、DTO 或映射。生成的 OpenAPI 和 `Cargo.lock` 不计入。

## 做法

一个决定只放一处。先定表和枚举，再写规则。会并发写的状态不共享：一个模块一个事务，修订号乐观锁，outbox 只有一个领取者。做两次，或者做到一半崩溃再做，结果相同。先删掉一层，再考虑加抽象。
