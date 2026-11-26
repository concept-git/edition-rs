# 15: 审计可查，擦除之后迟到事件不能再认出这个人

**What to build:** 已经提交的事实可以按租户查到。一个人被擦除后留下墓碑；此后迟到的事件不能再把这个人认出来。

**Blocked by:** 05, 12

**Status:** resolved

- [x] 页面保存成功后，该租户的审计查询能看到这件已提交的事实
- [x] 事务回滚的保存不会留下审计事实
- [x] 其他租户查不到这些事实
- [x] 擦除一个已经移交所有权的用户后，审计里不再能用这个人的身份认出他
- [x] 擦除之后才到达的事件，写进去也不重新带上这个人的身份
- [x] 可以导出一段审计；导出未完成时不给出一份像已经完成的空文件

## Comments

Resolved on `edition-delivery` at `934b3c1`. Proved with `DATABASE_URL=postgres://edition:edition@127.0.0.1:54350/edition cargo test -p app --test audit -- --test-threads=1`: 4 passed. Before the route existed, the audit query returned 404. The tombstone row still stores a user id so a later fact can be matched; the query and the export do not return it. A machine token without the audit scope was not called.
