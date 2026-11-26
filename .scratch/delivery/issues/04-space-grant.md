# 04: 没有空间授权就进不去

**What to build:** 被授予的成员可以看见并修改一个空间。没有授权的调用者被拒绝。平台运营者不会因此读到客户内容。

**Blocked by:** 02

**Status:** resolved

- [x] 成员可以创建空间，并成为该空间上被授权的人
- [x] 同一租户里没有该空间授权的成员，读取和修改都被拒绝
- [x] 授权可以授给另一个成员，授予后那个人可以读取该空间
- [x] 主体种类为 operator 的调用者，即使带着租户路径，也不能读取客户空间
- [x] 其他租户的成员不能看见这个空间

## Comments

Resolved on `edition-delivery` at `27e8941`. Proved on a clean Postgres with `cargo test -p app -p identity -p access -p authoring -p chassis`: space grant 5, session 5, lockout 3, health 3, chassis 8, OpenAPI checks. Before the routes existed, creating a space was a bare 404. A crash between the authoring commit and the access grant was not simulated. Operator denial was asserted on read.
