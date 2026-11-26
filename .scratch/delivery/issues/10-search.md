# 10: 只搜索已发布版本

**What to build:** 读者搜索只命中当前已发布的内容。搜索引擎挂了，搜索显形为失败，探活也失败，而不是一份空结果。

**Blocked by:** 09

**Status:** ready-for-agent

- [ ] `GET /api/content/search` 能找到当前 Release 里的页面文字
- [ ] 草稿和旧 Release 里的文字不会被搜到
- [ ] 提升新版本之后，搜索结果改指新版本，不再返回已被替换的正文
- [ ] Meilisearch 不可用时，搜索返回 503，`GET /health` 也返回 503
- [ ] 没有站点授权的调用者不能搜索
