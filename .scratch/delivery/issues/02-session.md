# 02: 注册、登录、撤销会话

**What to build:** 一个人可以注册出租户和用户，登录得到管理会话，并在注销或撤销之后不能再调用管理接口。用同一个幂等键再注册一次，得到原来的结果。

**Blocked by:** 01

**Status:** ready-for-agent

- [ ] `POST /auth/register` 创建租户和第一位所有者，返回会话令牌
- [ ] `POST /auth/login` 用正确口令换取 Bearer 令牌；`GET /me` 认出这个用户
- [ ] `POST /auth/logout` 或撤销之后，原令牌不能再调用管理接口
- [ ] `POST /auth/refresh` 换发新令牌，旧令牌失效
- [ ] 同一个 `Idempotency-Key` 和同一注册请求再提交一次，返回第一次的结果，不创建第二个租户
- [ ] 错误口令登录失败，且不颁发令牌
