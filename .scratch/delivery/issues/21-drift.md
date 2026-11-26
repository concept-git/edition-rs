# 21: 热修漂移必须确认才能覆盖

**What to build:** `synced` 空间上的热修造成漂移。下一次导入要覆盖之前，必须先确认这份漂移。未确认则拒绝覆盖。

**Blocked by:** 20

**Status:** resolved

- [x] `synced` 空间在导入之后又保存页面，该空间被标成相对最近一次导入有漂移
- [x] 未确认漂移时，下一次导入被拒绝，当前 Release 和页面都保持原样
- [x] 确认漂移之后，导入可以覆盖，并形成新的一份 Release
- [x] 没有漂移时，导入不要求确认
- [x] 确认只作用于这一次已看见的漂移；确认之后又发生的热修会再次要求确认

## Comments

Resolved on `edition-delivery` at `8a15cd8`. Proved with `DATABASE_URL=postgres://edition:edition@127.0.0.1:54374/edition cargo test -p app --test drift --test bundle -- --test-threads=1`: drift 1 passed, bundle 4 passed. Before the check existed, the import after a hotfix returned 201 and created another release. Idempotency replay of a confirmation was not exercised.
