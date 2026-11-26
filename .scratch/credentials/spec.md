# 两把凭据

首版未发布。用一种凭据取代今天的机器令牌，不保留双读。

会话仍然可以做全部管理命令。运营者对客户内容没有隐式授权。

## 两种

管理令牌代表签发它的成员。范围是 `identity`、`content`、`release`、`delivery`、`audit` 的子集，只能比成员已有的授权更窄。空间和站点授权仍问 `access`。

接口令牌代表它自己，并钉死一个空间。范围只是 `read`、`write`、`publish`，且不能为空。它不继承签发人的其他授权。不能调用用户组、授权、域名或审计。

明文只在签发响应里出现一次。库里只留哈希。撤销留下记录，不删行。

## 形状

```text
Bearer = Session { user, tenant }
       | Management { token, user, tenant, scopes }
       | Api { token, tenant, space, scopes }
```

一张 `identity.credentials`：

- `management`：`user_id` 有值，`space_id` 为空，范围落在五个模块里
- `api`：`space_id` 有值，范围只在 `read` `write` `publish`

`tenant_id` 强制 RLS。按令牌哈希的 SELECT 策略在请求知道租户之前就能找到这一行。`space_id` 不建跨 schema 外键。

`access` 的主体增加 `Api`：没有 `user_id`，只承认令牌上的那一个空间。页面限制仍只能收窄读。

## 接口

- `POST /tenants/{tenant}/tokens/management`
- `POST /tenants/{tenant}/tokens/api`
- `GET` 这两条路径列出元数据，不含哈希
- `POST` 各自的 `.../{token}/revoke`

写命令接受 `Idempotency-Key`。范围不够是 403 `scope_denied`。

## 擦除

成员被删除后，他的管理令牌撤销。他签发的接口令牌还在，签发人被清掉，哈希被换掉。审计里迟到的事件不能再认出这个人。事实由身份在自己的事务里写入 outbox。

## 做法

集成分支是 `credentials`。持久化测试连真实 Postgres，库没起来时失败。先写会失败的行为测试。`domain` 只依赖标准库。
