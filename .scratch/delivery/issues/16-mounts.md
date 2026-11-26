# 16: 一个空间挂到多个站点，路径不能互相遮挡

**What to build:** 同一个空间可以挂到多个站点。站点拥有 slug，空间拥有页面路径。会形成前缀冲突的挂载被拒绝。

**Blocked by:** 09

**Status:** resolved

- [x] 同一个空间可以挂到两个站点，两边的读者都看到该空间的当前 Release
- [x] 站点决定 slug，空间决定页面路径；同一站点上两个挂载的路径不能互为前缀
- [x] 造成前缀冲突的挂载被拒绝，已有挂载保持不变
- [x] 卸下一个挂载后，另一个站点上的挂载仍然可读
- [x] 没有站点授权的读者仍然被拒绝

## Comments

Resolved on `edition-delivery` at `9d5403f`. Proved with `DATABASE_URL=postgres://edition:edition@127.0.0.1:54416/edition cargo test -p app --test mounts --test reader -- --test-threads=1`: both passed. Before the change, a second mount on one site returned `site_already_mounted`. A prefix that appears only after a later promotion was not exercised.
