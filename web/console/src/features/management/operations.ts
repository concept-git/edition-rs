// Generated from backend OpenAPI and operation-labels.json. Do not edit.
export interface Operation { id:string; label:string; group:string; path:string; method:string; params:string[]; fields:{name:string;type:string;required:boolean;format:string}[]; hasBody:boolean; }
export const operations: Operation[] = [
  {
    "id": "identity.show_tenant",
    "label": "租户详情",
    "group": "members",
    "path": "/tenants/{tenant_id}",
    "method": "GET",
    "params": [
      "tenant_id"
    ],
    "fields": [],
    "hasBody": false
  },
  {
    "id": "identity.create_invitation",
    "label": "邀请成员",
    "group": "members",
    "path": "/tenants/{tenant}/invitations",
    "method": "POST",
    "params": [
      "tenant"
    ],
    "fields": [
      {
        "name": "email",
        "type": "string",
        "required": true,
        "format": "email"
      },
      {
        "name": "team_id",
        "type": "string",
        "required": true,
        "format": "uuid"
      }
    ],
    "hasBody": true
  },
  {
    "id": "identity.create_member",
    "label": "添加成员",
    "group": "members",
    "path": "/tenants/{tenant}/members",
    "method": "POST",
    "params": [
      "tenant"
    ],
    "fields": [
      {
        "name": "email",
        "type": "string",
        "required": true,
        "format": "email"
      },
      {
        "name": "password",
        "type": "string",
        "required": true,
        "format": "password"
      }
    ],
    "hasBody": true
  },
  {
    "id": "identity.create_team",
    "label": "创建团队",
    "group": "members",
    "path": "/tenants/{tenant}/teams",
    "method": "POST",
    "params": [
      "tenant"
    ],
    "fields": [
      {
        "name": "name",
        "type": "string",
        "required": true,
        "format": ""
      }
    ],
    "hasBody": true
  },
  {
    "id": "identity.delete_owner",
    "label": "移除所有者",
    "group": "members",
    "path": "/tenants/{tenant}/teams/owners/{user}",
    "method": "DELETE",
    "params": [
      "tenant",
      "user"
    ],
    "fields": [],
    "hasBody": false
  },
  {
    "id": "identity.transfer_ownership",
    "label": "移交所有权",
    "group": "members",
    "path": "/tenants/{tenant}/teams/ownership",
    "method": "POST",
    "params": [
      "tenant"
    ],
    "fields": [
      {
        "name": "user_id",
        "type": "string",
        "required": true,
        "format": "uuid"
      }
    ],
    "hasBody": true
  },
  {
    "id": "identity.list_members",
    "label": "团队成员",
    "group": "members",
    "path": "/tenants/{tenant}/teams/{team}/members",
    "method": "GET",
    "params": [
      "tenant",
      "team"
    ],
    "fields": [],
    "hasBody": false
  },
  {
    "id": "identity.join_team",
    "label": "加入团队",
    "group": "members",
    "path": "/tenants/{tenant}/teams/{team}/members",
    "method": "POST",
    "params": [
      "tenant",
      "team"
    ],
    "fields": [
      {
        "name": "user_id",
        "type": "string",
        "required": true,
        "format": "uuid"
      }
    ],
    "hasBody": true
  },
  {
    "id": "identity.list_api_tokens",
    "label": "空间 API 令牌列表",
    "group": "members",
    "path": "/tenants/{tenant}/tokens/api",
    "method": "GET",
    "params": [
      "tenant"
    ],
    "fields": [],
    "hasBody": false
  },
  {
    "id": "identity.issue_api_token",
    "label": "签发空间 API 令牌",
    "group": "members",
    "path": "/tenants/{tenant}/tokens/api",
    "method": "POST",
    "params": [
      "tenant"
    ],
    "fields": [
      {
        "name": "name",
        "type": "string",
        "required": true,
        "format": ""
      },
      {
        "name": "scopes",
        "type": "array",
        "required": true,
        "format": ""
      },
      {
        "name": "space_id",
        "type": "string",
        "required": true,
        "format": ""
      }
    ],
    "hasBody": true
  },
  {
    "id": "identity.revoke_api_token",
    "label": "撤销空间 API 令牌",
    "group": "members",
    "path": "/tenants/{tenant}/tokens/api/{token}/revoke",
    "method": "POST",
    "params": [
      "tenant",
      "token"
    ],
    "fields": [],
    "hasBody": false
  },
  {
    "id": "identity.list_tokens",
    "label": "机器令牌列表",
    "group": "members",
    "path": "/tenants/{tenant}/tokens/management",
    "method": "GET",
    "params": [
      "tenant"
    ],
    "fields": [],
    "hasBody": false
  },
  {
    "id": "identity.issue_token",
    "label": "签发机器令牌",
    "group": "members",
    "path": "/tenants/{tenant}/tokens/management",
    "method": "POST",
    "params": [
      "tenant"
    ],
    "fields": [
      {
        "name": "scopes",
        "type": "array",
        "required": true,
        "format": ""
      }
    ],
    "hasBody": true
  },
  {
    "id": "identity.revoke_token",
    "label": "撤销机器令牌",
    "group": "members",
    "path": "/tenants/{tenant}/tokens/management/{token}/revoke",
    "method": "POST",
    "params": [
      "tenant",
      "token"
    ],
    "fields": [],
    "hasBody": false
  },
  {
    "id": "authoring.modify_space",
    "label": "重命名空间",
    "group": "organization",
    "path": "/tenants/{tenant}/spaces/{space}",
    "method": "PATCH",
    "params": [
      "tenant",
      "space"
    ],
    "fields": [
      {
        "name": "name",
        "type": "string",
        "required": true,
        "format": ""
      }
    ],
    "hasBody": true
  },
  {
    "id": "authoring.create_collection_route",
    "label": "创建分组",
    "group": "organization",
    "path": "/tenants/{tenant}/spaces/{space}/collections",
    "method": "POST",
    "params": [
      "tenant",
      "space"
    ],
    "fields": [
      {
        "name": "name",
        "type": "string",
        "required": true,
        "format": ""
      },
      {
        "name": "parent_id",
        "type": "string",
        "required": false,
        "format": "uuid"
      }
    ],
    "hasBody": true
  },
  {
    "id": "authoring.read_collection_route",
    "label": "查看分组",
    "group": "organization",
    "path": "/tenants/{tenant}/spaces/{space}/collections/{collection}",
    "method": "GET",
    "params": [
      "tenant",
      "space",
      "collection"
    ],
    "fields": [],
    "hasBody": false
  },
  {
    "id": "authoring.add_collection_page_route",
    "label": "添加分组页面",
    "group": "organization",
    "path": "/tenants/{tenant}/spaces/{space}/collections/{collection}/pages",
    "method": "POST",
    "params": [
      "tenant",
      "space",
      "collection"
    ],
    "fields": [
      {
        "name": "page_id",
        "type": "string",
        "required": true,
        "format": "uuid"
      }
    ],
    "hasBody": true
  },
  {
    "id": "authoring.list_page_tags",
    "label": "页面标签",
    "group": "organization",
    "path": "/tenants/{tenant}/spaces/{space}/pages/{page}/tags",
    "method": "GET",
    "params": [
      "tenant",
      "space",
      "page"
    ],
    "fields": [],
    "hasBody": false
  },
  {
    "id": "authoring.attach_tag_route",
    "label": "添加页面标签",
    "group": "organization",
    "path": "/tenants/{tenant}/spaces/{space}/pages/{page}/tags",
    "method": "POST",
    "params": [
      "tenant",
      "space",
      "page"
    ],
    "fields": [
      {
        "name": "tag_id",
        "type": "string",
        "required": true,
        "format": "uuid"
      }
    ],
    "hasBody": true
  },
  {
    "id": "authoring.detach_tag_route",
    "label": "移除页面标签",
    "group": "organization",
    "path": "/tenants/{tenant}/spaces/{space}/pages/{page}/tags/{tag}",
    "method": "DELETE",
    "params": [
      "tenant",
      "space",
      "page",
      "tag"
    ],
    "fields": [],
    "hasBody": false
  },
  {
    "id": "authoring.create_tag_route",
    "label": "创建标签",
    "group": "organization",
    "path": "/tenants/{tenant}/spaces/{space}/tags",
    "method": "POST",
    "params": [
      "tenant",
      "space"
    ],
    "fields": [
      {
        "name": "name",
        "type": "string",
        "required": true,
        "format": ""
      }
    ],
    "hasBody": true
  },
  {
    "id": "access.grant_member",
    "label": "授予空间访问权",
    "group": "access",
    "path": "/tenants/{tenant}/grants",
    "method": "POST",
    "params": [
      "tenant"
    ],
    "fields": [
      {
        "name": "space_id",
        "type": "string",
        "required": true,
        "format": "uuid"
      },
      {
        "name": "user_id",
        "type": "string",
        "required": true,
        "format": "uuid"
      }
    ],
    "hasBody": true
  },
  {
    "id": "access.grant_site",
    "label": "授予站点访问权",
    "group": "access",
    "path": "/tenants/{tenant}/site-grants",
    "method": "POST",
    "params": [
      "tenant"
    ],
    "fields": [
      {
        "name": "site_id",
        "type": "string",
        "required": true,
        "format": "uuid"
      },
      {
        "name": "user_id",
        "type": "string",
        "required": true,
        "format": "uuid"
      }
    ],
    "hasBody": true
  },
  {
    "id": "access.restrict_page",
    "label": "收窄页面访问范围",
    "group": "access",
    "path": "/tenants/{tenant}/spaces/{space}/pages/{page}/restriction",
    "method": "PUT",
    "params": [
      "tenant",
      "space",
      "page"
    ],
    "fields": [
      {
        "name": "user_ids",
        "type": "array",
        "required": true,
        "format": ""
      }
    ],
    "hasBody": true
  },
  {
    "id": "access.clear_page_restriction",
    "label": "恢复空间权限继承",
    "group": "access",
    "path": "/tenants/{tenant}/spaces/{space}/pages/{page}/restriction",
    "method": "DELETE",
    "params": [
      "tenant",
      "space",
      "page"
    ],
    "fields": [],
    "hasBody": false
  },
  {
    "id": "release.confirm_drift",
    "label": "确认内容漂移",
    "group": "releases",
    "path": "/tenants/{tenant}/spaces/{space}/drifts/{drift}/confirm",
    "method": "POST",
    "params": [
      "tenant",
      "space",
      "drift"
    ],
    "fields": [],
    "hasBody": true
  },
  {
    "id": "release.export_bundle",
    "label": "导出 Bundle",
    "group": "releases",
    "path": "/tenants/{tenant}/spaces/{space}/exports",
    "method": "POST",
    "params": [
      "tenant",
      "space"
    ],
    "fields": [],
    "hasBody": true
  },
  {
    "id": "release.read_export",
    "label": "读取导出结果",
    "group": "releases",
    "path": "/tenants/{tenant}/spaces/{space}/exports/{export}",
    "method": "GET",
    "params": [
      "tenant",
      "space",
      "export"
    ],
    "fields": [],
    "hasBody": false
  },
  {
    "id": "release.retry_export",
    "label": "重试导出",
    "group": "releases",
    "path": "/tenants/{tenant}/spaces/{space}/exports/{export}/retry",
    "method": "POST",
    "params": [
      "tenant",
      "space",
      "export"
    ],
    "fields": [],
    "hasBody": false
  },
  {
    "id": "release.import_bundle",
    "label": "导入 Bundle",
    "group": "releases",
    "path": "/tenants/{tenant}/spaces/{space}/imports",
    "method": "POST",
    "params": [
      "tenant",
      "space"
    ],
    "fields": [
      {
        "name": "entries",
        "type": "array",
        "required": true,
        "format": ""
      }
    ],
    "hasBody": true
  },
  {
    "id": "release.read_import",
    "label": "读取导入结果",
    "group": "releases",
    "path": "/tenants/{tenant}/spaces/{space}/imports/{import}",
    "method": "GET",
    "params": [
      "tenant",
      "space",
      "import"
    ],
    "fields": [],
    "hasBody": false
  },
  {
    "id": "release.retry_import",
    "label": "重试导入",
    "group": "releases",
    "path": "/tenants/{tenant}/spaces/{space}/imports/{import}/retry",
    "method": "POST",
    "params": [
      "tenant",
      "space",
      "import"
    ],
    "fields": [],
    "hasBody": false
  },
  {
    "id": "release.list_releases",
    "label": "版本列表",
    "group": "releases",
    "path": "/tenants/{tenant}/spaces/{space}/releases",
    "method": "GET",
    "params": [
      "tenant",
      "space"
    ],
    "fields": [],
    "hasBody": false
  },
  {
    "id": "release.build_release",
    "label": "构建版本",
    "group": "releases",
    "path": "/tenants/{tenant}/spaces/{space}/releases",
    "method": "POST",
    "params": [
      "tenant",
      "space"
    ],
    "fields": [],
    "hasBody": true
  },
  {
    "id": "release.read_release",
    "label": "查看版本",
    "group": "releases",
    "path": "/tenants/{tenant}/spaces/{space}/releases/{release}",
    "method": "GET",
    "params": [
      "tenant",
      "space",
      "release"
    ],
    "fields": [],
    "hasBody": false
  },
  {
    "id": "release.discard_release",
    "label": "废弃版本",
    "group": "releases",
    "path": "/tenants/{tenant}/spaces/{space}/releases/{release}/discard",
    "method": "POST",
    "params": [
      "tenant",
      "space",
      "release"
    ],
    "fields": [],
    "hasBody": false
  },
  {
    "id": "release.promote_release",
    "label": "设为主版本",
    "group": "releases",
    "path": "/tenants/{tenant}/spaces/{space}/releases/{release}/promote",
    "method": "POST",
    "params": [
      "tenant",
      "space",
      "release"
    ],
    "fields": [],
    "hasBody": false
  },
  {
    "id": "release.rollback_release",
    "label": "回滚到此版本",
    "group": "releases",
    "path": "/tenants/{tenant}/spaces/{space}/releases/{release}/rollback",
    "method": "POST",
    "params": [
      "tenant",
      "space",
      "release"
    ],
    "fields": [],
    "hasBody": false
  },
  {
    "id": "delivery.create_site",
    "label": "创建站点",
    "group": "sites",
    "path": "/tenants/{tenant}/sites",
    "method": "POST",
    "params": [
      "tenant"
    ],
    "fields": [
      {
        "name": "slug",
        "type": "string",
        "required": true,
        "format": ""
      }
    ],
    "hasBody": true
  },
  {
    "id": "delivery.add_domain",
    "label": "添加域名",
    "group": "sites",
    "path": "/tenants/{tenant}/sites/{site}/domains",
    "method": "POST",
    "params": [
      "tenant",
      "site"
    ],
    "fields": [
      {
        "name": "hostname",
        "type": "string",
        "required": true,
        "format": ""
      }
    ],
    "hasBody": true
  },
  {
    "id": "delivery.promote_domain",
    "label": "设为主域名",
    "group": "sites",
    "path": "/tenants/{tenant}/sites/{site}/domains/{domain}/primary",
    "method": "POST",
    "params": [
      "tenant",
      "site",
      "domain"
    ],
    "fields": [],
    "hasBody": false
  },
  {
    "id": "delivery.mount_space",
    "label": "挂载空间",
    "group": "sites",
    "path": "/tenants/{tenant}/sites/{site}/mounts",
    "method": "POST",
    "params": [
      "tenant",
      "site"
    ],
    "fields": [
      {
        "name": "space_id",
        "type": "string",
        "required": true,
        "format": "uuid"
      }
    ],
    "hasBody": true
  },
  {
    "id": "delivery.remove_mount",
    "label": "移除挂载",
    "group": "sites",
    "path": "/tenants/{tenant}/sites/{site}/mounts/{mount}",
    "method": "DELETE",
    "params": [
      "tenant",
      "site",
      "mount"
    ],
    "fields": [],
    "hasBody": false
  },
  {
    "id": "audit.list_audit",
    "label": "审计记录",
    "group": "audit",
    "path": "/tenants/{tenant}/audit",
    "method": "GET",
    "params": [
      "tenant"
    ],
    "fields": [],
    "hasBody": false
  },
  {
    "id": "audit.open_export",
    "label": "创建审计导出",
    "group": "audit",
    "path": "/tenants/{tenant}/audit/exports",
    "method": "POST",
    "params": [
      "tenant"
    ],
    "fields": [],
    "hasBody": true
  },
  {
    "id": "audit.read_export",
    "label": "读取导出结果",
    "group": "audit",
    "path": "/tenants/{tenant}/audit/exports/{export}",
    "method": "GET",
    "params": [
      "tenant",
      "export"
    ],
    "fields": [],
    "hasBody": false
  },
  {
    "id": "audit.seal_export",
    "label": "完成审计导出",
    "group": "audit",
    "path": "/tenants/{tenant}/audit/exports/{export}",
    "method": "POST",
    "params": [
      "tenant",
      "export"
    ],
    "fields": [],
    "hasBody": true
  }
];
