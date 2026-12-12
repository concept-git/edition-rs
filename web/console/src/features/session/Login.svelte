<script lang="ts">
  import type { ApiClient } from "$lib/api/client";
  import type { components } from "$lib/api/generated/identity";
  let {
    api,
    onlogin,
  }: {
    api: ApiClient;
    onlogin: (s: components["schemas"]["SessionBody"]) => void;
  } = $props();
  let mode = $state<"login" | "register">("login");
  let tenant = $state("");
  let name = $state("");
  let email = $state("");
  let password = $state("");
  let busy = $state(false);
  let error = $state("");
  let attempt: { fingerprint: string; key: string } | undefined;
  async function submit() {
    busy = true;
    error = "";
    try {
      const body =
        mode === "login"
          ? { tenant_id: tenant, email, password }
          : { tenant_name: name, email, password };
      const fingerprint = JSON.stringify([mode, body]);
      if (attempt?.fingerprint !== fingerprint)
        attempt = { fingerprint, key: crypto.randomUUID() };
      const session = await api.request<components["schemas"]["SessionBody"]>(
        "/auth/" + mode,
        { method: "POST", body, key: attempt.key },
      );
      password = "";
      attempt = undefined;
      onlogin(session);
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      busy = false;
    }
  }
</script>

<div class="login-screen">
  <div class="login-brand">
    <div class="brand-mark">E</div>
    <span>Edition</span>
  </div>
  <section class="login-card">
    <h1>{mode === "login" ? "登录" : "创建租户"}</h1>
    <form
      onsubmit={(e) => {
        e.preventDefault();
        void submit();
      }}
    >
      {#if mode === "login"}<label>
          租户 ID<input
            required
            bind:value={tenant}
            autocomplete="organization"
            placeholder="输入租户 ID"
          />
        </label>{:else}<label>
          租户名称<input
            required
            bind:value={name}
            autocomplete="organization"
          />
        </label>{/if}<label>
        邮箱<input
          required
          type="email"
          bind:value={email}
          autocomplete="username"
          placeholder="you@company.com"
        />
      </label><label>
        密码<input
          required
          type="password"
          bind:value={password}
          autocomplete={mode === "login" ? "current-password" : "new-password"}
        />
      </label>{#if error}<p role="alert" class="error">{error}</p>{/if}<button
        class="primary"
        disabled={busy}
      >
        {busy ? "正在连接…" : mode === "login" ? "登录工作空间" : "创建并进入"}
      </button>
    </form>
    <button
      class="text-button"
      onclick={() => {
        mode = mode === "login" ? "register" : "login";
        error = "";
      }}
    >
      {mode === "login" ? "首次使用？创建租户" : "已有租户？返回登录"}
    </button>
  </section>
</div>
