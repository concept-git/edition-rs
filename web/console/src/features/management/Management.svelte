<script lang="ts">
  import { operations } from "./operations";
  import type { ApiClient } from "$lib/api/client";
  import { segment, ApiError } from "$lib/api/client";
  import Result from "$lib/components/Result.svelte";
  import type { Resources } from "$lib/api/resources";
  let {
    api,
    tenant,
    space,
    group,
    resources,
  }: {
    api: ApiClient;
    tenant: string;
    space: string;
    group: string;
    resources: Resources;
  } = $props();
  let available = $derived(operations.filter((x) => x.group === group));
  let selected = $state("");
  let operation = $derived(
    available.find((x) => x.id === selected) || available[0],
  );
  let values = $state<Record<string, string>>({});
  let result = $state.raw<unknown>();
  let error = $state("");
  let problem = $state.raw<Record<string, unknown> | null>(null);
  let busy = $state(false);
  let confirm = $state(false);
  let completed = $state(false);
  let attempt: { fingerprint: string; key: string } | undefined;
  const names: Record<string, string> = {
    space: "空间 ID",
    page: "页面 ID",
    site: "站点 ID",
    team: "团队 ID",
    user: "用户 ID",
    token: "令牌 ID",
    release: "版本 ID",
    collection: "分组 ID",
    domain: "域名 ID",
    mount: "挂载 ID",
    tag: "标签 ID",
    drift: "漂移 ID",
    export: "导出任务 ID",
    import: "导入任务 ID",
    tenant_id: "租户 ID",
    name: "名称",
    hostname: "域名",
    slug: "站点标识",
    email: "邮箱",
    password: "密码",
    space_id: "空间 ID",
    site_id: "站点 ID",
    user_id: "用户 ID",
    team_id: "团队 ID",
    page_id: "页面 ID",
    tag_id: "标签 ID",
    parent_id: "父分组 ID（可选）",
    scopes: "授权范围",
    user_ids: "允许访问的用户 ID",
    entries: "Bundle 条目",
  };
  function choose(id: string) {
    selected = id;
    values = {};
    result = undefined;
    error = "";
    problem = null;
    confirm = false;
    completed = false;
    attempt = undefined;
  }
  function suggestions(name: string) {
    return resources[name.replace(/_id$/, "")] || [];
  }
  async function submit() {
    busy = true;
    error = "";
    problem = null;
    result = undefined;
    completed = false;
    try {
      let path: string = operation.path;
      for (const param of operation.params) {
        const value =
          param === "tenant" || param === "tenant_id"
            ? tenant
            : values[param] || (param === "space" ? space : "");
        if (!value) throw Error(`请填写${names[param] || param}`);
        path = path.replace("{" + param + "}", segment(value));
      }
      const body: Record<string, unknown> = {};
      for (const field of operation.fields) {
        const raw = values[field.name] || "";
        if (!raw && !field.required) continue;
        if (field.type === "array" || field.type === "object") {
          let parsed;
          try {
            parsed = JSON.parse(raw);
          } catch {
            throw Error(`${names[field.name] || field.name}必须是有效 JSON`);
          }
          if (
            field.type === "array"
              ? !Array.isArray(parsed)
              : !parsed || typeof parsed !== "object" || Array.isArray(parsed)
          )
            throw Error(
              `${names[field.name] || field.name}必须是 JSON ${field.type === "array" ? "数组" : "对象"}`,
            );
          body[field.name] = parsed;
        } else if (field.type === "integer") body[field.name] = Number(raw);
        else body[field.name] = raw;
      }
      const fingerprint = JSON.stringify([path, operation.method, body]);
      if (attempt?.fingerprint !== fingerprint)
        attempt = { fingerprint, key: crypto.randomUUID() };
      result = await api.request(path, {
        method: operation.method,
        body: operation.hasBody ? body : undefined,
        key: attempt.key,
      });
      attempt = undefined;
      confirm = false;
      completed = true;
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
      if (e instanceof ApiError) problem = e.problem;
    } finally {
      busy = false;
    }
  }
</script>

<div class="management-grid">
  <nav class="operation-nav" aria-label="管理操作">
    {#each available as item (item.id)}<button
        class:active={operation.id === item.id}
        disabled={busy}
        onclick={() => choose(item.id)}
      >
        {item.label}
      </button>{/each}
  </nav>
  <section class="panel">
    <h2>{operation.label}</h2>
    <form
      inert={busy}
      aria-label={operation.label}
      aria-busy={busy}
      onsubmit={(e) => {
        e.preventDefault();
        void submit();
      }}
    >
      {#each operation.params.filter((x) => x !== "tenant" && x !== "tenant_id") as param (param)}<label>
          {names[param] || param}<input
            required
            list={`resource-${param}`}
            value={values[param] || (param === "space" ? space : "")}
            oninput={(e) => (values[param] = e.currentTarget.value)}
          />
        </label><datalist id={`resource-${param}`}>
          {#each suggestions(param) as id (id)}<option value={id}
            ></option>{/each}
        </datalist>{/each}
      {#each operation.fields as field (field.name)}
        <label>
          {names[field.name] || field.name}{field.required ? " *" : ""}
          {#if field.type === "array" || field.type === "object"}<textarea
              required={field.required}
              rows="5"
              bind:value={values[field.name]}
              placeholder={field.name === "scopes"
                ? '["content"]'
                : field.type === "array"
                  ? "[]"
                  : "{}"}></textarea>
          {:else}<input
              required={field.required}
              type={field.format === "password"
                ? "password"
                : field.format === "email"
                  ? "email"
                  : field.type === "integer"
                    ? "number"
                    : "text"}
              bind:value={values[field.name]}
              list={field.format === "uuid" ? `field-${field.name}` : undefined}
            />{/if}
        </label>
        {#if field.format === "uuid"}<datalist id={`field-${field.name}`}>
            {#each suggestions(field.name) as id (id)}<option value={id}
              ></option>{/each}
          </datalist>{/if}{/each}
      {#if operation.method !== "GET"}<label class="check">
          <input
            type="checkbox"
            bind:checked={confirm}
          />确认执行「{operation.label}」
        </label>{/if}
      <button
        class="primary"
        disabled={busy || (operation.method !== "GET" && !confirm)}
      >
        {busy ? "处理中…" : operation.label}
      </button>
    </form>
    {#if error}<p role="alert" class="error">{error}</p>{/if}
    {#if problem}<details>
        <summary>错误详情</summary><Result value={problem} />
      </details>{/if}
    {#if completed}<div class="result">
        <h3 role="status">「{operation.label}」已完成</h3>
        <Result value={result} />
      </div>{/if}
  </section>
</div>
