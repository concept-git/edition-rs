<script lang="ts">
  import {
    BookOpen,
    Layers,
    Globe,
    Users,
    ShieldCheck,
    ScrollText,
    FolderTree,
    LogOut,
    Sun,
    Moon,
    RefreshCw,
  } from "@lucide/svelte";
  import { ApiClient } from "$lib/api/client";
  import type { components } from "$lib/api/generated/identity";
  import Login from "../features/session/Login.svelte";
  import Workspace from "../features/authoring/presentation/Workspace.svelte";
  import Management from "../features/management/Management.svelte";
  import { collectResources, type Resources } from "$lib/api/resources";
  let session = $state<components["schemas"]["SessionBody"] | null>(null);
  let expired = $state(false);
  let section = $state("content");
  let space = $state("");
  let dark = $state(false);
  let error = $state("");
  let busy = $state(false);
  let resources = $state<Resources>({});
  const api = new ApiClient(
    () => session?.token,
    () => {
      expired = true;
    },
    fetch,
    "/backend",
    (value) => (resources = collectResources(resources, value)),
  );
  const navigation = [
    {
      id: "content",
      label: "内容工作台",
      icon: BookOpen,
      group: "创作与发布",
    },
    {
      id: "organization",
      label: "分组与标签",
      icon: FolderTree,
      group: "创作与发布",
    },
    {
      id: "releases",
      label: "发布与交付",
      icon: Layers,
      group: "创作与发布",
    },
    {
      id: "sites",
      label: "站点管理",
      icon: Globe,
      group: "创作与发布",
    },
    {
      id: "members",
      label: "成员与令牌",
      icon: Users,
      group: "工作空间",
    },
    {
      id: "access",
      label: "访问权限",
      icon: ShieldCheck,
      group: "工作空间",
    },
    {
      id: "audit",
      label: "操作审计",
      icon: ScrollText,
      group: "工作空间",
    },
  ];
  let active = $derived(navigation.find((x) => x.id === section)!);
  function navigate(id: string) {
    section = id;
  }
  async function logout() {
    if (!window.confirm("确认已保存修改并退出登录？")) return;
    busy = true;
    error = "";
    try {
      await api.request("/auth/logout", { method: "POST" });
      session = null;
      space = "";
      resources = {};
      expired = false;
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      busy = false;
    }
  }
  async function refresh() {
    busy = true;
    error = "";
    try {
      session = await api.request<components["schemas"]["SessionBody"]>(
        "/auth/refresh",
        { method: "POST" },
      );
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      busy = false;
    }
  }
</script>

<svelte:head>
  <title>{session ? active.label + " · " : ""}Edition Console</title><meta
    name="description"
    content="Edition 文档内容管理控制台"
  />
</svelte:head>
<div class:dark>
  {#if !session}<Login
      {api}
      onlogin={(value) => {
        session = value;
        expired = false;
      }}
    />{:else}
    {#if expired}<div class="reauth" role="alert">
        <p>会话已失效。重新登录后继续，当前编辑内容仍保留。</p>
        <Login
          api={new ApiClient(() => undefined)}
          onlogin={(value) => {
            if (
              value.tenant_id !== session?.tenant_id ||
              value.user_id !== session?.user_id
            ) {
              error = "请使用原账号重新登录，以保护当前草稿。";
              return;
            }
            session = value;
            expired = false;
          }}
        />{#if error}<p class="error">{error}</p>{/if}
      </div>{/if}
    <a class="skip-link" href="#main">跳至主要内容</a>
    <div class="console-shell">
      <header class="workspace-bar">
        <div class="brand">
          <span class="brand-mark">E</span><strong>Edition</strong>
        </div>
        <div class="spacer"></div>
        <button aria-label="切换明暗主题" onclick={() => (dark = !dark)}>
          {#if dark}<Sun size={16} />{:else}<Moon size={16} />{/if}
        </button><button
          aria-label="刷新会话"
          title="刷新会话"
          disabled={busy}
          onclick={refresh}
        >
          <RefreshCw size={16} />
        </button><span class="user-email">{session.email}</span><button
          aria-label="退出登录"
          disabled={busy}
          onclick={logout}
        >
          <LogOut size={16} />
        </button>
      </header>
      <aside class="app-rail" aria-label="快捷导航">
        {#each navigation as item (item.id)}<button
            class:active={section === item.id}
            title={item.label}
            aria-label={item.label}
            onclick={() => navigate(item.id)}
          >
            <item.icon size={18} />
          </button>{/each}
        <div class="spacer"></div>
        <ShieldCheck size={18} />
      </aside>
      <aside class="workspace-sidebar" aria-label="工作空间导航">
        <div class="workspace-identity">
          <div class="workspace-avatar">E</div>
          <div>
            <strong>知识工作空间</strong>
          </div>
        </div>
        <nav aria-label="主导航">
          {#each ["创作与发布", "工作空间"] as group (group)}<div
              class="nav-separator"
              aria-hidden="true"
            ></div>
            {#each navigation.filter((x) => x.group === group) as item (item.id)}<button
                class:active={section === item.id}
                aria-current={section === item.id ? "page" : undefined}
                onclick={() => navigate(item.id)}
              >
                <item.icon size={16} />{item.label}
              </button>{/each}{/each}
        </nav>
        <div class="sidebar-footer">
          <details>
            <summary>帐号信息</summary>
            <p>租户 ID</p>
            <code>{session.tenant_id}</code>
            <p>用户 ID</p>
            <code>{session.user_id}</code>
          </details>
        </div>
      </aside>
      <main id="main" tabindex="-1">
        <header class="page-header">
          <div>
            <h1>{active.label}</h1>
          </div>
        </header>
        {#if section === "sites"}<p>
            <a href="/reader" target="_blank" rel="noreferrer">
              打开站点阅读预览
            </a>
          </p>{/if}
        {#if error}<p class="error" role="alert">{error}</p>{/if}
        <details class="panel resource-context">
          <summary>本次会话资源 ID</summary>
          <p class="muted">已创建或访问的资源，可用于下方表单定位。</p>
          {#each Object.entries(resources) as [kind, ids] (kind)}
            <p><strong>{kind}</strong></p>
            {#each ids as id (id)}<code
                style="display:block;overflow-wrap:anywhere"
              >
                {id}
              </code>{/each}
          {/each}
        </details>
        <div hidden={section !== "content"}>
          <Workspace
            {api}
            tenant={session.tenant_id}
            {space}
            onspace={(id) => (space = id)}
          />
        </div>
        {#if section !== "content"}{#key section}<Management
              {api}
              tenant={session.tenant_id}
              {space}
              group={section}
              {resources}
            />{/key}{/if}
      </main>
    </div>{/if}
</div>
