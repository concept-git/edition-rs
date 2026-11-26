# 01: chassis 胶水

**What to build:** 进程能连上 Postgres。依赖挂了，探活显形为失败，而不是一份空成功。租户之间互相读不到对方的技术行。同一幂等请求重放得到原结果，写到一半崩溃后 outbox 行仍可被再次领取。口令材料可以密封后再打开，得到原文。

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] `GET /health` 在 Postgres 能应答时返回 200，不能应答时返回 503
- [ ] 错误响应是 RFC 9457 的 `application/problem+json`，`code` 为英文
- [ ] 事务把 `app.tenant_id` 钉在当前会话上；租户 A 读不到租户 B 的 outbox 行
- [ ] 同一幂等键和同一指纹返回已存结果；指纹不同则拒绝；记录在 24 小时后失效
- [ ] outbox 可以入队、领取、完成；领取循环在 tokio 上运行；领取后崩溃，同一行能被再次领取
- [ ] 一段明文用 aes-gcm 密封后再打开，得到原来的字节；口令校验走 argon2
- [ ] 这些函数直接调用 `sqlx`、`tokio`、`argon2`、`aes-gcm`，不另包一层
- [ ] 持久化测试连真实 Postgres；库没起来时测试失败
