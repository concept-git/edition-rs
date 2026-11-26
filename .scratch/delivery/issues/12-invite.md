# 12: 邀请入组，最后一位所有者要先移交

**What to build:** 被邀请的人接受之后才进入用户组。没有邀请就不能加入。邀请信会发出去。租户的最后一位所有者必须先移交，才能被删除。

**Blocked by:** 02

**Status:** resolved

- [x] 所有者可以创建用户组，并向一个邮箱发出邀请
- [x] 邀请消息包含接受链接；测试能观察到收件人和链接
- [x] 接受邀请的人成为该组成员；未接受的人不是成员
- [x] 没有邀请时，不能把自己加入该组
- [x] 租户仍有最后一位所有者时，删除该所有者被拒绝
- [x] 所有权移交之后，原来的所有者可以被删除
- [x] 过期或已接受的邀请不能再次接受

## Comments

Resolved on `edition-delivery` at `e40ea71`. Proved with `DATABASE_URL=postgres://edition:edition@127.0.0.1:54329/edition cargo test -p identity -p app -p chassis -p access -p authoring -- --test-threads=8`: 33 passed. Before the routes existed, creating a team returned 404. `SMTP_URL` was unset, so the test read the recorded recipient and accept link. Invite writes on a frozen tenant were not exercised.
