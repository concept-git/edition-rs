export interface paths {
    "/api/content/pages/{path}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["read_page"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/content/search": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["search_content"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/api/content/site": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["read_site"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/auth/session": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["open_session"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/tenants/{tenant}/sites": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["create_site"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/tenants/{tenant}/sites/{site}/domains": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["add_domain"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/tenants/{tenant}/sites/{site}/domains/{domain}/primary": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["promote_domain"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/tenants/{tenant}/sites/{site}/mounts": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["mount_space"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/tenants/{tenant}/sites/{site}/mounts/{mount}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post?: never;
        delete: operations["remove_mount"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
}
export type webhooks = Record<string, never>;
export interface components {
    schemas: {
        AddDomainBody: {
            hostname: string;
        };
        CreateSiteBody: {
            slug: string;
        };
        DomainBody: {
            /** Format: uuid */
            domain_id: string;
            hostname: string;
            primary: boolean;
            /** Format: uuid */
            site_id: string;
        };
        DomainProblem: {
            code: string;
            detail: string;
            /** Format: int32 */
            status: number;
            title: string;
            type: string;
        };
        ListedPageBody: {
            format: string;
            path: string;
            /** Format: int64 */
            revision: number;
        };
        MountBody: {
            /** Format: uuid */
            space_id: string;
        };
        MountResponse: {
            /** Format: uuid */
            mount_id: string;
            /** Format: uuid */
            site_id: string;
            slug: string;
            /** Format: uuid */
            space_id: string;
            /** Format: uuid */
            tenant_id: string;
        };
        Problem: {
            code: string;
            detail: string;
            /** Format: int32 */
            status: number;
            title: string;
            type: string;
        };
        ReaderPageBody: {
            body: string;
            format: string;
            path: string;
            /** Format: int64 */
            revision: number;
        };
        ReaderSiteBody: {
            hostname: string;
            pages: components["schemas"]["ListedPageBody"][];
            /** Format: uuid */
            site_id: string;
            slug: string;
            /** Format: uuid */
            tenant_id: string;
            visibility: string;
        };
        SearchHitBody: {
            body: string;
            path: string;
            /** Format: int64 */
            revision: number;
        };
        SearchResponse: {
            hits: components["schemas"]["SearchHitBody"][];
            /** Format: uuid */
            release_id?: string | null;
        };
        SessionBody: {
            email: string;
            password: string;
        };
        SessionResponse: {
            token: string;
            token_type: string;
        };
        SiteBody: {
            hostname: string;
            /** Format: uuid */
            site_id: string;
            slug: string;
            /** Format: uuid */
            tenant_id: string;
            visibility: string;
        };
    };
    responses: never;
    parameters: never;
    requestBodies: never;
    headers: never;
    pathItems: never;
}
export type $defs = Record<string, never>;
export interface operations {
    read_page: {
        parameters: {
            query?: never;
            header: {
                /** @description Platform hostname of the private site */
                Host: string;
                /** @description Bearer session of a member granted this site */
                Authorization: string;
            };
            path: {
                /** @description Page path owned by the mounted space */
                path: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Page from the current release */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ReaderPageBody"];
                };
            };
            /** @description Published page now lives at the Location path */
            301: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Missing bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Caller has no site grant */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Page is not in the current release, or the host is not a site */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Object storage is unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
        };
    };
    search_content: {
        parameters: {
            query: {
                /** @description Text to find in the current release */
                q: string;
            };
            header: {
                /** @description Platform hostname of the private site */
                Host: string;
                /** @description Bearer session of a member granted this site */
                Authorization: string;
            };
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Pages in the current release whose text matches */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SearchResponse"];
                };
            };
            /** @description Rejected query */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Missing bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Caller has no site grant */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Host is not a site */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Search or object storage is unavailable */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
        };
    };
    read_site: {
        parameters: {
            query?: never;
            header: {
                /** @description Platform hostname of the private site */
                Host: string;
                /** @description Bearer session of a member granted this site */
                Authorization: string;
            };
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Site and the pages in its current release */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ReaderSiteBody"];
                };
            };
            /** @description Missing bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Caller has no site grant */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Host is not a site */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
        };
    };
    open_session: {
        parameters: {
            query?: never;
            header: {
                /** @description Platform hostname of the private site */
                Host: string;
            };
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["SessionBody"];
            };
        };
        responses: {
            /** @description Reader session */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SessionResponse"];
                };
            };
            /** @description Rejected input */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Email or password is wrong */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Caller has no site grant, or the tenant is frozen */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Host is not a site */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
        };
    };
    create_site: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a tenant member */
                Authorization: string;
                /** @description Same key and same slug returns the first site */
                "Idempotency-Key": string;
            };
            path: {
                /** @description Tenant id */
                tenant: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CreateSiteBody"];
            };
        };
        responses: {
            /** @description Private site with a platform hostname */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SiteBody"];
                };
            };
            /** @description Rejected input */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Missing bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Caller cannot create a site, or the tenant is frozen */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Slug is taken, or the key was reused */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
        };
    };
    add_domain: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted this site */
                Authorization: string;
                /** @description Same key and same hostname returns the first domain */
                "Idempotency-Key": string;
            };
            path: {
                /** @description Tenant id */
                tenant: string;
                /** @description Site id */
                site: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["AddDomainBody"];
            };
        };
        responses: {
            /** @description Custom domain that is not the primary hostname */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DomainBody"];
                };
            };
            /** @description Rejected input */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["DomainProblem"];
                };
            };
            /** @description Missing bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["DomainProblem"];
                };
            };
            /** @description Caller cannot manage this site */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["DomainProblem"];
                };
            };
            /** @description Site was not found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["DomainProblem"];
                };
            };
            /** @description Hostname is taken, or the key was reused */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["DomainProblem"];
                };
            };
        };
    };
    promote_domain: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted this site */
                Authorization: string;
                /** @description Same key returns the first promotion */
                "Idempotency-Key": string;
            };
            path: {
                /** @description Tenant id */
                tenant: string;
                /** @description Site id */
                site: string;
                /** @description Domain id */
                domain: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description The domain is the primary hostname */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DomainBody"];
                };
            };
            /** @description Missing bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["DomainProblem"];
                };
            };
            /** @description Caller cannot manage this site */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["DomainProblem"];
                };
            };
            /** @description Site or domain was not found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["DomainProblem"];
                };
            };
            /** @description DNS or the certificate has not passed, or the key was reused */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["DomainProblem"];
                };
            };
            /** @description The DNS or certificate check did not answer */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["DomainProblem"];
                };
            };
        };
    };
    mount_space: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted the site and the space */
                Authorization: string;
                /** @description Same key and same space returns the first mount */
                "Idempotency-Key": string;
            };
            path: {
                /** @description Tenant id */
                tenant: string;
                /** @description Site id */
                site: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["MountBody"];
            };
        };
        responses: {
            /** @description The space is mounted on this site */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MountResponse"];
                };
            };
            /** @description Rejected input */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Missing bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Caller cannot mount this space */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Site or space was not found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description This space is already mounted, page paths are prefixes, or the key was reused */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
        };
    };
    remove_mount: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted the site and the space */
                Authorization: string;
                /** @description Same key returns the first removal */
                "Idempotency-Key": string;
            };
            path: {
                /** @description Tenant id */
                tenant: string;
                /** @description Site id */
                site: string;
                /** @description Mount id */
                mount: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description That mount is gone. Mounts of the same space on other sites stay. */
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description Rejected input */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Missing bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Caller cannot remove this mount */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Site or mount was not found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description The key was reused for a different request */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
        };
    };
}
