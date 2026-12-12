<script lang="ts">
  import { beforeNavigate } from "$app/navigation";
  import { ApiError } from "$lib/api/client";
  import type { ApiClient } from "$lib/api/client";
  import { authoring, type Page, type Revision } from "../data/authoring";
  import ContentEditor from "../../editor/ContentEditor.svelte";
  import type { ContentFormat } from "../../editor/port";
  let {
    api,
    tenant,
    space,
    page,
    oncreated,
  }: {
    api: ApiClient;
    tenant: string;
    space: string;
    page: Page | null;
    oncreated: (page: Page) => void;
  } = $props();
  let current = $derived(page);
  let body = $derived(page?.body || "");
  let path = $derived(page?.path || "");
  let format = $derived((page?.format || "markdown") as ContentFormat);
  let busy = $state(false);
  let error = $state("");
  let notice = $state("");
  let conflict = $state.raw<Page | null>(null);
  let history = $state.raw<Revision[] | null>(null);
  let generation = $state(0);
  let dirty = $derived(
    body !== (current?.body || "") ||
      path !== (current?.path || "") ||
      format !== (current?.format || "markdown"),
  );
  let service = $derived(authoring(api, tenant, space));
  let attempt: { fingerprint: string; key: string } | undefined;
  beforeNavigate(({ cancel }) => {
    if (dirty && !window.confirm("页面尚未保存，确定离开？")) cancel();
  });
  function unload(event: BeforeUnloadEvent) {
    if (dirty) event.preventDefault();
  }
  async function run(action: () => Promise<void>) {
    busy = true;
    error = "";
    notice = "";
    try {
      await action();
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
      if (e instanceof ApiError && e.problem.page)
        conflict = e.problem.page as Page;
    } finally {
      busy = false;
    }
  }
  async function save() {
    await run(async () => {
      if (!path.trim()) throw Error("请填写页面路径。");
      if (new TextEncoder().encode(body).byteLength > 2 * 1024 * 1024)
        throw Error("页面正文不能超过 2 MiB。");
      const fingerprint = JSON.stringify([
        current?.page_id,
        current?.revision,
        body,
        format,
        path,
      ]);
      if (attempt?.fingerprint !== fingerprint)
        attempt = { fingerprint, key: crypto.randomUUID() };
      let saved = current
        ? await service.save(
            current.page_id,
            { revision: current.revision, format, body },
            attempt.key,
          )
        : await service.create({ path, format, body }, attempt.key);
      current = saved;
      body = saved.body;
      attempt = undefined;
      conflict = null;
      notice =
        path !== saved.path
          ? "正文已保存；路径尚未更新，请点击更新路径。"
          : "正文已保存";
      if (!page) oncreated(saved);
    });
  }
  async function rename() {
    if (!current) return;
    await run(async () => {
      const saved = await service.path(
        current!.page_id,
        path,
        current!.revision,
      );
      current = saved;
      path = saved.path;
      notice = "路径已更新";
    });
  }
  async function lifecycle() {
    if (
      !current ||
      !window.confirm(current.trashed ? "恢复此页面？" : "将此页面移入回收站？")
    )
      return;
    await run(async () => {
      current = await service.lifecycle(
        current!.page_id,
        current!.trashed ? "restore" : "discard",
      );
      notice = "页面状态已更新";
    });
  }
  function acceptServer() {
    if (!conflict || !window.confirm("放弃本地修改并载入服务器版本？")) return;
    current = conflict;
    body = conflict.body;
    path = conflict.path;
    format = conflict.format as ContentFormat;
    conflict = null;
    error = "";
    notice = "已载入服务器版本";
    generation++;
  }
  function downloadDraft() {
    const url = URL.createObjectURL(new Blob([body], { type: "text/plain" }));
    const a = document.createElement("a");
    a.href = url;
    a.download =
      "draft." +
      (format === "markdown" ? "md" : format === "html" ? "html" : "txt");
    a.click();
    URL.revokeObjectURL(url);
  }
</script>

<svelte:window onbeforeunload={unload} />
<div class="page-toolbar">
  <div>
    <h2>{current ? current.path : "新建页面"}</h2>
    {#if current || dirty}<p class="muted">
        {current
          ? `修订 ${current.revision} · ${current.trashed ? "已在回收站" : "草稿"}`
          : ""}{dirty ? (current ? " · 尚未保存" : "尚未保存") : ""}
      </p>{/if}
  </div>
  <div class="spacer"></div>
  <button onclick={downloadDraft}>下载草稿</button><button
    class="primary"
    disabled={busy || current?.trashed || !space}
    onclick={save}
  >
    {busy ? "保存中…" : "保存页面"}
  </button>
</div>
{#if error}<p class="error" role="alert">{error}</p>{/if}{#if notice}<p
    role="status"
    class="success"
  >
    {notice}
  </p>{/if}
{#if conflict}<div class="error">
    <strong>服务器已有修订 {conflict.revision}。本地内容已保留。</strong>
    <button onclick={acceptServer}>载入服务器版本</button>
    <details>
      <summary>查看服务器内容</summary>
      <pre>{conflict.body}</pre>
    </details>
  </div>{/if}
<div class="inline-form">
  <label class="grow">
    页面路径<input
      disabled={busy}
      bind:value={path}
      placeholder="guide/getting-started"
      required
    />
  </label>{#if current}<button
      disabled={busy || path === current.path}
      onclick={rename}
    >
      更新路径
    </button>{:else}<label>
      格式<select disabled={busy} bind:value={format}>
        <option value="markdown">Markdown</option><option value="html">
          HTML
        </option><option value="text">纯文本</option>
      </select>
    </label>{/if}
</div>
<div inert={busy}>
  {#key `${current?.page_id || "new"}:${format}:${generation}`}<ContentEditor
      value={body}
      {format}
      onchange={(v) => (body = v)}
    />{/key}
</div>
{#if current}<div class="page-toolbar">
    <code>{current.page_id}</code>
    <div class="spacer"></div>
    <button
      disabled={busy}
      onclick={() =>
        run(async () => {
          history = await service.revisions(current!.page_id);
        })}
    >
      修订历史
    </button><button class="danger" disabled={busy} onclick={lifecycle}>
      {current.trashed ? "恢复页面" : "移入回收站"}
    </button>
  </div>{/if}
{#if history}<section class="panel">
    <h3>修订历史</h3>
    {#each history as revision (revision.revision)}<details>
        <summary>修订 {revision.revision} · {revision.format}</summary>
        <pre>{revision.body}</pre>
        <button
          disabled={busy || dirty}
          onclick={() => {
            if (window.confirm(`恢复修订 ${revision.revision}？`))
              void run(async () => {
                const restored = await service.restore(
                  current!.page_id,
                  revision.revision,
                  current!.revision,
                );
                current = restored;
                body = restored.body;
                format = restored.format as ContentFormat;
                generation++;
                history = null;
                notice = "已恢复为新修订";
              });
          }}
        >
          恢复此修订
        </button>
      </details>{/each}
  </section>{/if}
