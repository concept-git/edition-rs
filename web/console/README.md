# Edition 管理控制台

SvelteKit 3 + Svelte 5 + TypeScript + Tailwind CSS 4 静态 SPA。参考 agent-account/web/console 的 feature-first 组织、窄图标栏与二级导航、中文紧凑布局。后端契约来自仓库六个模块的 openapi.json；不依赖参考工程运行。

## 启动与验证

在本目录执行（Node 24+、pnpm 12）：

```sh
rtk proxy pnpm install --frozen-lockfile
rtk proxy pnpm dev
rtk proxy pnpm check:api
rtk proxy pnpm check
rtk proxy pnpm test
rtk proxy pnpm test:e2e
rtk proxy pnpm build
```

开发服务器将 `/backend/*` 转发至 `http://127.0.0.1:8080`，可用 `API_TARGET` 指定其他后端。后端按仓库 README 启动；首次使用可在登录页创建租户。请保存租户 ID 和创建资源时返回的 ID。会话仅存内存，刷新浏览器后需要重新登录；未保存草稿提供离开提示与下载。

生产输出 `build/`，使用同源入口转发 `/backend/*`，去掉 `/backend` 前缀。附带的 Caddyfile 可在本目录运行 `rtk proxy caddy run --config Caddyfile` 作本地部署示例；正式部署按环境配置 HTTPS、上游地址及静态根目录。运行静态产物不需要 Node。

## 架构

- `src/app`：会话生命周期、导航、依赖装配；无全局会话单例。
- `src/features/authoring`：类型化空间／页面仓库与工作台、乐观锁保存、历史恢复、回收站状态、路径及目录编辑。
- `src/features/editor`：`EditorFactory` / `EditorPort` 隔离 Tiptap，CodeMirror 负责源码。更换富文本引擎只需要实现工厂并注入 `ContentEditor`。
- `src/features/management`：分组标签、授权、发布、Bundle、站点域名、团队邀请、机器令牌、审计；表单元数据从 OpenAPI 生成，本地仅维护中文操作名称与分组。
- `src/shared/api`：无状态 HTTP 客户端及生成类型。`gen:api` 生成类型和管理操作目录，`check:api` 检测契约漂移。

编辑器使用 MIT 开源 Tiptap StarterKit、Markdown、表格、图片和任务列表扩展。Markdown 官方扩展当前仍标记为 Beta，依赖已锁定。参考 https://tiptap.dev/docs/editor/markdown/getting-started/basic-usage 。不接入 Tiptap Cloud 或付费转换服务。

正文始终以接口规定的 `format` + `body` 保存，不把 Tiptap JSON 写入后端。默认源码模式原样保留内容，只有用户修改可视化文档时才序列化；自定义 HTML、未知 Markdown 扩展应保持源码编辑，以免富文本 schema 归一化丢失信息。HTML 进入可视化编辑器前经 DOMPurify 清理。当前工具栏覆盖常用格式、表格和撤销重做；图片／任务列表节点能保留，尚无媒体上传服务。

## 后端行为与界面边界

- 身份鉴权为 Bearer。401 显示重新登录界面并保留已挂载工作台；403 原样展示服务器拒绝，不猜测权限。所有授权最终由后端判断。
- 写请求带 Idempotency-Key。页面保存、登录注册、管理表单对相同失败请求保留原 key 供手动重试；不自动重试写入。其他生命周期按钮每次显式操作使用新 key。
- 页面保存／改路径／恢复修订使用当前 revision。409 返回服务器页面时保留本地草稿，用户可下载、比较并主动载入服务器版本。
- 后端支持 markdown / html / text，正文最多 2 MiB；空间 kind 为 authored / synced。
- 缺少空间／页面／站点／团队全量列表，因此提供 ID 定位；页面目录提供已放入目录的页面入口，未伪造总数、列表或搜索。
- 回收站目前支持已知页面 ID 的移入与恢复，没有全量回收站接口。
- 目录目前使用 CodeMirror 编辑后端 nodes / children 结构；尚未实现拖拽树。分组、标签、站点、团队目前为管理操作表单，不是后端不存在的完整资源列表。
- 发布版只提供构建、查询、主版本切换、回滚、废弃；后端 immutable release 的 rewrite 拒绝接口不作为可用编辑功能呈现。
- 成员与令牌页包含限定空间的 API token 与 management token。management scopes 为 identity / content / release / delivery / audit；API token 以接口规定的空间与 scopes 为边界。
- 平台 operator 登录与冻结租户不属于租户管理界面。邀请邮件 URL 现有独立接受页面，PUBLIC_BASE_URL 应指向前端入口。`/reader` 是本地阅读预览：Vite 将 `/site-backend/<hostname>/*` 发往固定 API_TARGET 并设置站点 Host，仍使用真实登录与授权。该代理仅在开发服务器生效，现有静态部署配置不提供此能力，不能当成正式门户已交付。

## 测试范围

HTTP 单测覆盖 Bearer、幂等键、409 错误载荷和 401/403 分流。Playwright 在测试中拦截 API，验证登录、空间与页面打开、CodeMirror 与 Tiptap 编辑、冲突保留与恢复后保存、桌面／深色／移动端截图、无障碍结构（不包含自动色彩对比检查）。运行时没有 mock 回退。真实数据库、邮件、DNS/TLS、搜索与对象存储联调尚需部署环境验证。

## 当前修复状态

本轮全流程验收已收结为「体验问题待修复」，未给出最终交付通过结论。已转入 [控制台体验问题修复项目](../../.scratch/console-repair/spec.md)，分别跟踪结果显示、业务操作路径、状态连续性、发布语义、读者交付和验收方法。自动检查通过不等于这些问题已关闭。
