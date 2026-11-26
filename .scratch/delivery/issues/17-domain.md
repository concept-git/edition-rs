# 17: 未验证的域名不能成为主域名

**What to build:** 给站点添加自有域名。DNS 和证书都验证通过之前，它不能被设成主域名。

**Blocked by:** 09

**Status:** resolved

- [x] 可以为站点添加一个自有域名，添加后它还不是主域名
- [x] DNS 或证书尚未通过时，把它设成主域名被拒绝
- [x] DNS 与证书都通过后，可以把它设成主域名，读者从该主机名进入这个站点
- [x] 验证失败不会改掉当前主域名
- [x] 没有站点管理授权的成员不能添加或提升域名

## Comments

Resolved on `edition-delivery` at `ee2dd4f`. Proved with `DATABASE_URL=postgres://edition:edition@127.0.0.1:54372/edition cargo test -p app --test domain -- --test-threads=1`: 1 passed. Before the route existed, adding a domain returned an empty 404. The HTTP test used a scripted DNS and certificate adapter. The `hickory-resolver` and `rustls` adapters were not called.
