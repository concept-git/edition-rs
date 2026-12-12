<script lang="ts">
  import { ApiClient, ApiError } from "$lib/api/client";
  import type { components } from "$lib/api/generated/delivery";
  import DOMPurify from "dompurify";
  import { marked } from "marked";
  type Site = components["schemas"]["ReaderSiteBody"];
  type Page = components["schemas"]["ReaderPageBody"];
  let hostname = $state("");
  let email = $state("");
  let password = $state("");
  let token = $state<string>();
  let site = $state.raw<Site | null>(null);
  let current = $state.raw<Page | null>(null);
  let query = $state("");
  let hits = $state.raw<components["schemas"]["SearchHitBody"][] | null>(null);
  let error = $state("");
  let busy = $state(false);
  let api: ApiClient;
  let rendered = $derived(
    current
      ? DOMPurify.sanitize(
          current.format === "markdown"
            ? marked.parse(current.body, { async: false })
            : current.body,
        )
      : "",
  );
  async function run(action: () => Promise<void>) {
    busy = true;
    error = "";
    try {
      await action();
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
      if (e instanceof ApiError && e.status === 401) {
        token = undefined;
        site = null;
        current = null;
      }
    } finally {
      busy = false;
    }
  }
  async function login() {
    await run(async () => {
      const host = hostname.trim().toLowerCase();
      if (!/^[a-z0-9]+(?:[.-][a-z0-9]+)*$/.test(host))
        throw Error("请输入有效站点域名。");
      api = new ApiClient(
        () => token,
        () => {},
        fetch,
        `/site-backend/${host}`,
      );
      const session = await api.request<
        components["schemas"]["SessionResponse"]
      >("/auth/session", { method: "POST", body: { email, password } });
      token = session.token;
      password = "";
      site = await api.request<Site>("/api/content/site");
      current = null;
      hits = null;
    });
  }
  async function open(path: string) {
    await run(async () => {
      current = await api.request<Page>(
        "/api/content/pages/" +
          path.split("/").map(encodeURIComponent).join("/"),
      );
    });
  }
  async function search() {
    await run(async () => {
      const result = await api.request<components["schemas"]["SearchResponse"]>(
        "/api/content/search?q=" + encodeURIComponent(query),
      );
      hits = result.hits;
    });
  }
</script>

<main class="reader-shell">
  <header class="page-header">
    <h1>站点阅读</h1>
    <a href="/">返回管理控制台</a>
  </header>
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  {#if !site}<section class="panel">
      <h2>登录私有站点</h2>
      <form
        aria-label="站点登录"
        onsubmit={(event) => {
          event.preventDefault();
          void login();
        }}
      >
        <label>
          站点域名<input
            required
            bind:value={hostname}
            placeholder="docs.edition.test"
          />
        </label>
        <label>
          邮箱<input
            required
            type="email"
            autocomplete="username"
            bind:value={email}
          />
        </label>
        <label>
          密码<input
            required
            type="password"
            autocomplete="current-password"
            bind:value={password}
          />
        </label>
        <button class="primary" disabled={busy}>
          {busy ? "正在连接…" : "登录站点"}
        </button>
      </form>
    </section>{:else}
    <section class="panel">
      <h2>{site.slug}</h2>
      <p class="muted">{site.hostname} · 已发布内容</p>
      <div class="inline-form">
        <button
          disabled={busy}
          onclick={() =>
            run(async () => {
              site = await api.request<Site>("/api/content/site");
              if (
                current &&
                site.pages.some((item) => item.path === current!.path)
              ) {
                current = await api.request<Page>(
                  "/api/content/pages/" +
                    current.path.split("/").map(encodeURIComponent).join("/"),
                );
              } else current = null;
              hits = null;
            })}
        >
          刷新已发布内容
        </button>
        <button
          disabled={busy}
          onclick={() =>
            run(async () => {
              await api.request("/auth/logout", { method: "POST" });
              token = undefined;
              site = null;
              current = null;
              hits = null;
            })}
        >
          退出站点
        </button>
      </div>
      <form
        class="inline-form"
        aria-label="站点搜索"
        onsubmit={(event) => {
          event.preventDefault();
          void search();
        }}
      >
        <label class="grow">
          搜索已发布文档<input required maxlength="200" bind:value={query} />
        </label>
        <button disabled={busy}>搜索</button>
      </form>
      {#if hits}<div role="status">
          <p>找到 {hits.length} 条结果</p>
          {#each hits as hit (hit.path)}<button
              disabled={busy}
              onclick={() => open(hit.path)}
            >
              {hit.path}
            </button>{/each}
        </div>{/if}
    </section>
    <div class="workspace-columns">
      <nav class="document-nav" aria-label="已发布页面">
        {#each site.pages as item (item.path)}<button
            class="toc-item"
            disabled={busy}
            onclick={() => open(item.path)}
          >
            {item.path}
          </button>{:else}<p>暂无已发布页面</p>{/each}
      </nav>
      <article class="panel">
        {#if current}<h2>{current.path}</h2>
          <p class="muted">修订 {current.revision}</p>
          {#if current.format === "text"}<pre>{current.body}</pre>{:else}<div
              class="reader-body"
            >
              {@html rendered}
            </div>{/if}
        {:else}<p>选择页面开始阅读</p>{/if}
      </article>
    </div>
  {/if}
</main>

<style>
  .reader-shell {
    max-width: 1100px;
    margin: 0 auto;
    padding: 24px;
  }
  .reader-body {
    overflow-wrap: anywhere;
    line-height: 1.8;
  }
  .reader-body :global(img) {
    max-width: 100%;
  }
  .reader-body :global(pre) {
    overflow: auto;
  }
</style>
