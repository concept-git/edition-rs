# 06: 目录深度不超过 7

**What to build:** 有空间授权的人可以把页面排进该空间的目录。目录最多 7 层，第 8 层被拒绝。

**Blocked by:** 05

**Status:** resolved

- [x] 可以把已有页面放入空间目录，并读回同一棵树
- [x] 第 7 层接受，第 8 层拒绝，已有的树保持不变
- [x] 没有该空间授权的成员不能改目录
- [x] 目录项指向的页面必须属于同一空间

## Comments

Resolved on `edition-delivery` at `ac85ce0`. Proved with `cargo test -p app --test toc --test restore_revision --test save_page` on a private Postgres: toc 4, restore 4, save page 8. Before the route existed, `PUT /toc` returned 404. A crash between the toc delete and commit was not simulated.
