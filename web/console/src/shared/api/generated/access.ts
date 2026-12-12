export interface paths {
    "/tenants/{tenant}/grants": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["grant_member"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/tenants/{tenant}/site-grants": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["grant_site"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/tenants/{tenant}/spaces/{space}/pages/{page}/restriction": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put: operations["restrict_page"];
        post?: never;
        delete: operations["clear_page_restriction"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
}
export type webhooks = Record<string, never>;
export interface components {
    schemas: {
        GrantBody: {
            /** Format: uuid */
            space_id: string;
            /** Format: uuid */
            user_id: string;
        };
        GrantResponse: {
            /** Format: uuid */
            grant_id: string;
            /** Format: uuid */
            space_id: string;
            /** Format: uuid */
            tenant_id: string;
            /** Format: uuid */
            user_id: string;
        };
        Problem: {
            code: string;
            detail: string;
            /** Format: int32 */
            status: number;
            title: string;
            type: string;
        };
        RestrictionBody: {
            user_ids: string[];
        };
        RestrictionResponse: {
            /** Format: uuid */
            page_id: string;
            /** Format: uuid */
            space_id: string;
            /** Format: uuid */
            tenant_id: string;
            user_ids: string[];
        };
        SiteGrantBody: {
            /** Format: uuid */
            site_id: string;
            /** Format: uuid */
            user_id: string;
        };
        SiteGrantResponse: {
            /** Format: uuid */
            grant_id: string;
            /** Format: uuid */
            site_id: string;
            /** Format: uuid */
            tenant_id: string;
            /** Format: uuid */
            user_id: string;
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
    grant_member: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member who already has the space */
                Authorization: string;
                /** @description Same key and same body returns the first grant */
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
                "application/json": components["schemas"]["GrantBody"];
            };
        };
        responses: {
            /** @description Member grant */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["GrantResponse"];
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
            /** @description Missing or revoked bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Caller cannot grant this space */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Member was not found in the tenant */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Key already used for a different body */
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
    grant_site: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member who already has the site */
                Authorization: string;
                /** @description Same key and same body returns the first grant */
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
                "application/json": components["schemas"]["SiteGrantBody"];
            };
        };
        responses: {
            /** @description Site grant */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SiteGrantResponse"];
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
            /** @description Missing or revoked bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Caller cannot grant this site */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Member was not found in the tenant */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Key already used for a different body */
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
    restrict_page: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted this space */
                Authorization: string;
                /** @description Same key and same members returns the first restriction */
                "Idempotency-Key": string;
            };
            path: {
                /** @description Tenant id */
                tenant: string;
                /** @description Space id */
                space: string;
                /** @description Page id */
                page: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["RestrictionBody"];
            };
        };
        responses: {
            /** @description Members who keep read access, still inside the space grant */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RestrictionResponse"];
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
            /** @description Missing or revoked bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Caller has no grant on this space, or the token lacks the identity scope */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description A named member was not found in the tenant */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Key already used for a different body */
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
    clear_page_restriction: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted this space */
                Authorization: string;
                /** @description Same key returns the first removal */
                "Idempotency-Key": string;
            };
            path: {
                /** @description Tenant id */
                tenant: string;
                /** @description Space id */
                space: string;
                /** @description Page id */
                page: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Space grant covers the page again */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RestrictionResponse"];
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
            /** @description Missing or revoked bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Caller has no grant on this space, or the token lacks the identity scope */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Key already used for a different body */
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
