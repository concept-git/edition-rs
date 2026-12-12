import { test, expect } from "@playwright/test";
import AxeBuilder from "@axe-core/playwright";
const tenant = "11111111-1111-4111-8111-111111111111";
const space = "22222222-2222-4222-8222-222222222222";
const pageId = "33333333-3333-4333-8333-333333333333";
const record = {
  tenant_id: tenant,
  space_id: space,
  page_id: pageId,
  path: "guide/start",
  format: "markdown",
  revision: 1,
  body: "# Welcome",
  content_hash: "hash",
  trashed: false,
};
test("editing, conflict preservation, server reload, themes and mobile", async ({
  page,
}) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  let saved: any;
  let conflict = true;
  await page.route("**/backend/**", async (route) => {
    const path = new URL(route.request().url()).pathname.replace(
      "/backend",
      "",
    );
    const method = route.request().method();
    const reply = (body: unknown, status = 200) =>
      route.fulfill({ status, json: body });
    if (path === "/auth/login")
      return reply({
        token: "session",
        token_type: "Bearer",
        tenant_id: tenant,
        user_id: "user",
        email: "owner@example.com",
      });
    if (path.endsWith("/toc"))
      return reply({
        space_id: space,
        nodes: [{ page_id: pageId, children: [] }],
      });
    if (path.endsWith("/spaces/" + space))
      return reply({
        tenant_id: tenant,
        space_id: space,
        name: "产品文档",
        kind: "authored",
      });
    if (path.endsWith("/pages/" + pageId) && method === "GET")
      return reply(record);
    if (path.endsWith("/pages/" + pageId) && method === "PUT") {
      saved = route.request().postDataJSON();
      expect(route.request().headers()["idempotency-key"]).toBeTruthy();
      if (conflict)
        return reply(
          {
            code: "revision_conflict",
            detail: "版本冲突",
            page: { ...record, revision: 2, body: "# Server" },
          },
          409,
        );
      return reply({ ...record, ...saved, revision: 3 });
    }
    return reply({ detail: "Unexpected " + path }, 500);
  });
  await page.goto("/");
  await page.getByLabel("租户 ID").fill(tenant);
  await page.getByLabel("邮箱", { exact: true }).fill("owner@example.com");
  await page.getByLabel("密码", { exact: true }).fill("secret");
  await page.getByRole("button", { name: "登录工作空间", exact: true }).click();
  await expect(page.getByRole("heading", { name: "内容工作台" })).toBeVisible();
  await page.getByLabel("空间 ID", { exact: true }).fill(space);
  await page.getByRole("button", { name: "打开空间", exact: true }).click();
  await page.getByTitle(pageId).click();
  const source = page.getByRole("textbox", { name: "源码编辑器" });
  await source.click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.type(" local draft");
  await expect(source).toContainText("local draft");
  await page.getByRole("button", { name: "保存页面", exact: true }).click();
  await expect(
    page.getByText("服务器已有修订 2。本地内容已保留。"),
  ).toBeVisible();
  await expect(source).toContainText("local draft");
  expect(saved.revision).toBe(1);
  page.on("dialog", (dialog) => dialog.accept());
  await page
    .getByRole("button", { name: "载入服务器版本", exact: true })
    .click();
  await expect(source).toContainText("Server");
  await page.getByRole("button", { name: "可视化", exact: true }).click();
  const rich = page.getByRole("textbox", { name: "页面正文" });
  await rich.click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.type(" updated");
  conflict = false;
  await page.getByRole("button", { name: "保存页面", exact: true }).click();
  await expect(page.getByText("正文已保存", { exact: true })).toBeVisible();
  expect(saved.revision).toBe(2);
  expect(saved.body).toContain("updated");
  await page
    .getByRole("navigation", { name: "主导航", exact: true })
    .getByRole("button", { name: "成员与令牌", exact: true })
    .click();
  await page
    .getByRole("navigation", { name: "主导航", exact: true })
    .getByRole("button", { name: "内容工作台", exact: true })
    .click();
  await expect(page.getByRole("textbox", { name: "页面正文" })).toContainText(
    "updated",
  );
  await page.screenshot({
    path: "test-results/workspace-desktop.png",
    fullPage: true,
  });
  const accessibility = await new AxeBuilder({ page })
    .disableRules(["color-contrast"])
    .analyze();
  expect(accessibility.violations).toEqual([]);
  await page.getByRole("button", { name: "切换明暗主题" }).click();
  await page.screenshot({
    path: "test-results/workspace-dark.png",
    fullPage: true,
  });
  await page.setViewportSize({ width: 390, height: 844 });
  await page.screenshot({
    path: "test-results/workspace-mobile.png",
    fullPage: true,
  });
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= innerWidth,
    ),
  ).toBe(true);
  expect(errors).toEqual([]);
});

test("empty directory can receive its first page without crashing", async ({
  page,
}) => {
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));
  let nodes: unknown[] = [];
  await page.route("**/backend/**", async (route) => {
    const path = new URL(route.request().url()).pathname;
    if (path.endsWith("/auth/login"))
      return route.fulfill({
        json: {
          token: "session",
          tenant_id: tenant,
          user_id: "user",
          email: "owner@example.com",
        },
      });
    if (path.endsWith("/toc")) {
      if (route.request().method() === "PUT")
        nodes = route.request().postDataJSON().nodes;
      return route.fulfill({ json: { space_id: space, nodes } });
    }
    return route.fulfill({
      json: {
        tenant_id: tenant,
        space_id: space,
        name: "空目录空间",
        kind: "authored",
      },
    });
  });
  await page.goto("/");
  await page.getByLabel("租户 ID").fill(tenant);
  await page.getByLabel("邮箱", { exact: true }).fill("owner@example.com");
  await page.getByLabel("密码", { exact: true }).fill("secret");
  await page.getByRole("button", { name: "登录工作空间", exact: true }).click();
  await page.getByLabel("空间 ID", { exact: true }).fill(space);
  await page.getByRole("button", { name: "打开空间", exact: true }).click();
  await page.getByRole("button", { name: "编辑", exact: true }).click();
  await page
    .getByRole("textbox", { name: "源码编辑器" })
    .fill(JSON.stringify({ nodes: [{ page_id: pageId, children: [] }] }));
  await page.getByRole("button", { name: "保存目录", exact: true }).click();
  await expect(page.getByTitle(pageId)).toBeVisible();
  expect(errors).toEqual([]);
});

test("reader authenticates, renders sanitized content, searches and signs out", async ({
  page,
}) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.route("**/site-backend/**", async (route) => {
    const path = new URL(route.request().url()).pathname;
    if (path.endsWith("/auth/session"))
      return route.fulfill({
        json: { token: "reader-session", token_type: "Bearer" },
      });
    expect(route.request().headers().authorization).toBe(
      "Bearer reader-session",
    );
    if (path.endsWith("/auth/logout")) return route.fulfill({ status: 204 });
    if (path.endsWith("/site"))
      return route.fulfill({
        json: {
          site_id: "site",
          tenant_id: tenant,
          slug: "docs",
          hostname: "docs.edition.test",
          visibility: "private",
          pages: [{ path: "guide/start", format: "html", revision: 3 }],
        },
      });
    if (path.includes("/search")) return route.fulfill({ json: { hits: [] } });
    return route.fulfill({
      json: {
        path: "guide/start",
        format: "html",
        revision: 3,
        body: '<h1>Published guide</h1><img src="x" onerror="window.injected=true"><script>window.injected=true</script>',
      },
    });
  });
  await page.goto("/reader");
  await page.getByLabel("站点域名").fill("docs.edition.test");
  await page.getByLabel("邮箱", { exact: true }).fill("reader@example.test");
  await page.getByLabel("密码", { exact: true }).fill("secret");
  await page.getByRole("button", { name: "登录站点", exact: true }).click();
  await page
    .getByRole("navigation", { name: "已发布页面" })
    .getByRole("button", { name: "guide/start", exact: true })
    .click();
  await expect(
    page.getByRole("heading", { name: "Published guide" }),
  ).toBeVisible();
  expect(await page.locator("article script, article [onerror]").count()).toBe(
    0,
  );
  await page.getByLabel("搜索已发布文档").fill("missing");
  await page.getByRole("button", { name: "搜索", exact: true }).click();
  await expect(page.getByText("找到 0 条结果")).toBeVisible();
  await page.setViewportSize({ width: 390, height: 844 });
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= innerWidth,
    ),
  ).toBe(true);
  await page.getByRole("button", { name: "退出站点", exact: true }).click();
  await expect(
    page.getByRole("heading", { name: "登录私有站点" }),
  ).toBeVisible();
  expect(errors).toEqual([]);
});

test("invitation mail URL accepts once and reports an already accepted invitation", async ({
  page,
}) => {
  let calls = 0;
  await page.route("**/backend/**/accept", async (route) => {
    calls++;
    expect(route.request().postDataJSON()).toEqual({
      password: "invitee-secret",
    });
    return route.fulfill(
      calls === 1
        ? {
            json: {
              user_id: "invitee",
              team_id: "team",
              email: "invitee@example.test",
              role: "member",
            },
          }
        : { status: 409, json: { detail: "invitation already accepted" } },
    );
  });
  await page.goto(`/tenants/${tenant}/invitations/test-invitation/accept`);
  await page.getByLabel("设置密码").fill("invitee-secret");
  await page.getByRole("button", { name: "接受邀请", exact: true }).click();
  await expect(page.getByRole("status")).toContainText("邀请已接受");
  await page.reload();
  await page.getByLabel("设置密码").fill("invitee-secret");
  await page.getByRole("button", { name: "接受邀请", exact: true }).click();
  await expect(page.getByRole("alert")).toContainText(
    "invitation already accepted",
  );
});

test("result preserves metadata and renders nested records without a JSON wall", async ({
  page,
}) => {
  await page.route("**/backend/**", async (route) => {
    if (new URL(route.request().url()).pathname.endsWith("/auth/login"))
      return route.fulfill({
        json: {
          token: "session",
          tenant_id: tenant,
          user_id: "owner",
          email: "owner@example.test",
        },
      });
    return route.fulfill({
      json: {
        status: "complete",
        events: [
          {
            event_id: "event-1",
            topic: "page.saved",
            occurred_at: "2026-11-27T01:00:00Z",
            fact: { space_id: space, note: "details ".repeat(100) },
          },
        ],
      },
    });
  });
  await page.goto("/");
  await page.getByLabel("租户 ID").fill(tenant);
  await page.getByLabel("邮箱", { exact: true }).fill("owner@example.test");
  await page.getByLabel("密码", { exact: true }).fill("secret");
  await page.getByRole("button", { name: "登录工作空间", exact: true }).click();
  await page
    .getByRole("navigation", { name: "主导航", exact: true })
    .getByRole("button", { name: "操作审计", exact: true })
    .click();
  await page
    .getByRole("navigation", { name: "管理操作", exact: true })
    .getByRole("button", { name: "创建审计导出", exact: true })
    .click();
  const form = page.getByRole("form", { name: "创建审计导出", exact: true });
  await form.getByRole("checkbox").check();
  await form.getByRole("button", { name: "创建审计导出", exact: true }).click();
  await expect(page.getByText("状态", { exact: true })).toBeVisible();
  await expect(page.getByText("已完成", { exact: true })).toBeVisible();
  await expect(
    page.getByRole("columnheader", { name: "操作事件", exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole("cell", { name: "保存页面", exact: true }),
  ).toBeVisible();
  await page.getByText("查看详情", { exact: true }).click();
  await expect(
    page
      .getByRole("region", { name: "结果表格" })
      .getByText(space, { exact: true }),
  ).toBeVisible();
  await page.setViewportSize({ width: 390, height: 844 });
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= innerWidth,
    ),
  ).toBe(true);
});
