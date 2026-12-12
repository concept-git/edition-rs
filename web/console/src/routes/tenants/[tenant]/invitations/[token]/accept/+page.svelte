<script lang="ts">
  import { page } from "$app/state";
  import { ApiClient, segment } from "$lib/api/client";
  let password = $state("");
  let busy = $state(false);
  let error = $state("");
  let accepted = $state(false);
  const api = new ApiClient(() => undefined);
  async function accept() {
    busy = true;
    error = "";
    try {
      await api.request(
        `/tenants/${segment(page.params.tenant!)}/invitations/${segment(page.params.token!)}/accept`,
        { method: "POST", body: { password } },
      );
      password = "";
      accepted = true;
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      busy = false;
    }
  }
</script>

<svelte:head>
  <title>接受团队邀请 · Edition</title><meta
    name="referrer"
    content="no-referrer"
  />
</svelte:head>
<main class="login-screen">
  <section class="login-card">
    <h1>接受团队邀请</h1>
    <p>租户 ID：<code>{page.params.tenant}</code></p>
    {#if accepted}<p role="status" class="success">
        邀请已接受，可以使用邮箱和密码登录。
      </p>
      <a href="/">返回登录</a>
    {:else}<form
        onsubmit={(event) => {
          event.preventDefault();
          void accept();
        }}
      >
        <label>
          设置密码<input
            required
            type="password"
            autocomplete="new-password"
            bind:value={password}
          />
        </label>
        {#if error}<p role="alert" class="error">{error}</p>{/if}
        <button class="primary" disabled={busy}>
          {busy ? "处理中…" : "接受邀请"}
        </button>
      </form>{/if}
  </section>
</main>
