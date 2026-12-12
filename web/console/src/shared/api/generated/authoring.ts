export interface paths {
    "/tenants/{tenant}/spaces": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["create_space"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/tenants/{tenant}/spaces/{space}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["read_space"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch: operations["modify_space"];
        trace?: never;
    };
    "/tenants/{tenant}/spaces/{space}/collections": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["create_collection_route"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/tenants/{tenant}/spaces/{space}/collections/{collection}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["read_collection_route"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/tenants/{tenant}/spaces/{space}/collections/{collection}/pages": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["add_collection_page_route"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/tenants/{tenant}/spaces/{space}/pages": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["create_page"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/tenants/{tenant}/spaces/{space}/pages/{page}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["read_page"];
        put: operations["save_page"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/tenants/{tenant}/spaces/{space}/pages/{page}/discard": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["discard_page"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/tenants/{tenant}/spaces/{space}/pages/{page}/path": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put: operations["change_path_route"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/tenants/{tenant}/spaces/{space}/pages/{page}/restore": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["restore_page"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/tenants/{tenant}/spaces/{space}/pages/{page}/revisions": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["list_revisions"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/tenants/{tenant}/spaces/{space}/pages/{page}/revisions/{revision}/restore": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["restore_revision"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/tenants/{tenant}/spaces/{space}/pages/{page}/tags": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["list_page_tags"];
        put?: never;
        post: operations["attach_tag_route"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/tenants/{tenant}/spaces/{space}/pages/{page}/tags/{tag}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post?: never;
        delete: operations["detach_tag_route"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/tenants/{tenant}/spaces/{space}/tags": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["create_tag_route"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/tenants/{tenant}/spaces/{space}/toc": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["read_toc_route"];
        put: operations["replace_toc_route"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
}
export type webhooks = Record<string, never>;
export interface components {
    schemas: {
        AddCollectionPageBody: {
            /** Format: uuid */
            page_id: string;
        };
        AddedPageBody: {
            /** Format: uuid */
            collection_id: string;
            /** Format: uuid */
            node_id: string;
            /** Format: uuid */
            page_id: string;
        };
        AttachTagBody: {
            /** Format: uuid */
            tag_id: string;
        };
        ChangePathBody: {
            path: string;
            /** Format: int64 */
            revision: number;
        };
        CollectionBody: {
            /** Format: uuid */
            collection_id: string;
            /** Format: int32 */
            depth: number;
            name: string;
            pages: components["schemas"]["CollectionPageBody"][];
            /** Format: uuid */
            parent_id?: string | null;
            /** Format: uuid */
            space_id: string;
            /** Format: uuid */
            tenant_id: string;
        };
        CollectionPageBody: {
            /** Format: uuid */
            node_id: string;
            /** Format: uuid */
            page_id: string;
        };
        CreateCollectionBody: {
            name: string;
            /** Format: uuid */
            parent_id?: string | null;
        };
        CreatePageBody: {
            body: string;
            format: string;
            path: string;
        };
        CreateSpaceBody: {
            kind: string;
            name: string;
        };
        CreateTagBody: {
            name: string;
        };
        DetachedTagBody: {
            attached: boolean;
            /** Format: uuid */
            page_id: string;
            /** Format: uuid */
            tag_id: string;
        };
        ListedTagBody: {
            name: string;
            /** Format: uuid */
            tag_id: string;
        };
        ModifySpaceBody: {
            name: string;
        };
        PageProblem: {
            code: string;
            detail: string;
            page: components["schemas"]["PageResponse"];
            /** Format: int32 */
            status: number;
            title: string;
            type: string;
        };
        PageResponse: {
            body: string;
            content_hash: string;
            format: string;
            /** Format: uuid */
            page_id: string;
            path: string;
            /** Format: int64 */
            revision: number;
            /** Format: uuid */
            space_id: string;
            /** Format: uuid */
            tenant_id: string;
            trashed: boolean;
        };
        PageTagBody: {
            name: string;
            /** Format: uuid */
            page_id: string;
            /** Format: uuid */
            tag_id: string;
        };
        PageTagListBody: {
            /** Format: uuid */
            page_id: string;
            tags: components["schemas"]["ListedTagBody"][];
        };
        Problem: {
            code: string;
            detail: string;
            /** Format: int32 */
            status: number;
            title: string;
            type: string;
        };
        RestoreRevisionBody: {
            /** Format: int64 */
            revision: number;
        };
        RevisionResponse: {
            body: string;
            content_hash: string;
            format: string;
            /** Format: int64 */
            revision: number;
        };
        SavePageBody: {
            body: string;
            format: string;
            /** Format: int64 */
            revision: number;
        };
        SpaceBody: {
            kind: string;
            name: string;
            /** Format: uuid */
            space_id: string;
            /** Format: uuid */
            tenant_id: string;
        };
        TagBody: {
            name: string;
            /** Format: uuid */
            space_id: string;
            /** Format: uuid */
            tag_id: string;
            /** Format: uuid */
            tenant_id: string;
        };
        TocBody: {
            nodes: components["schemas"]["TocEntryBody"][];
        };
        TocEntryBody: {
            children?: components["schemas"]["TocEntryBody"][];
            /** Format: uuid */
            page_id: string;
        };
        TocResponse: {
            nodes: components["schemas"]["TocEntryBody"][];
            /** Format: uuid */
            space_id: string;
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
    create_space: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a tenant member */
                Authorization: string;
                /** @description Same key and same body returns the first space */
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
                "application/json": components["schemas"]["CreateSpaceBody"];
            };
        };
        responses: {
            /** @description Space the caller can read */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SpaceBody"];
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
            /** @description Caller cannot create a space here */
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
    read_space: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted this space */
                Authorization: string;
            };
            path: {
                /** @description Tenant id */
                tenant: string;
                /** @description Space id */
                space: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Space */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SpaceBody"];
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
            /** @description Caller has no grant, or is an operator */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Space was not found in this tenant */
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
    modify_space: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted this space */
                Authorization: string;
                /** @description Same key and same body returns the first rename */
                "Idempotency-Key": string;
            };
            path: {
                /** @description Tenant id */
                tenant: string;
                /** @description Space id */
                space: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ModifySpaceBody"];
            };
        };
        responses: {
            /** @description Renamed space */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SpaceBody"];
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
            /** @description Caller has no grant, or is an operator */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Space was not found in this tenant */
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
    create_collection_route: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted this space */
                Authorization: string;
                /** @description Same key and same body returns the first collection */
                "Idempotency-Key": string;
            };
            path: {
                /** @description Tenant id */
                tenant: string;
                /** @description Space id */
                space: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CreateCollectionBody"];
            };
        };
        responses: {
            /** @description Collection in this space */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CollectionBody"];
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
            /** @description Caller has no grant, is an operator, or the tenant is frozen */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Space or parent collection was not found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Nesting would pass 3 levels, or the key was used for a different body */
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
    read_collection_route: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted this space */
                Authorization: string;
            };
            path: {
                /** @description Tenant id */
                tenant: string;
                /** @description Space id */
                space: string;
                /** @description Collection id */
                collection: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Collection and its pages */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CollectionBody"];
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
            /** @description Caller has no grant, or is an operator */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Collection was not found in this space */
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
    add_collection_page_route: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted this space */
                Authorization: string;
                /** @description Same key and same page returns the first membership */
                "Idempotency-Key": string;
            };
            path: {
                /** @description Tenant id */
                tenant: string;
                /** @description Space id */
                space: string;
                /** @description Collection id */
                collection: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["AddCollectionPageBody"];
            };
        };
        responses: {
            /** @description Page is in this collection */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AddedPageBody"];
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
            /** @description Caller has no grant, is an operator, or the tenant is frozen */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Collection or page was not found in this space */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Key was used for a different body */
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
    create_page: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted this space */
                Authorization: string;
                /** @description Same key and same body returns the first page */
                "Idempotency-Key": string;
            };
            path: {
                /** @description Tenant id */
                tenant: string;
                /** @description Space id */
                space: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CreatePageBody"];
            };
        };
        responses: {
            /** @description Created page */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PageResponse"];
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
            /** @description Caller has no grant, is an operator, or the tenant is frozen */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Space was not found in this tenant */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Path is taken, or the key was used for a different body */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Body is larger than 2MiB */
            413: {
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
    read_page: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted this space and kept by any page restriction */
                Authorization: string;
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
            /** @description Page */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PageResponse"];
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
            /** @description Caller has no space grant, is left out of a page restriction, or is an operator */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Page was not found in this space */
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
    save_page: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted this space */
                Authorization: string;
                /** @description Same key and same body returns the first save */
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
                "application/json": components["schemas"]["SavePageBody"];
            };
        };
        responses: {
            /** @description Saved page */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PageResponse"];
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
            /** @description Caller has no grant, is an operator, or the tenant is frozen */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Page was not found in this space */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Stale revision returns the current page, the page is in the trash, or the key was used for a different body */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["PageProblem"];
                };
            };
            /** @description Body is larger than 2MiB */
            413: {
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
    discard_page: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted this space */
                Authorization: string;
                /** @description Same key returns the first discard */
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
            /** @description Page is in the trash */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PageResponse"];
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
            /** @description Caller has no grant, is an operator, or the tenant is frozen */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Page was not found in this space */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Key was used for a different request */
            409: {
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
    change_path_route: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted this space */
                Authorization: string;
                /** @description Same key and same path returns the first move */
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
                "application/json": components["schemas"]["ChangePathBody"];
            };
        };
        responses: {
            /** @description Page now uses the new path */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PageResponse"];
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
            /** @description Caller has no space grant, is an operator, or the tenant is frozen */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Page was not found in this space */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Stale revision, the page is in the trash, the path is taken, or the key was reused */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["PageProblem"];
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
    restore_page: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted this space */
                Authorization: string;
                /** @description Same key returns the first restore */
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
            /** @description Page is editable again */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PageResponse"];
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
            /** @description Caller has no grant, is an operator, or the tenant is frozen */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Page was not found in this space */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Key was used for a different request */
            409: {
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
    list_revisions: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted this space and kept by any page restriction */
                Authorization: string;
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
            /** @description Historical revisions, oldest first */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RevisionResponse"][];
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
            /** @description Caller has no space grant, is left out of a page restriction, or is an operator */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Page was not found in this space */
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
    restore_revision: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted this space */
                Authorization: string;
                /** @description Same key and same baseline returns the first restore */
                "Idempotency-Key": string;
            };
            path: {
                /** @description Tenant id */
                tenant: string;
                /** @description Space id */
                space: string;
                /** @description Page id */
                page: string;
                /** @description Historical revision whose body becomes current */
                revision: number;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["RestoreRevisionBody"];
            };
        };
        responses: {
            /** @description Page now has that revision's body and a new revision number */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PageResponse"];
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
            /** @description Caller has no grant, is an operator, or the tenant is frozen */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Page or historical revision was not found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Stale baseline returns the current page, or the key was used for a different request */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["PageProblem"];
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
    list_page_tags: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted this space */
                Authorization: string;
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
            /** @description Tags on this page */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PageTagListBody"];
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
            /** @description Caller has no grant, or is an operator */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Page was not found in this space */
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
    attach_tag_route: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted this space */
                Authorization: string;
                /** @description Same key and same tag returns the first attachment */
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
                "application/json": components["schemas"]["AttachTagBody"];
            };
        };
        responses: {
            /** @description Tag attached to this page */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PageTagBody"];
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
            /** @description Caller has no grant, is an operator, or the tenant is frozen */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Page or tag was not found in this space */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Key was used for a different body */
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
    detach_tag_route: {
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
                /** @description Tag id */
                tag: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Tag is not on this page */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DetachedTagBody"];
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
            /** @description Caller has no grant, is an operator, or the tenant is frozen */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Page or tag was not found in this space */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Key was used for a different request */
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
    create_tag_route: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted this space */
                Authorization: string;
                /** @description Same key and same name returns the first tag */
                "Idempotency-Key": string;
            };
            path: {
                /** @description Tenant id */
                tenant: string;
                /** @description Space id */
                space: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["CreateTagBody"];
            };
        };
        responses: {
            /** @description Tag in this space */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TagBody"];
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
            /** @description Caller has no grant, is an operator, or the tenant is frozen */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Space was not found in this tenant */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Name is taken, or the key was used for a different body */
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
    read_toc_route: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted this space */
                Authorization: string;
            };
            path: {
                /** @description Tenant id */
                tenant: string;
                /** @description Space id */
                space: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Table of contents for this space */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TocResponse"];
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
            /** @description Caller has no grant, or is an operator */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Space was not found in this tenant */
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
    replace_toc_route: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted this space */
                Authorization: string;
                /** @description Same key and same tree returns the first placement */
                "Idempotency-Key": string;
            };
            path: {
                /** @description Tenant id */
                tenant: string;
                /** @description Space id */
                space: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["TocBody"];
            };
        };
        responses: {
            /** @description Table of contents for this space */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TocResponse"];
                };
            };
            /** @description The tree is deeper than 7, a page is outside the space, or the body is invalid */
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
            /** @description Caller has no grant, is an operator, or the tenant is frozen */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Space was not found in this tenant */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Key already used for a different tree */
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
