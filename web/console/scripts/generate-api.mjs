import fs from "node:fs/promises";
import openapiTS, { astToString } from "openapi-typescript";
const specPath = (name) => `../../crates/${name}/io/openapi.json`;
const modules = [
  "identity",
  "authoring",
  "access",
  "release",
  "delivery",
  "audit",
];
await fs.mkdir("src/shared/api/generated", { recursive: true });
for (const name of modules) {
  const schema = JSON.parse(await fs.readFile(specPath(name), "utf8"));
  const content = astToString(await openapiTS(schema));
  const file = `src/shared/api/generated/${name}.ts`;
  if (process.argv.includes("--check")) {
    if ((await fs.readFile(file, "utf8")) !== content)
      throw Error(`${name} API types drifted`);
  } else await fs.writeFile(file, content);
}

const labels = JSON.parse(
  await fs.readFile("scripts/operation-labels.json", "utf8"),
);
const operations = [];
for (const module of modules) {
  const spec = JSON.parse(await fs.readFile(specPath(module), "utf8"));
  for (const [path, methods] of Object.entries(spec.paths))
    for (const [method, op] of Object.entries(methods)) {
      const id = module + "." + op.operationId;
      if (!labels[id]) continue;
      let schema = op.requestBody?.content?.["application/json"]?.schema;
      if (schema?.$ref)
        schema = spec.components.schemas[schema.$ref.split("/").at(-1)];
      const fields = Object.entries(schema?.properties || {}).map(
        ([name, property]) => ({
          name,
          type: Array.isArray(property.type)
            ? property.type.find((x) => x !== "null")
            : property.type || "object",
          required: schema.required?.includes(name) || false,
          format: property.format || "",
        }),
      );
      operations.push({
        id,
        ...labels[id],
        path,
        method: method.toUpperCase(),
        params: (op.parameters || [])
          .filter((x) => x.in === "path")
          .map((x) => x.name),
        fields,
        hasBody: schema !== undefined,
      });
    }
}
for (const id of Object.keys(labels))
  if (!operations.some((x) => x.id === id))
    throw Error(`Removed API operation: ${id}`);
const output =
  "// Generated from backend OpenAPI and operation-labels.json. Do not edit.\nexport interface Operation { id:string; label:string; group:string; path:string; method:string; params:string[]; fields:{name:string;type:string;required:boolean;format:string}[]; hasBody:boolean; }\nexport const operations: Operation[] = " +
  JSON.stringify(operations, null, 2) +
  ";\n";
const target = "src/features/management/operations.ts";
if (process.argv.includes("--check")) {
  if ((await fs.readFile(target, "utf8")) !== output)
    throw Error("Management operation catalog drifted");
} else await fs.writeFile(target, output);
