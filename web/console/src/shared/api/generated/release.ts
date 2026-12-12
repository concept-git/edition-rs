export interface paths {
    "/tenants/{tenant}/spaces/{space}/drifts/{drift}/confirm": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["confirm_drift"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/tenants/{tenant}/spaces/{space}/exports": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["export_bundle"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/tenants/{tenant}/spaces/{space}/exports/{export}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["read_export"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/tenants/{tenant}/spaces/{space}/exports/{export}/retry": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["retry_export"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/tenants/{tenant}/spaces/{space}/imports": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["import_bundle"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/tenants/{tenant}/spaces/{space}/imports/{import}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["read_import"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/tenants/{tenant}/spaces/{space}/imports/{import}/retry": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["retry_import"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/tenants/{tenant}/spaces/{space}/releases": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["list_releases"];
        put?: never;
        post: operations["build_release"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/tenants/{tenant}/spaces/{space}/releases/{release}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get: operations["read_release"];
        put: operations["rewrite_release"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/tenants/{tenant}/spaces/{space}/releases/{release}/discard": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["discard_release"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/tenants/{tenant}/spaces/{space}/releases/{release}/promote": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["promote_release"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/tenants/{tenant}/spaces/{space}/releases/{release}/rollback": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post: operations["rollback_release"];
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
        BuildBody: Record<string, never>;
        ConfirmedDrift: {
            /** Format: uuid */
            drift_id: string;
            /** Format: uuid */
            space_id: string;
        };
        DiscardBody: {
            discarded: boolean;
            /** Format: uuid */
            release_id: string;
            /** Format: uuid */
            space_id: string;
        };
        EmptyBody: Record<string, never>;
        EntryBody: {
            content_hash: string;
            format: string;
            path: string;
            toc_position?: number[] | null;
        };
        ExportResponse: {
            /** Format: uuid */
            export_id: string;
            manifest: components["schemas"]["ManifestBody"];
            manifest_hash: string;
            /** Format: uuid */
            space_id: string;
            status: string;
        };
        ImportResponse: {
            /** Format: uuid */
            import_id: string;
            manifest: components["schemas"]["ManifestBody"];
            manifest_hash: string;
            /** Format: uuid */
            release_id?: string | null;
            /** Format: uuid */
            space_id: string;
            status: string;
        };
        JobProblem: {
            code: string;
            detail: string;
            /** Format: uuid */
            drift_id?: string | null;
            /** Format: uuid */
            export_id?: string | null;
            /** Format: uuid */
            import_id?: string | null;
            /** Format: uuid */
            release_id?: string | null;
            /** Format: int32 */
            status: number;
            title: string;
            type: string;
        };
        ManifestBody: {
            entries: components["schemas"]["EntryBody"][];
        };
        Problem: {
            code: string;
            detail: string;
            /** Format: int32 */
            status: number;
            title: string;
            type: string;
        };
        ReleaseBody: {
            current: boolean;
            pages: components["schemas"]["ReleasePage"][];
            /** Format: uuid */
            release_id: string;
            /** Format: int64 */
            sequence: number;
            /** Format: uuid */
            space_id: string;
            /** Format: uuid */
            tenant_id: string;
            toc: components["schemas"]["ReleaseToc"][];
        };
        ReleaseList: {
            releases: components["schemas"]["ReleaseBody"][];
        };
        ReleasePage: {
            content_hash: string;
            format: string;
            /** Format: uuid */
            page_id: string;
            path: string;
            /** Format: int64 */
            revision: number;
            trashed: boolean;
        };
        ReleaseToc: {
            children: components["schemas"]["ReleaseToc"][];
            /** Format: uuid */
            page_id: string;
        };
        RewriteBody: {
            pages: components["schemas"]["RewritePage"][];
            toc: components["schemas"]["RewriteToc"][];
        };
        RewritePage: {
            content_hash: string;
            format: string;
            /** Format: uuid */
            page_id: string;
            path: string;
            /** Format: int64 */
            revision: number;
            trashed: boolean;
        };
        RewriteToc: {
            children: components["schemas"]["RewriteToc"][];
            /** Format: uuid */
            page_id: string;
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
    confirm_drift: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted this space */
                Authorization: string;
                /** @description Same key and same drift returns the first confirmation */
                "Idempotency-Key": string;
            };
            path: {
                /** @description Tenant id */
                tenant: string;
                /** @description Space id */
                space: string;
                /** @description Drift id returned when import was refused */
                drift: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["EmptyBody"];
            };
        };
        responses: {
            /** @description This drift may be overwritten by the next import */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ConfirmedDrift"];
                };
            };
            /** @description Missing bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["JobProblem"];
                };
            };
            /** @description The drift id is not the one currently seen */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["JobProblem"];
                };
            };
        };
    };
    export_bundle: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted this space */
                Authorization: string;
                /** @description Same key and same snapshot continues the original export */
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
                "application/json": components["schemas"]["EmptyBody"];
            };
        };
        responses: {
            /** @description Bundle exported */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ExportResponse"];
                };
            };
            /** @description Missing bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["JobProblem"];
                };
            };
            /** @description Export failed and can be retried */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["JobProblem"];
                };
            };
        };
    };
    read_export: {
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
                /** @description Export id */
                export: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Export job */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ExportResponse"];
                };
            };
            /** @description Missing bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["JobProblem"];
                };
            };
            /** @description Export was not found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["JobProblem"];
                };
            };
        };
    };
    retry_export: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted this space */
                Authorization: string;
                /** @description Retries the same export */
                "Idempotency-Key": string;
            };
            path: {
                /** @description Tenant id */
                tenant: string;
                /** @description Space id */
                space: string;
                /** @description Export id */
                export: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Original export continued */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ExportResponse"];
                };
            };
            /** @description Missing bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["JobProblem"];
                };
            };
            /** @description Export was not found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["JobProblem"];
                };
            };
            /** @description Export failed and can be retried */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["JobProblem"];
                };
            };
        };
    };
    import_bundle: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted this space */
                Authorization: string;
                /** @description Same key and same manifest continues the original import */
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
                "application/json": components["schemas"]["ManifestBody"];
            };
        };
        responses: {
            /** @description Import published one release */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ImportResponse"];
                };
            };
            /** @description Rejected bundle */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["JobProblem"];
                };
            };
            /** @description Missing bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["JobProblem"];
                };
            };
            /** @description Caller cannot use this space */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["JobProblem"];
                };
            };
            /** @description Authored space, unconfirmed drift, or idempotency mismatch */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["JobProblem"];
                };
            };
            /** @description Import failed and can be retried */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["JobProblem"];
                };
            };
        };
    };
    read_import: {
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
                /** @description Import id */
                import: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Import job */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ImportResponse"];
                };
            };
            /** @description Missing bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["JobProblem"];
                };
            };
            /** @description Import was not found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["JobProblem"];
                };
            };
        };
    };
    retry_import: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted this space */
                Authorization: string;
                /** @description Retries the same import */
                "Idempotency-Key": string;
            };
            path: {
                /** @description Tenant id */
                tenant: string;
                /** @description Space id */
                space: string;
                /** @description Import id */
                import: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Original import continued */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ImportResponse"];
                };
            };
            /** @description Missing bearer token */
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["JobProblem"];
                };
            };
            /** @description Import was not found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["JobProblem"];
                };
            };
            /** @description Import failed and can be retried */
            500: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["JobProblem"];
                };
            };
        };
    };
    list_releases: {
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
            /** @description Retained releases */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ReleaseList"];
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
            /** @description Caller cannot use this space */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Space was not found */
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
    build_release: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted this space */
                Authorization: string;
                /** @description Same key and same committed snapshot returns the first release */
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
                "application/json": components["schemas"]["BuildBody"];
            };
        };
        responses: {
            /** @description Release copied from the committed space */
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ReleaseBody"];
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
            /** @description Caller cannot use this space, or the tenant is frozen */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Space was not found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Key already used for a different snapshot */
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
    read_release: {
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
                /** @description Release id */
                release: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Retained release */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ReleaseBody"];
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
            /** @description Caller cannot use this space */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Space or release was not found */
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
    rewrite_release: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted this space */
                Authorization: string;
                /** @description Required for the write */
                "Idempotency-Key": string;
            };
            path: {
                /** @description Tenant id */
                tenant: string;
                /** @description Space id */
                space: string;
                /** @description Release id */
                release: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["RewriteBody"];
            };
        };
        responses: {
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
            /** @description Caller cannot use this space, or the tenant is frozen */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Space or release was not found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description A built release cannot be changed */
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
    discard_release: {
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
                /** @description Release id */
                release: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Release was discarded */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DiscardBody"];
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
            /** @description Caller cannot use this space, or the tenant is frozen */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Space or release was not found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Current release cannot be discarded, or the key was reused */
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
    promote_release: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted this space */
                Authorization: string;
                /** @description Same key returns the first promotion */
                "Idempotency-Key": string;
            };
            path: {
                /** @description Tenant id */
                tenant: string;
                /** @description Space id */
                space: string;
                /** @description Release id */
                release: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Release is the space's only current version */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ReleaseBody"];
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
            /** @description Caller cannot use this space, or the tenant is frozen */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Space or release was not found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Key already used for a different request */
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
    rollback_release: {
        parameters: {
            query?: never;
            header: {
                /** @description Bearer session of a member granted this space */
                Authorization: string;
                /** @description Same key returns the first rollback */
                "Idempotency-Key": string;
            };
            path: {
                /** @description Tenant id */
                tenant: string;
                /** @description Space id */
                space: string;
                /** @description Release id */
                release: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Current pointer moved to the older release */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ReleaseBody"];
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
            /** @description Caller cannot use this space, or the tenant is frozen */
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Space or release was not found */
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/problem+json": components["schemas"]["Problem"];
                };
            };
            /** @description Release is not older, or the key was reused */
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
