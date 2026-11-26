# 19: 分组与标签

**What to build:** 有空间授权的人可以给页面打标签，并把页面放进分组。分组嵌套不超过 3 层。

**Blocked by:** 05

**Status:** resolved

- [x] 可以创建标签，并把标签加到同一租户的页面上，也能取下
- [x] 可以创建分组，把页面放进分组，并读回成员
- [x] 分组第 3 层接受，第 4 层拒绝，已有分组保持不变
- [x] 没有空间授权的成员不能改该空间页面的标签或分组
- [x] 标签和分组不改变页面的修订冲突规则

## Comments

Resolved on `edition-delivery` at `ca30f21`. Proved with `DATABASE_URL=postgres://edition:edition@127.0.0.1:54351/edition cargo test -p app --test collections -- --test-threads=8`: 5 passed. Before the routes existed, creating a tag returned 404. Idempotency replay and a frozen tenant were not exercised on these routes.
