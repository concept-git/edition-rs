# 07: 取回某一次历史修订

**What to build:** 有空间授权的人可以把页面恢复成某一次历史修订。这次取回产生新的修订号。用过期基线去取回时，看到的是对方当前内容。

**Blocked by:** 05

**Status:** resolved

- [x] 列出一个页面的历史修订
- [x] 取回某一历史修订后，当前正文等于那一次的正文，修订号比取回前更大
- [x] 用过期修订号取回时返回 409 和对方当前页面，不覆盖
- [x] 没有空间授权的成员不能取回

## Comments

Resolved on `edition-delivery` after merging `09ff70d`. Page save itself had not been on the integration branch, so that branch was merged first. Proved with `cargo test -p app --test restore_revision --test save_page` on a private Postgres: restore 4 passed, save page 8 passed. Before the routes existed, list and restore returned 404. A crash between the revision insert and the outbox write was not simulated.
