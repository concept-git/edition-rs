# 10: 只搜索已发布版本

**What to build:** 读者搜索只命中当前已发布的内容。搜索引擎挂了，搜索显形为失败，探活也失败，而不是一份空结果。

**Blocked by:** 09

**Status:** resolved

- [x] `GET /api/content/search` 能找到当前 Release 里的页面文字
- [x] 草稿和旧 Release 里的文字不会被搜到
- [x] 提升新版本之后，搜索结果改指新版本，不再返回已被替换的正文
- [x] Meilisearch 不可用时，搜索返回 503，`GET /health` 也返回 503
- [x] 没有站点授权的调用者不能搜索

## Comments

Resolved on `edition-delivery` at `1544c90`. Proved with `DATABASE_URL=postgres://edition:edition@127.0.0.1:54420/edition MEILISEARCH_URL=http://127.0.0.1:7701 cargo test -p app --test search --test health --test projection -- --test-threads=1`: search 2, health 3, projection 1. Before the route existed, search returned an empty 404. Search follows the complete projection, so a failed copy does not add the new pages to search. Proved by `search_stays_on_the_complete_projection_when_copying_fails`.
