# 14: 页面授权只会收窄

**What to build:** 在已有的空间授权之上，页面限制只能让可见范围变小。没有空间授权的人不会因为页面规则获得访问。

**Blocked by:** 05

**Status:** resolved

- [x] 有空间授权的成员默认可以读取该空间的页面
- [x] 加上页面限制后，不在限制名单里的成员不能读取该页面，同空间的其他页面仍可读
- [x] 没有空间授权的成员，即使被写进页面限制，也不能读取该页面
- [x] 页面限制不能扩大到空间授权之外的人
- [x] 取回页面限制后，原有空间授权恢复对该页面的访问

## Comments

Resolved on `edition-delivery` at `9db739a`. Proved with `DATABASE_URL=postgres://edition:edition@127.0.0.1:54349/edition cargo test -p app --test page_narrow -- --test-threads=1`: 1 passed. Before the route existed, `PUT` returned 404. The restriction applies to reading. Save, discard, and restore still follow the space grant, so a member left off the restriction can still change the page.
