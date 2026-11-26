# 05: 保存页面，过期基线退回对方内容

**What to build:** 有空间授权的人可以创建页面并保存。保存带上修订号；基线过期时看到对方当前内容，自己的正文不会覆盖对方。正文超过上限被拒绝。回收站里的页面可以恢复。对象存储挂了，保存失败而不是假装成功。

**Blocked by:** 04

**Status:** resolved

- [x] 有授权的成员可以创建页面；格式只能是 markdown、html、text
- [x] 保存必须带上当前修订号；成功后修订号增加，正文按内容哈希放进对象存储
- [x] 用过期修订号保存时返回 409，响应里是对方当前页面，库里的正文仍是对方的
- [x] 正文超过 2MiB 被拒绝，不写入对象存储
- [x] 页面、修订和 outbox 在同一个事务里写下；事务失败时三者都不留下
- [x] 丢弃的页面进入回收站，恢复后回到可编辑状态
- [x] 没有空间授权的成员不能保存
- [x] 对象存储不可用时，保存返回 503，探活也变为 503
- [x] 重复的 `Idempotency-Key` 重放同一次保存的结果

## Comments

Resolved on `edition-delivery` at `008cdec`. Proved on a private Postgres with `cargo test -p app -p authoring -p chassis -p identity -p access`: save page 8, plus the earlier session, lockout, invite, space grant, health, and chassis tests. Before the route existed, create returned 404. A crash after the object write and before commit was not simulated.
