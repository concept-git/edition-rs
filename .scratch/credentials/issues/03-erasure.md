# 03: 擦除成员时两把令牌各走各的

**What to build:** 成员被删除后，他的管理令牌撤销。他签发的接口令牌还在，但签发人被清掉、哈希被换掉。此后审计里迟到的事件不能再认出这个人。

**Blocked by:** 01, 02

**Status:** resolved

- [x] 删除成员后，他名下的管理令牌不能再调用管理命令
- [x] 他签发的接口令牌仍然能按自己的空间和范围工作
- [x] 该接口令牌的元数据不再包含这个成员
- [x] 擦除之后才到达的审计事件不能再带上这个成员的身份
- [x] 管理令牌的撤销和接口令牌的匿名化发生在身份自己的事务里，并留下已提交的事实

## Comments

Resolved on `credentials` at `b0aad22`. Proved with `DATABASE_URL=postgres://edition:edition@127.0.0.1:54434/edition cargo test -p app --test erasure --test api_token --test management_token -- --test-threads=1`: 9 passed. Before the change, deleting the member returned 500 because `identity.credentials` still referenced the user. Replaying the delete idempotency key and an audit export of the late event were not exercised. The credential changes and the outbox fact are written in identity's transaction; audit reads that fact on the later query.
