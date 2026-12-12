<script lang="ts">
  let { value }: { value: unknown } = $props();
  const labels: Record<string, string> = {
    status: "状态",
    events: "审计事件",
    event_id: "事件 ID",
    topic: "操作事件",
    occurred_at: "发生时间",
    fact: "事件详情",
    tenant_id: "租户 ID",
    user_id: "用户 ID",
    space_id: "空间 ID",
    page_id: "页面 ID",
    site_id: "站点 ID",
    team_id: "团队 ID",
    release_id: "版本 ID",
    export_id: "导出任务 ID",
    import_id: "导入任务 ID",
    collection_id: "分组 ID",
    tag_id: "标签 ID",
    token_id: "令牌 ID",
    mount_id: "挂载 ID",
    domain_id: "域名 ID",
    grant_id: "授权 ID",
    drift_id: "漂移 ID",
    invitation_id: "邀请 ID",
    name: "名称",
    email: "邮箱",
    kind: "类型",
    role: "角色",
    frozen: "已冻结",
    current: "当前主版本",
    sequence: "版本序号",
    pages: "页面",
    toc: "目录",
    path: "页面路径",
    format: "格式",
    revision: "修订",
    body: "正文",
    hostname: "域名",
    slug: "站点标识",
    visibility: "可见性",
    primary: "主域名",
    scopes: "授权范围",
    revoked: "已撤销",
    token: "令牌",
    token_type: "认证方式",
    content_hash: "内容校验值",
    manifest_hash: "清单校验值",
    manifest: "内容清单",
    entries: "条目",
    members: "成员",
    tokens: "令牌",
    releases: "版本",
    tags: "标签",
    parent_id: "父分组 ID",
    depth: "层级",
    children: "子页面",
    user_ids: "允许访问的用户",
    detail: "说明",
    code: "错误代码",
    title: "标题",
    type: "类型",
    expires_at: "有效期至",
    attached: "已关联",
    discarded: "已废弃",
    note: "备注",
  };
  const statuses: Record<string, string> = {
    pending: "待处理",
    succeeded: "成功",
    complete: "已完成",
    failed: "失败",
  };
  const topics: Record<string, string> = {
    "user.registered": "注册帐号",
    "space.created": "创建空间",
    "page.saved": "保存页面",
    "page.path_changed": "更新页面路径",
    "site.created": "创建站点",
  };
  function record(v: unknown): v is Record<string, unknown> {
    return v !== null && typeof v === "object" && !Array.isArray(v);
  }
  function compound(v: unknown) {
    return Array.isArray(v) || record(v);
  }
  function columns(rows: Record<string, unknown>[]) {
    const priority = [
      "topic",
      "occurred_at",
      "path",
      "name",
      "email",
      "status",
      "sequence",
      "revision",
      "current",
      "fact",
    ];
    const rank = (key: string) => {
      const index = priority.indexOf(key);
      return index < 0 ? priority.length : index;
    };
    return [...new Set(rows.flatMap(Object.keys))].sort(
      (a, b) => rank(a) - rank(b),
    );
  }
  function listItems(values: unknown[]) {
    const counts = new Map<string, number>();
    return values.map((item) => {
      const text = JSON.stringify(item) ?? String(item);
      const occurrence = counts.get(text) || 0;
      counts.set(text, occurrence + 1);
      return { item, key: `${text}:${occurrence}` };
    });
  }
  function display(v: unknown, key = "") {
    if (v === null || v === undefined) return "—";
    if (typeof v === "boolean") return v ? "是" : "否";
    if (key === "status" && typeof v === "string") return statuses[v] || v;
    if (key === "topic" && typeof v === "string") return topics[v] || v;
    return String(v);
  }
</script>

{#snippet scalar(v: unknown, key = "")}
  {#if key === "token" && typeof v === "string"}
    <details><summary>显示令牌</summary><code>{v}</code></details>
  {:else if typeof v === "string" && v.length > 180}
    <details>
      <summary>展开全文（{v.length} 字符）</summary>
      <pre>{v}</pre>
    </details>
  {:else}<span
      title={key === "topic" ? String(v) : undefined}
      class:status={key === "status"}
    >
      {display(v, key)}
    </span>{/if}
{/snippet}

{#snippet renderValue(v: unknown, depth = 0)}
  {#if depth > 4}
    <details>
      <summary>展开原始数据</summary>
      <pre>{JSON.stringify(v, null, 2)}</pre>
    </details>
  {:else if Array.isArray(v)}
    {#if v.length === 0}<p class="muted">暂无记录</p>
    {:else if v.every(record)}
      <!-- svelte-ignore a11y_no_noninteractive_tabindex (The scrollable region needs keyboard focus for horizontal scrolling.) -->
      <div
        class="table-scroll"
        tabindex="0"
        role="region"
        aria-label="结果表格"
      >
        <table>
          <thead>
            <tr>
              {#each columns(v) as col (col)}<th scope="col">
                  {labels[col] || col}
                </th>{/each}
            </tr>
          </thead>
          <tbody>
            {#each v as row (row)}<tr>
                {#each columns(v) as col (col)}<td>
                    {#if compound(row[col])}<details>
                        <summary>查看详情</summary>{@render renderValue(
                          row[col],
                          depth + 1,
                        )}
                      </details>
                    {:else}{@render scalar(row[col], col)}{/if}
                  </td>{/each}
              </tr>{/each}
          </tbody>
        </table>
      </div>
      <p class="record-count">共 {v.length} 条记录</p>
    {:else}<ul class="value-list">
        {#each listItems(v) as entry (entry.key)}<li>
            {@render renderValue(entry.item, depth + 1)}
          </li>{/each}
      </ul>{/if}
  {:else if record(v)}
    <dl class="details">
      {#each Object.entries(v).filter(([, item]) => !compound(item)) as [key, item] (key)}
        <dt>{labels[key] || key}</dt>
        <dd>{@render scalar(item, key)}</dd>
      {/each}
    </dl>
    {#each Object.entries(v).filter( ([, item]) => compound(item) ) as [key, item] (key)}
      <section class="nested-result">
        <h4>
          {labels[key] || key}{#if Array.isArray(item)}<span>
              {item.length} 条
            </span>{/if}
        </h4>
        {@render renderValue(item, depth + 1)}
      </section>
    {/each}
  {:else if v === undefined}<p>操作已完成</p>
  {:else}{@render scalar(v)}{/if}
{/snippet}

<div class="result-value">{@render renderValue(value)}</div>

<style>
  .result-value {
    min-width: 0;
  }
  .details:empty {
    display: none;
  }
  .nested-result {
    margin-top: 24px;
    min-width: 0;
  }
  h4 {
    margin: 0 0 12px;
    font-size: 14px;
    font-weight: 600;
  }
  h4 span {
    margin-left: 10px;
    color: var(--muted, #6b7384);
    font-weight: 400;
    font-size: 12px;
  }
  .table-scroll {
    max-width: 100%;
    border: 1px solid var(--line, #e4e7ed);
    border-radius: 6px;
  }
  td {
    min-width: 120px;
    vertical-align: top;
  }
  td details {
    min-width: 160px;
    margin: 0;
  }
  summary {
    cursor: pointer;
    color: var(--muted, #5264d9);
    line-height: 1.7;
  }
  details[open] > summary {
    margin-bottom: 12px;
  }
  pre {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    max-height: 320px;
    overflow: auto;
    margin: 0;
  }
  code {
    overflow-wrap: anywhere;
  }
  .record-count {
    margin-top: 10px;
    font-size: 12px;
    color: var(--muted, #6b7384);
  }
  .value-list {
    margin: 0;
    padding-left: 20px;
    display: grid;
    gap: 8px;
  }
  .status {
    font-weight: 600;
  }
</style>
