# 09: 私有站点上，读者只看见当前 Release

**What to build:** 在平台分配的主机名上建立一个默认私有的站点，把一个空间挂上去。读者从这台主机访问时，只看到当前 Release 里的页面。草稿和旧版本不可见。没有授权的读者被拒绝。

**Blocked by:** 08

**Status:** resolved

- [x] 创建站点后默认私有，并得到平台主机名
- [x] 把一个空间挂到站点上；站点拥有 slug，空间拥有页面路径
- [x] 有站点授权的读者可以通过 `POST /auth/session` 建立读者会话
- [x] `GET /api/content/site` 和 `GET /api/content/pages/{path}` 只返回当前 Release 中的页面
- [x] 草稿、未提升的修改和已被回滚替换的旧版本，读者都看不见
- [x] 没有站点授权的调用者，包括匿名调用，被拒绝
- [x] operator 不能靠运营者身份读到这个站点的内容

## Comments

Resolved on `edition-delivery` at `1c17d1b`. Proved with `DATABASE_URL=postgres://edition:edition@127.0.0.1:54360/edition cargo test -p app --test reader -- --test-threads=1`: 1 passed. Before the routes existed, creating a site returned an empty 404. A trashed page inside a release and a frozen tenant on `POST /auth/session` were not exercised.
