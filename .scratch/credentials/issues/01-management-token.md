# 01: 管理令牌取代机器令牌

**What to build:** 成员签发一把管理令牌，明文只出现这一次。范围是五个模块的子集。带 `content` 且已有空间授权时可以保存页面。范围不够被拒绝。范围够但没有空间授权仍被拒绝。撤销后立即失效。

**Blocked by:** None (can start immediately)

**Status:** resolved

- [x] `POST /tenants/{tenant}/tokens/management` 签发管理令牌，响应里的明文不能再从列表接口读到
- [x] 范围只能是 `identity`、`content`、`release`、`delivery`、`audit` 的子集，写错被拒绝
- [x] 带 `content` 且拥有空间授权的令牌可以保存页面
- [x] 缺少 `content` 的令牌不能保存页面
- [x] 有 `content` 但没有空间授权时，仍然不能保存页面
- [x] 撤销后同一把令牌立即不能再调用管理命令
- [x] 不再存在一条叫机器令牌的签发路径

## Comments

Resolved on `credentials` at `5910273`. Proved with `DATABASE_URL=postgres://edition:edition@127.0.0.1:54430/edition cargo test -p app --test management_token -- --test-threads=1`: 5 passed. `credential` 5 and `bearer` 2 also passed. Before the route existed, the request returned 405. The in-memory carrier in identity is still named `Credential::Machine`; the rules live in the `credential` crate.
