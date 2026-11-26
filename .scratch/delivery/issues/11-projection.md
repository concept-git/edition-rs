# 11: 投影失败时继续提供上一份完整版本

**What to build:** 新版本已经提升，但投影或索引没有做完时，读者仍然看到上一份完整的已发布版本。失败不会把已经提升的 Release 撤掉。

**Blocked by:** 09

**Status:** resolved

- [x] 当前 Release 投影完成后，读者看到的是这一份的全部页面
- [x] 投影中途失败时，读者仍看到上一份完整版本，看不到新版本的半份页面
- [x] 失败之后，空间的当前 Release 指针仍指向已经提升的那一份
- [x] 投影重试成功后，读者才切换到新的完整版本
- [ ] 搜索在投影完成前不混入新版本的半份页面

## Comments

Resolved on `edition-delivery` after merging `d20a751`. Proved with `DATABASE_URL=postgres://edition:edition@127.0.0.1:54418/edition cargo test -p app --test projection --test mounts --test reader -- --test-threads=1`: all three passed. Before the copy existed, the reader showed the new release as soon as it was promoted, including a partial page. Search is not on this branch, so the search line was not proved. A site can still serve one complete copy per mounted space.
