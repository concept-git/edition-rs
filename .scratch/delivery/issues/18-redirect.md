# 18: 旧地址跳到新地址

**What to build:** 页面地址变更后写下重定向。打开旧路径到达新地址。

**Blocked by:** 06, 09

**Status:** resolved

- [x] 已发布页面的路径变更后，旧路径在读者端得到重定向
- [x] 跟随重定向到达新路径上的当前已发布页面
- [x] 新路径的内容仍只来自当前 Release
- [x] 路径没有变化时，不新增重定向
- [x] 没有空间授权的成员不能改路径

## Comments

Resolved on `edition-delivery` at `a99aaa6`. Proved with `DATABASE_URL=postgres://edition:edition@127.0.0.1:54370/edition cargo test -p app --test redirect -- --test-threads=1 --exact published_path_change_redirects_old_reader_path_to_the_current_release`: 1 passed. Before the route existed, the path change returned an empty 404. A killed process between the authoring commit and the delivery insert was not simulated. The redirect row is absent when the path change returns and present on the later reader request.
