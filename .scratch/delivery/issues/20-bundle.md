# 20: Bundle 导入与导出，失败重试不产生第二份 Release

**What to build:** `authored` 空间拒绝导入。`synced` 空间接受一份 bundle，成功时形成一份 Release，并可以再导出一份包。失败的任务重试不会再创建一份 Release。

**Blocked by:** 08

**Status:** resolved

- [x] bundle 只有一种格式：清单包含路径、格式、内容哈希和目录位置，字节在对象存储
- [x] 向 `authored` 空间导入被拒绝，不创建 Release
- [x] 向 `synced` 空间导入成功后，形成一份 Release，读者在提升后能看到其中的页面
- [x] 从空间导出得到一份同样格式的包，再导入到另一个 `synced` 空间后页面路径与正文一致
- [x] 导入或导出失败后重试，仍然只有一份 Release，没有第二份当前指针
- [x] 同一个失败任务的重试继续原任务，不新开一个会再发布一次的任务

## Comments

Resolved on `edition-delivery` at `0aed883`. Proved with `DATABASE_URL=postgres://edition:edition@127.0.0.1:54361/edition cargo test -p app --test bundle -- --test-threads=4`: 4 passed. Before the routes existed, import and export returned 404. The imported pages were read through the release read API, not the reader HTTP API. Failure was a database trigger aborting the job, not a killed process.
