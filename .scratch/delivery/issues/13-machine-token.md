# 13: 一把可撤销的机器令牌

**What to build:** 租户可以发出一把带范围的机器令牌，用它调用被授权的管理命令。撤销后立即失效。不再另做一把管理令牌。

**Blocked by:** 05

**Status:** resolved

- [x] 成员可以发行机器令牌，范围是 `identity`、`content`、`release`、`delivery`、`audit` 的一个子集
- [x] 带 `content` 范围、并且拥有空间授权的令牌可以保存页面
- [x] 缺少对应范围的令牌调用该类命令时被拒绝
- [x] 有范围但没有空间授权时，仍然不能读写该空间
- [x] 撤销后，同一把令牌立即不能再调用管理命令
- [x] 不存在单独的管理令牌产品

## Comments

Resolved on `edition-delivery` after merging `9228df4`. Proved with `DATABASE_URL=postgres://edition:edition@127.0.0.1:54355/edition cargo test -p app --test machine_token -- --test-threads=1`: 5 passed. Before the route existed, issuing a token returned 404. An empty scope list and an identity-scoped call were not exercised.
