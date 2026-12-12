<script lang="ts">
  import type { ApiClient } from "$lib/api/client";
  import { segment } from "$lib/api/client";
  import {
    authoring,
    type Page,
    type Space,
    type TocNode,
  } from "../data/authoring";
  import PageEditor from "./PageEditor.svelte";
  import SourceEditor from "../../editor/SourceEditor.svelte";
  let {
    api,
    tenant,
    space,
    onspace,
  }: {
    api: ApiClient;
    tenant: string;
    space: string;
    onspace: (id: string) => void;
  } = $props();
  let spaceInput = $derived(space);
  let pageId = $state("");
  let current = $state.raw<Page | null>(null);
  let editing = $state(false);
  let selectedSpace = $state.raw<Space | null>(null);
  let error = $state("");
  let busy = $state(false);
  let name = $state("");
  let kind = $state("authored");
  let toc = $state.raw<TocNode[]>([]);
  let visited = $state<Page[]>([]);
  let tocText = $state("");
  let showToc = $state(false);
  let service = $derived(authoring(api, tenant, space));
  function flatten(
    nodes: TocNode[],
    depth = 0,
  ): { id: string; depth: number }[] {
    return nodes.flatMap((n) => [
      { id: n.page_id, depth },
      ...flatten(n.children || [], depth + 1),
    ]);
  }
  async function perform(action: () => Promise<void>) {
    busy = true;
    error = "";
    try {
      await action();
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      busy = false;
    }
  }
  async function openSpace() {
    if (editing && !window.confirm("打开空间前，请确认当前修改已保存。继续？"))
      return;
    await perform(async () => {
      const s = authoring(api, tenant, spaceInput);
      const info = await s.space();
      const tree = await s.toc();
      selectedSpace = info;
      toc = tree.nodes;
      onspace(info.space_id);
      editing = false;
      current = null;
      visited = [];
    });
  }
  async function openPage(id: string) {
    if (
      editing &&
      !window.confirm("打开其他页面前，请确认当前修改已保存。继续？")
    )
      return;
    await perform(async () => {
      current = await service.page(id);
      visited = [current, ...visited.filter((p) => p.page_id !== id)];
      editing = true;
    });
  }
  async function createSpace() {
    await perform(async () => {
      const info = await api.request<Space>(
        `/tenants/${segment(tenant)}/spaces`,
        { method: "POST", body: { name, kind } },
      );
      selectedSpace = info;
      spaceInput = info.space_id;
      onspace(info.space_id);
      toc = [];
      name = "";
      current = null;
      editing = false;
      visited = [];
    });
  }
</script>

<div class="inline-form panel">
  <label class="grow">
    空间 ID<input bind:value={spaceInput} />
  </label><button
    class="primary"
    disabled={busy || !spaceInput}
    onclick={openSpace}
  >
    打开空间
  </button>
  {#if selectedSpace}<button
      disabled={busy}
      onclick={() => {
        if (
          editing &&
          !window.confirm("新建空间前，请确认当前修改已保存。继续？")
        )
          return;
        selectedSpace = null;
        current = null;
        editing = false;
        showToc = false;
      }}
    >
      新建空间
    </button>{/if}
</div>
{#if error}<p class="error" role="alert">{error}</p>{/if}
{#if !selectedSpace}<section class="welcome">
    <h2>创建空间</h2>
    <form
      class="create-space"
      onsubmit={(e) => {
        e.preventDefault();
        void createSpace();
      }}
    >
      <label>
        空间名称<input
          required
          maxlength="120"
          bind:value={name}
          placeholder="例如：产品文档"
        />
      </label><label>
        空间类型<select bind:value={kind}>
          <option value="authored">在线编写</option><option value="synced">
            外部同步
          </option>
        </select>
      </label><button class="primary" disabled={busy}>创建空间</button>
    </form>
  </section>
{:else}
  <div class="workspace-columns">
    <aside class="document-nav" aria-label="空间页面目录">
      <h2>{selectedSpace.name}</h2>
      <button
        class="primary"
        onclick={() => {
          if (!editing || window.confirm("确认当前修改已保存后新建页面？")) {
            current = null;
            editing = true;
          }
        }}
      >
        ＋ 新建页面
      </button>
      <div class="inline-form">
        <label>
          页面 ID<input bind:value={pageId} />
        </label><button
          disabled={busy || !pageId}
          onclick={() => openPage(pageId)}
        >
          打开
        </button>
      </div>
      <div class="section-label">本次访问</div>
      {#each visited as item (item.page_id)}<button
          class="toc-item"
          disabled={busy}
          onclick={() => openPage(item.page_id)}
        >
          {item.path}
        </button>{/each}
      <div class="section-label">
        目录 <button
          onclick={() => {
            showToc = !showToc;
            tocText = JSON.stringify({ nodes: toc }, null, 2);
          }}
        >
          编辑
        </button>
      </div>
      {#each flatten(toc) as node (node.id)}<button
          class="toc-item"
          style:padding-left={`${12 + node.depth * 12}px`}
          onclick={() => openPage(node.id)}
          title={node.id}
        >
          ▤ {node.id.slice(0, 8)}…
        </button>{:else}<p class="muted">目录为空，点击编辑添加页面。</p>{/each}
    </aside>
    <section class="document-content">
      {#if showToc}<section class="panel">
          <h2>目录 JSON</h2>
          <SourceEditor
            value={tocText}
            format="json"
            onchange={(v) => (tocText = v)}
          /><button
            class="primary"
            disabled={busy}
            onclick={() =>
              perform(async () => {
                const parsed = JSON.parse(tocText);
                if (!Array.isArray(parsed.nodes))
                  throw Error("nodes 必须为数组");
                await service.putToc(parsed.nodes);
                toc = (await service.toc()).nodes;
                showToc = false;
              })}
          >
            保存目录
          </button>
        </section>{:else if editing}{#key current?.page_id || "new"}<PageEditor
            {api}
            {tenant}
            {space}
            page={current}
            oncreated={(p) => {
              current = p;
              visited = [
                p,
                ...visited.filter((item) => item.page_id !== p.page_id),
              ];
            }}
          />{/key}{:else}<div class="empty">
          <h2>选择页面</h2>
        </div>{/if}
    </section>
  </div>
{/if}
