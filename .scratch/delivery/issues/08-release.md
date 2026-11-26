# 08: 不可变 Release，提升、回滚，只留 7 份

**What to build:** 从空间的已提交快照打出一份不可变 Release，可以提升为当前版本，也可以回滚。一个空间只有一个当前版本。归档超过 7 份就丢掉最旧的。已经发布的那一份不能被改写。提升发生在保存页面之后的另一个事务里。

**Blocked by:** 05, 06

**Status:** resolved

- [x] 构建 Release 时复制当时的页面和目录；之后再改页面，这份 Release 的内容不变
- [x] 提升把该 Release 设为空间的唯一当前版本
- [x] 回滚把当前指针指回先前一份仍保留的 Release
- [x] 一个空间的归档加上当前版本最多保留 7 份，再提升时丢掉最旧的一份
- [x] 对已发布 Release 的内容修改被拒绝
- [x] 构建或提升失败时，不留下半份当前指针；authoring 里的页面事务不受影响
- [x] `authored` 空间在页面保存成功后可以自动提升当前版本

## Comments

Resolved on `edition-delivery` at `7255ef5`. Proved with `DATABASE_URL=postgres://edition:edition@127.0.0.1:54354/edition cargo test -p app --test release -- --test-threads=4`: 7 passed. Before the route existed, build returned an empty 404. An operator calling these routes was not exercised. Failure was proved by aborting the release transaction, not by killing the process.
