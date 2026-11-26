# 03: 五次错误口令锁定，冻结租户

**What to build:** 连续五次错误口令后，用户被锁定，正确口令也不能登录。租户被冻结后不能登录，已有会话也不能再改数据。

**Blocked by:** 02

**Status:** resolved

- [x] 连续五次错误口令锁定该用户
- [x] 锁定后，正确口令登录也被拒绝
- [x] 一次成功登录清除未达五次的失败计数
- [x] 冻结租户后，该租户的用户不能登录
- [x] 冻结前发出的会话在冻结后不能再修改租户数据
- [x] 未冻结的其他租户不受影响

## Comments

Resolved on `edition-delivery` at `527d91a`. Proved with `DATABASE_URL=postgres://edition:edition@127.0.0.1:54329/edition cargo test -p identity -p app -p chassis -- --test-threads=8`: 20 passed. Before the behavior existed, the fifth wrong password returned `invalid_credentials` and freeze returned 404. A closed port failed with `PoolTimedOut`. After a freeze, login, refresh, and logout are rejected with `tenant_frozen` and do not change session rows. `GET /me` still succeeds. Later modules must use that same freeze check on their own writes.
