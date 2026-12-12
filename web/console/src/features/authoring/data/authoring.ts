import type { components } from "$lib/api/generated/authoring";
import { ApiClient, segment } from "$lib/api/client";
export type Page = components["schemas"]["PageResponse"];
export type Space = components["schemas"]["SpaceBody"];
export type Revision = components["schemas"]["RevisionResponse"];
export type TocNode = components["schemas"]["TocEntryBody"];
export function authoring(api: ApiClient, tenant: string, space: string) {
  const root = `/tenants/${segment(tenant)}/spaces/${segment(space)}`;
  return {
    space: () => api.request<Space>(root),
    toc: () => api.request<components["schemas"]["TocResponse"]>(root + "/toc"),
    page: (id: string) => api.request<Page>(root + "/pages/" + segment(id)),
    create: (body: components["schemas"]["CreatePageBody"], key: string) =>
      api.request<Page>(root + "/pages", { method: "POST", body, key }),
    save: (
      id: string,
      body: components["schemas"]["SavePageBody"],
      key: string,
    ) =>
      api.request<Page>(root + "/pages/" + segment(id), {
        method: "PUT",
        body,
        key,
      }),
    revisions: (id: string) =>
      api.request<Revision[]>(root + "/pages/" + segment(id) + "/revisions"),
    restore: (id: string, source: number, revision: number) =>
      api.request<Page>(
        `${root}/pages/${segment(id)}/revisions/${source}/restore`,
        { method: "POST", body: { revision } },
      ),
    lifecycle: (id: string, action: "discard" | "restore") =>
      api.request<Page>(`${root}/pages/${segment(id)}/${action}`, {
        method: "POST",
      }),
    path: (id: string, path: string, revision: number) =>
      api.request<Page>(`${root}/pages/${segment(id)}/path`, {
        method: "PUT",
        body: { path, revision },
      }),
    putToc: (nodes: TocNode[]) =>
      api.request(root + "/toc", { method: "PUT", body: { nodes } }),
  };
}
