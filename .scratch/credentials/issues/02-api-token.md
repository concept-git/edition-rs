# 02: 接口令牌钉在一个空间上

**What to build:** 成员签发一把接口令牌，必须指定一个空间。它以自己的身份读写和发布这个空间，不必再授一次。不能读另一个空间，也不能调用用户组、授权、域名或审计。明文只出现一次，撤销后失效。

**Blocked by:** 01

**Status:** resolved

- [x] `POST /tenants/{tenant}/tokens/api` 要求名称、`read`/`write`/`publish` 范围和 `space_id`，缺空间或范围为空被拒绝
- [x] 带 `write` 的令牌可以保存它所钉住的空间里的页面，不必另有空间授权
- [x] 带 `read` 的令牌可以读取该空间的页面，带 `publish` 的令牌可以发布该空间
- [x] 同一把令牌不能读写另一个空间
- [x] 调用用户组、授权、域名或审计被拒绝，码是 `scope_denied`
- [x] 列表不含哈希，撤销后令牌立即失效

## Comments

Resolved on `credentials` at `07cf0bc`. Proved with `DATABASE_URL=postgres://edition:edition@127.0.0.1:54432/edition cargo test -p app --test api_token --test management_token -- --test-threads=1`: API 3 passed, management 5 passed. Before the route existed, issuing without a space returned 404. A page restriction on an API read, an idempotency mismatch, and a frozen tenant were not exercised.
